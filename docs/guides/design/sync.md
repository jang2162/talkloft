# 동기화 클라이언트와 프로토콜 (D-71)

- 상태: 확정. 서버, 기기 쪽 동기화, CLI, 설정 창 「동기화」 화면, 받아쓰기 기록 몫(기본 꺼짐), 키 교체와 복구까지 구현돼 있다.
- 관련 결정: [D-71](../../adr/d-71-self-hosted-sync.md)(이 문서의 결정), [D-79](../../adr/d-79-sync-key-rotation-handover.md)(키 교체 뒤 새 키를 받는 길), [D-27 설정 저장](../../adr/d-27-settings-store.md), [D-21 크레이트](../../adr/d-21-workspace.md), [저장소](storage.md) 「설정 DB」, [설정](config.md), [배포](distribution.md) 「버전과 호환」

한 사람이 여러 기기에서 같은 프로필·사전·프롬프트 사용자 층으로 받아쓰도록, 설정 DB 의 행을 사용자가 띄운 서버를 거쳐 암호문으로 주고받는다. 서버는 내용도 행의 이름도 모르고 순서만 지킨다. 합치는 일은 기기가 하고, 모든 기기가 같은 규칙(행 단위 마지막 수정 우선)으로 같은 답을 낸다. 무엇을 왜 동기화하는지, 계정·연결·화면은 D-71 이 정하고 이 문서는 그 아래의 모양(테이블, 키, 봉투, 와이어, 한 번의 동기화)을 정한다.

## 크레이트와 할 일

| 크레이트 | 담는 것 | 작업 |
| --- | --- | --- |
| `talkloft-sync-proto` | 와이어 타입(`Envelope`, 푸시·풀 요청과 응답, `WrappedKey`, 연결·기기·오류 본문, 키 판 올리기 `RotateKey`, 복구본 꺼내기 `RecoveryKeyResponse`), `PROTOCOL_VERSION`, 상한(`MAX_ROWS_PER_REQUEST`, `MAX_CIPHERTEXT_CHARS` 등), 주소(`path`). serde 만 쓴다 | A, B, F |
| `talkloft-sync` | 동기화 키·하위 키·복구본·다음 키(`key`), 봉투와 다시 봉하기·키 확인 값(`envelope`), 충돌 규칙(`merge`), 몫(`Scope`), 한 번의 동기화(`SyncClient`), 전송 trait(`Transport`)과 메모리 서버(`MemoryServer`), HTTP 전송(`HttpTransport`, reqwest)과 초대·복구 초대 링크 나누기(`parse_invite_link`·`parse_recovery_link`) | A, B, F |
| `talkloft-store` | 설정 DB 2판: `updated_by`, 동기화 상태 표, 로컬 쓰기 시각 규칙, 받은 판 쓰기(`put_received`), 톰스톤까지 읽기(`rows`). 기록 몫의 행(`HistoryRow`)·받은 판 쓰기(`Store::write_history`)·기록 값 판(`HISTORY_SYNC_SCHEMA_VERSION`) | A, D |
| `talkloft-host` | OS 를 모르는 몫([D-72](../../adr/d-72-android-ffi-boundary.md)): 진입점 `sync_now`, 받은 값의 검증(`ApplyGate` 구현)과 쓰기 경로로 얹기·보류, 변경 기록 `sync`, 키·토큰을 `SecretStore` 로 읽기. 자리는 [저장소와 크레이트 구조](workspace.md) 「host 에 들어올 것」 | C |
| `talkloft-runtime` | 언제 돌릴지(데스크톱 타이머), keyring 의 키·토큰 | C |
| `apps/sync-server`(`talkloft-sync-server`) | 아래 「서버 규칙」·「HTTP 와 인증」의 구현(axum, SQLite)과 계정 DB. 라이브러리이고 실행 파일·명령·이미지는 [통합 서버](server.md) | B |

모델 릴레이([D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md))는 동기화 기기가 아니고 동기화 키를 받지 않는다. 통합 처리에 필요한 프로필·사전은 기기가 세션마다 설정 묶음으로 싣는다 — 동기화 라이브러리와 릴레이 라이브러리 사이에는 연결이 없다. 둘은 [통합 서버](server.md)에서 계정과 기기 토큰만 함께 쓴다.

`talkloft-sync` 는 core 를 모르고 타이머가 없다. 플랫폼 기능은 trait 으로 받는다: 지금 시각(`Clock`), 암호용 난수(`RandomSource`). 키와 기기 토큰은 호스트가 보안 저장소에서 꺼내 넘기므로 비밀 저장 trait 은 이 크레이트에 없다. D-71 표는 `sync` 가 `config` 에도 의존한다고 적지만 받은 값 검증은 host 의 `SettingsGate` 가 하므로(아래 「호스트가 할 일」) 이 크레이트는 config 를 의존하지 않는다.

## 몫과 컬렉션

봉투의 `collection` 은 설정 DB 테이블 이름이다. 몫은 화면에서 켜고 끄는 단위이고, 문서 행은 이름으로 몫이 갈린다.

| 몫 (`sync_scope.scope`) | 컬렉션과 키 | 처음 켰을 때 |
| --- | --- | --- |
| `profiles` | `profile` 전부, `settings_document` 의 `profiles` | 켜짐 |
| `dictionary` | `vocabulary_term`·`replacement` 전부, `settings_document` 의 `language`(D-76) | 켜짐 |
| `prompts` | `settings_document` 의 `prompt_rules`·`prompt_styles`·`prompt_examples` | 켜짐 |
| `history` | 기록 DB `device`·`utterance`·`correction` 의 정한 열(아래 「받아쓰기 기록 몫」) | 꺼짐 |

- 문서 `config`(기기 설정, 제공자 정의 포함)와 모르는 문서 이름은 어느 몫에도 들지 않아 올리지도 얹지도 않는다.
- [D-76](../../adr/d-76-language-packs.md)의 문서 행 `language`(받아쓰기 언어 선택과 팩 항목 끄기)는 사전 몫으로 동기화한다. D-76 작업 B 가 `Scope::of` 에서 `language` 를 `dictionary` 에 넣었다(설정 DB 3판). 받은 `language` 가 이 기기에 없는 팩을 고르면 검증 오류라 사전 몫째 보류하고, 이 판이 모르는 키가 있으면 프로필의 모르는 키처럼 「더 새 판」으로 보류한다(host 시험 `a_received_language_pack_missing_here_holds_the_dictionary_scope`·`a_received_language_row_with_a_key_this_app_does_not_know_is_held`). 프로필의 `language` 가 없는 팩을 고르면 같은 까닭으로 프로필 몫째 보류한다. 없는 팩은 보류 사유 `rejected` 의 `missing_language_packs`(팩 `id` 만)로 따로 오고, 「동기화」 화면이 「이 기기에 없는 언어 팩 `ja` 를 가리키는 설정을 받았어요. 그 팩을 가져오면 적용돼요」를 보인다(아래 「보류」, D-76 작업 F). `language_pack` 표는 동기화하지 않는다.
- 3판으로 올릴 때 1단계 처음 사전에서 지운 항목을 끄는 `language` 행(판 올림의 `hide`)은 그 DB 의 처음 값 시각으로 적혀, 다른 기기에서 사람이 고른 언어 값과 만나면 사람의 값이 이긴다. 판이 다른 기기가 섞인 동안의 대가는 [언어 팩](language-packs.md) 「기존 사용자와 새 사용자」·[저장소](storage.md) 「설정 DB」.
- 판을 올린 기기가 올린 행은 모두 그 판으로 실려, 아직 낮은 판인 기기는 그 행이 든 몫을 모두 보류한다(아래 「보류」의 `newer_schema`). 3판 기기와 2판 기기가 섞인 동안 2판 기기는 어느 몫도 받지 않는다.
- 컬렉션을 더하는 판은 그 판으로 올릴 때 받은 순번을 0으로 되돌려 서버의 행을 처음부터 받는다(그 전 판은 모르는 컬렉션을 건너뛰고 순번만 올렸다). 기록 몫의 컬렉션은 이 되돌리기가 따로 필요 없다 — 몫이 처음에 꺼져 있고, 꺼진 몫을 켜는 것(`set_scope_enabled`)이 순번을 0으로 되돌린다.

## 설정 DB (2판)

1판에서 2판으로 올리는 마이그레이션(`0002_sync.sql`)은 다른 판 올리기와 같이 그 전에 `settings.db.bak-1` 을 만든다([배포](distribution.md) 「버전과 호환」).

- 항목·문서 행에 `updated_by`(그 행을 마지막으로 쓴 기기)를 더한다. `device_id` 는 처음 만든 기기이고 바꾸지 않는다. 1판 행은 이 기기에서만 쓰였으므로 `device_id` 로 채운다.
- 이 기기의 동기화 상태 표 셋을 더한다. 동기화하지 않고 「연결 해제」(`disconnect`)가 통째로 지운다. 행을 실제로 지우므로 `deleted_at` 이 없다(규칙 14 의 예외, `settings_change` 와 같다).

| 테이블 | 한 행 | 열 |
| --- | --- | --- |
| `sync_state` | 연결 하나(많아야 한 행) | `server_url`, `account_id`, `device_id`, `pull_seq`(마지막으로 받은 서버 순번), `created_at`, `updated_at`. 기기 토큰과 동기화 키는 OS 보안 저장소에만 둔다 |
| `sync_row` | 서버와 맞춘 행 하나 | `collection`, `key`(PK 둘), `server_seq`(서버가 그 행에 매긴 순번), `synced_updated_at`·`synced_updated_by`(그때의 판) |
| `sync_scope` | 몫 하나 | `scope` PK, `enabled`, `held_reason`(보류 사유 JSON, 없으면 보류 아님), `held_from_seq`, `updated_at`. 행이 없는 몫은 위 표의 기본값이다 |

- **업로드 대기**는 따로 표시하지 않는다. 로컬 행의 `(updated_at, updated_by)` 가 `sync_row` 의 판과 다르거나 `sync_row` 가 없으면 올릴 행이다(`talkloft_sync::pending`). 그래서 설정 쓰기 경로는 동기화를 몰라도 된다.
- **로컬 쓰기 시각:** 한 쓰기 트랜잭션의 시각은 `max(지금, 이 트랜잭션이 실제로 고친 행들의 고치기 전 updated_at 중 가장 큰 값 + 1)` 하나다. 행을 쓰는 순간에는 어느 행을 고칠지 다 알 수 없으므로, 고친 행과 그 전 시각을 모아 두었다가 커밋 직전에 그 행들의 `updated_at`(새 행이면 `created_at`, 톰스톤이면 `deleted_at` 도)을 그 시각으로 맞춘다(`SettingsWrite::settle_time`). 값이 그대로인 넣기는 고친 행이 아니라 시각을 끌어올리지 않는다. 이 규칙 덕에 같은 행의 두 판이 같은 `(updated_at, updated_by)` 를 갖는 일이 없다 — 판이 같으면 내용도 같다.
- **받은 판 쓰기**(`SettingsWrite::put_received`)는 받은 `updated_at`·`updated_by`·`deleted_at`·`position`·`body` 를 그대로 쓴다. 위 시각 맞추기에 들지 않는다. 행이 없으면 `created_at`·`device_id` 를 받은 판의 시각·기기로 만든다(봉투에 처음 만든 때가 없다). 받은 `position` 이 `position_between` 의 꼴이 아니면 쓰지 않는다.
- 판 시험은 `store::settings::sync::tests`(1판에서 올리기·백업, 시각 규칙, 받은 판 쓰기, 상태 표)에 있다.

## 받아쓰기 기록 몫

D-71 「무엇을 동기화하는가」의 기록 몫이다. 처음에 꺼져 있고 사람이 「동기화」 화면에서 켤 때만 간다(켜는 자리에 D-71 「대가」의 문장을 늘 보인다). 행 단위 마지막 수정 우선·몫 단위 보류·봉투는 설정 몫과 같고, 다른 것만 적는다.

| 컬렉션 | 봉투 평문의 `body`(JSON) | 보내지 않는 것 |
| --- | --- | --- |
| `device` | `created_at`, `name` | — |
| `utterance` | `created_at`, `app_id`, `profile_id`, `raw_text`, `replaced_text`, `final_text`, `status`, `mode`, `output_mode` | 트레이스 열(`chunks_json`·STT·LLM 트레이스·`prompt_version_id`·`fewshot_ids` 등), 선택 텍스트 열(`selected_text` 와 길이·해시·출처·편집 가능), 재는 값(`audio_ms`·`latency_ms`·`preview_ms` 등), `language`·제공자·입력 장치, `audio_path` |
| `correction` | `created_at`, `utterance_id`, `corrected_text`, `source`, `edit_ops_json`, `use_as_example` | — |

- 봉투 평문의 `key` 는 행 ID(정규 ULID 글자), `updated_by` 는 행을 만든 기기, `position` 은 `null`, `schema` 는 **기록 값 판**이다. `body` 의 칸은 store 의 `SyncedUtterance`·`SyncedCorrection` 과 sync 의 `UtteranceBody` 등에만 있어, 보내지 않는 열은 실을 길이가 없다(시험 `only_the_result_columns_go_in_the_envelope` 가 평문을 열어 본다). 정한 칸 밖의 칸·소문자 ULID·`updated_by` 와 다른 기기 행 ID 는 `Malformed` 다.
- **한 행은 그 행을 만든 기기만 쓴다.** 수정은 새 행을 더하고, `status` 는 만든 기기가 입력 결과를 알릴 때만 바뀌며(D-72 `report_insert`), 다른 기기의 발화를 고치거나 지우는 쓰기 길이 없다. 그래서 판의 「쓴 기기」는 `device_id` 이고 기록 DB 판을 올리지 않았다(`updated_by` 열이 없다). 다른 기기가 고치는 쓰기를 더하려면 먼저 기록 DB 판을 올려 `updated_by` 를 두고 기록 값 판을 올린다 — 그렇지 않으면 두 기기가 같은 밀리초에 쓴 두 판이 같은 판으로 보여 기기마다 다른 값으로 남는다.
- **로컬 쓰기 시각:** 기록 행을 고치는 쓰기(`update_utterance_status`, 톰스톤, `restore_device`)의 시각은 `max(지금, 그 행의 updated_at + 1)` 이다. 시계가 뒤로 간 기기의 새 판이 옛 판에 지지 않게 한다.
- **기록 값 판**(`talkloft_store::HISTORY_SYNC_SCHEMA_VERSION`, 지금 1)은 기록 DB `user_version` 과 따로 센다. `utterance.status`·`mode`·`output_mode`, `correction.source` 에 값을 더하거나 동기화하는 열을 바꿀 때 올린다. 더 새 판의 기록 봉투를 받은 기기는 **기록 몫만** `newer_schema` 로 보류한다(`supported` 는 기록 값 판). 같은 판인데 값 목록 밖의 값(모르는 `status`)이 든 봉투는 `unreadable` 로 보류한다. 그래서 모르는 값의 행이 기록 DB 에 들어오지 않고, 그 행 하나가 기록 목록·통계 읽기 전체를 오류로 만드는 일([D-78](../../adr/d-78-insert-failed-status.md) 「확인할 것」)이 생기지 않는다. 값 목록을 바꾸고 판을 올리지 않으면 store 시험 `history_sync_value_lists_are_pinned_to_the_value_version` 이 깨진다. 대가: 한 기기만 앱을 올려 값 판이 오르면, 그 기기가 올린 기록 행부터 다른 기기들은 앱을 올릴 때까지 기록 몫을 하나도 받지 않는다(설정 몫의 `newer_schema` 와 같다).
- **맞춘 판:** 기록 행의 `sync_row` 는 기록 DB 가 아니라 설정 DB 의 같은 `sync_row` 표에 컬렉션 이름으로 둔다(`HistorySyncRow`, `set_history_sync_row`). 「연결 해제」·되감긴 서버의 상태 지우기·몫 켜기의 순번 되돌리기가 기록 몫까지 그대로 덮는다. 설정 몫의 `sync_rows` 는 설정 컬렉션만 읽는다. 기록 DB 커밋과 한 트랜잭션이 아니라서, 받은 행을 얹은 뒤 설정 DB 에 적지 못하면 순번도 오르지 않아 다음 풀이 같은 판을 다시 받아 적는다(그사이 그 행은 올릴 행으로 보여 한 번 거절된다).
- **얹기:** 받은 기록 행은 기기 → 발화 → 수정 순서로, `HISTORY_APPLY_CHUNK`(500)행씩 한 트랜잭션으로 얹는다. 기록 DB 는 받아쓰기도 쓰는 파일이라 한 트랜잭션이 길면 받아쓰기의 기록 쓰기가 잠금을 기다린다(`busy_timeout` 5초). 기록 행은 설정 값이 아니어서 `ApplyGate`·변경 기록(`settings_change`)을 지나지 않는다 — 값 목록은 봉투를 열 때 이미 보았다. 받은 발화·수정이 가리키는 기기·발화가 없으면(서버가 행을 잃었다) 외래 키 오류로 동기화 전체를 멈추지 않고 기록 몫을 `rejected` 로 보류한다. 정직한 서버에서는 생기지 않지만, 서버가 순번은 두고 행만 잃으면 저절로 풀리지 않는다 — 그 행을 만든 기기는 자기 `sync_row` 가 「올렸음」이라 다시 올리지 않고, 보류된 기기는 그동안 자기 기록도 올리지 않는다. 푸는 할 일: 잃은 행을 만든 기기에서 「연결 해제」 → 다시 연결 → 기록 몫 다시 켜기(끊기가 몫 켜짐도 지운다). `sync_row` 가 비어 그 기기의 기록이 모두 다시 올라가고, 서버에 있던 행은 한 번 거절된 뒤 같은 판으로 맞춰지며, 잃은 행만 새로 들어가 보류된 기기의 다음 동기화가 얹는다(시험 `reconnecting_the_device_that_has_the_lost_row_uploads_it_again_and_releases_the_hold`). 「동기화」 화면의 기록 몫 보류 문구가 이 할 일을 보인다. 이미 있는 행에 받은 판을 얹을 때 이 기기의 트레이스 열·`device_id`·`created_at` 은 그대로 둔다.
- **올리기:** 켜져 있고 보류가 아닌 기록 몫의 올리지 못한 행(판만 읽어 가린다, `pending_history`)을 설정 몫 뒤에 기기 → 발화 → 수정 순서로 올린다. 가리켜지는 행이 서버에서 먼저 순번을 받는다.
- **기록 DB 연결:** host 는 기록 DB 를 `Store::open_for_sync` 로 따로 연다(파일을 만들거나 판을 올리지 않는다, 외래 키 켬). 열지 못했는데 기록 몫이 켜져 있으면 받지도 올리지도 않고 `SyncError::HistoryUnavailable`(host `history_unavailable`)로 끝난다 — 받아서 건너뛰면 순번이 그 행들을 지나가 다시 오지 않는다. 기록 몫이 꺼져 있으면 기록 DB 없이 돈다(CLI 가 데이터 폴더에 기록 DB 가 없을 때 등).
- **첫 동기화:** 「서버 값으로 덮어쓰기」도 기록 몫은 합친다. 기록 행은 기기마다 다른 ID 라 같은 키의 「이 기기 값」이 없고, 서버에 없는 이 기기의 기록을 지우면 받아쓴 글을 잃는다. 미리보기(`preview_first`)는 설정 몫만 센다.
- **언제 도는가:** 새 발화·수정은 「설정이 바뀐 5초 뒤」의 동기화를 부르지 않는다(D-71 의 그 때는 동기화 몫의 설정이 바뀔 때다). 다른 기기의 기록은 앱 시작·설정 창 열기·「지금 동기화」·15분마다의 동기화로 온다.
- **받은 기록이 쓰이는 곳:** 기록 화면·통계·수정 로그(few-shot 예시 후보 `use_as_example` 포함)에 그대로 든다. 재는 값을 보내지 않으므로 받은 발화의 `audio_ms`·`latency_ms`·`preview_ms` 는 비어 있다 — 통계는 그 발화를 절약한 시간·미리보기에서 고친 비율에서 건너뛴다([D-82](../../adr/d-82-stats-skip-unmeasured-rows.md), [사용 통계](stats-dashboard.md) 「기록에 값이 비는 경우」). 플레이그라운드의 「지난 받아쓰기」에서는 사전 치환부터 돈다(STT 트레이스와 오디오가 없다).
- **첫 올리기 크기:** 발화 36,500행(하루 100건 1년)과 수정 3,650행, 기기 2행(모두 40,152행)을 메모리 서버로 올리는 데 0.29초, 다른 기기가 받아 얹는 데 0.97초, 봉투 글자(base64 암호문·논스·행 이름) 약 3,600만 자였다(release, 네트워크 시간 없음). 푸시 한 번이 500행이라 HTTP 요청은 81번이다. 다시 재기: `cargo test -p talkloft-sync --release --lib -- --ignored first_upload_of_a_year --nocapture`(행 수는 `TALKLOFT_SYNC_HISTORY_ROWS`).
- **보존 기간 정리**(`history.retention_days`, 실제 지우기)는 아직 없다. 만들 때 지킬 것: 실제 지우기는 각 기기의 것이고, 정리한 기기는 그 기간보다 오래된 받은 행을 얹지 않는다(건너뛰고 맞춘 판만 적는다) — 그렇지 않으면 처음부터 다시 받을 때(되감긴 서버, 몫 다시 켜기) 지운 행이 돌아온다. 서버의 봉투를 지우는 요청은 프로토콜에 없다. 서버에서도 지우려면 프로토콜 판의 몫이다.

## 키

```mermaid
flowchart LR
    key["동기화 키<br/>32바이트 무작위, 판 1"] -->|HKDF-SHA256| enc["암호화 하위 키"]
    key -->|HKDF-SHA256| mac["HMAC 하위 키"]
    pass["복구 암호문구<br/>NFC, 12자 이상"] -->|"Argon2id<br/>64 MiB · 3회 · 병렬 1"| kek["감싸기 키"]
    kek -->|XChaCha20-Poly1305| wrapped["WrappedKey<br/>(서버에 보관)"]
    key --> wrapped
```

- 동기화 키는 계정마다 하나, 첫 기기가 `SyncKey::generate` 로 만든다. 판(`version`)은 1부터이고 봉투에 실린다. 키를 바꾸면 판이 하나 오른다(아래 「키 교체」).
- 하위 키: `HKDF-SHA256(salt = "talkloft-sync", ikm = 동기화 키)` 에서 `info = "talkloft-sync/v1/envelope-encryption"` 으로 암호화 키, `"talkloft-sync/v1/row-id-hmac"` 으로 HMAC 키를 32바이트씩 만든다.
- 행 이름(`row_id`): `HMAC-SHA256(HMAC 키, 칸(컬렉션) ‖ 칸(자연 키))` 의 base64url(채움 없음). 「칸」은 4바이트 빅엔디언 길이 + 바이트다(아래 연관 데이터도 같다) — 구분 문자를 쓰면 키에 그 문자가 있을 때 두 묶음이 같은 바이트가 된다.
- **복구본:** 복구 암호문구를 NFC 로 정규화하고(입력기마다 정규형이 달라도 같은 키) 12자(유니코드 스칼라) 이상인지 본다. 솔트 16바이트로 Argon2id(m = 65536 KiB, t = 3, p = 1, 출력 32바이트) 해 감싸기 키를 만들고, 동기화 키를 XChaCha20-Poly1305 로 잠근다. 연관 데이터는 `칸("talkloft-sync/v1/recovery") ‖ 칸(계정 ID) ‖ 칸(키 판 4바이트)`. 결과는 `WrappedKey`(`format` 1, `kdf` `"argon2id"`, 매개변수, 솔트·논스·암호문)다. 열 때는 실린 매개변수를 쓰므로 나중에 기본값을 올려도 옛 복구본이 열린다. 서버가 준 매개변수로 기기를 멈추지 못하게 메모리 1 GiB·반복 64·병렬 16 을 넘으면 열지 않는다.
- 매개변수의 근거: RFC 9106 의 메모리 제약 권장(64 MiB, 3회)을 병렬 1로 쓴다. 감싸기와 열기는 연결 흐름과 복구에서 한 번씩만 돈다. 저사양 Android 에서 걸리는 시간은 D-71 「확인할 것」으로 잰다. 길이 하한 12자는 서버의 감싼 사본을 오프라인으로 맞춰 보는 공격을 Argon2id 비용과 함께 막는 선이다 — 연결 화면은 낱말 네댓 개를 권한다.

## 키 교체

[D-79](../../adr/d-79-sync-key-rotation-handover.md) 의 구현이다. 해제한(잃은) 기기가 아는 옛 키로 이후의 값을 열지 못하게 한다. 교체한 기기만 새 키를 갖고, 다른 기기는 새 연결 코드로 다시 연결하거나 복구 암호문구로 되찾는다.

```mermaid
sequenceDiagram
    participant R as 교체하는 기기(host)
    participant K as 보안 저장소
    participant S as 서버
    participant O as 옛 키의 기기
    R->>R: 새 키 = 옛 키.next() (판 + 1, 새 무작위 바이트)
    R->>K: talkloft-sync-key-next(와 새 키의 복구본)
    R->>S: RotateKey {from, to, check, recovery}
    S-->>R: 받음(같은 교체를 다시 보내도 받음)
    R->>K: previous = 옛 키, 지금 키 = 새 키, next 지움
    R->>R: reset_for_new_key(받은 순번 0, sync_row 비움, 보류 풀기)
    R->>S: 풀(0부터) → 옛 판 봉투마다 다시 봉해 푸시 {base_seq: null, replaces: 옛 행 이름}
    S-->>R: 받음, 옛 행 이름 지움
    R->>K: 남은 옛 판 봉투가 없으면 previous 지움
    O->>S: 풀
    S-->>O: key_version 2 > 1
    O->>O: 켜진 몫 모두 key_version 보류, 올리지 않음
```

- **새 키:** `SyncKey::next` 가 판을 하나 올리고 바이트를 새로 무작위로 만든다. 하위 키 유도(HKDF)에 판이 들지 않아 판의 구분은 연관 데이터 하나에 기대므로 판마다 같은 키 바이트를 다시 쓰지 않는다 — 난수원이 옛 바이트와 같은 값을 내면 키를 만들지 않는다(`NextKeyError::SameBytes`).
- **키 확인 값**(`envelope::key_check`): `HMAC-SHA256(HMAC 하위 키, 칸("talkloft-sync/v1/key-check"))` 의 base64url. 키를 모르면 만들 수 없고 키를 드러내지 않는다. 서버가 같은 교체를 다시 받았는지 가리는 데만 쓴다.
- **키 판 올리기**(`/v1/key/rotate`): 서버는 계정의 지금 판이 `from_version` 이고 `to_version` 이 그 다음일 때만 받는다. 지금 판이 이미 `to_version` 이고 확인 값이 같으면 같은 교체를 다시 보낸 것이라 그대로 성공이다. 그 밖은 `key_conflict`(다른 기기가 먼저 바꿨다) — 진 기기는 새 키를 버린다. 받으면 `recovery`(새 키를 감싼 복구본)로 계정의 복구본을 바꾸고, 없으면 옛 복구본을 지운다.
- **옛 판의 푸시 거절:** 서버는 봉투의 키 판이 계정의 지금 판보다 낮으면 그 푸시를 통째로 409 `stale_key` 로, 높으면 400 으로 거절한다. 그래서 교체 뒤에는 옛 키로 잠근 행이 새로 생기지 않고, 교체한 기기가 다시 봉한 뒤의 서버에는 옛 판 봉투가 남지 않는다.
- **다시 봉하기**(`envelope::reseal`): 옛 키로 열어 평문에서 행 자리(컬렉션·자연 키)만 읽고, 평문 바이트를 그대로 새 키로 잠근다. 행 이름은 새 HMAC 키로 다시 만든다. 이 앱이 모르는 더 새 판의 행과 이 기기가 꺼 둔 몫의 행도 옮겨진다(시험 `rows_this_device_does_not_sync_are_resealed_too`). 푸시 행의 `replaces` 에 옛 행 이름을 실으면 서버는 그 행을 받을 때 같은 트랜잭션에서 옛 행 이름의 봉투를 지운다(키 판이 더 낮을 때만). 옛 행 이름이 평문과 맞지 않거나 열리지 않는 봉투는 다시 봉하지 않고 「남은 수」(`ResealReport::left`)로 센다.
- **새 판이 이미 있는 행:** 교체 도중(알린 뒤 다시 봉하기 전) 새 연결 코드로 붙은 기기가 같은 행을 먼저 올렸으면 새 행 이름에 지금 판의 봉투가 있다. 다시 봉하기는 같은 풀에서 받은 그 봉투의 판(`peek_stamp`)과 옛 판을 견줘 나중 판을 남긴다: 옛 판이 나중이면 그 순번을 `base_seq` 로 실어 바꾸고, 새 판이 나중이면 `base_seq: null` 로 보내 일부러 거절되게 한다. **서버는 `replaces` 가 실린 행을 거절할 때도 새 행 이름에 봉투가 있으면 옛 판 봉투를 지운다** — 이미 새 판으로 대체됐다. 클라이언트는 그 거절을 「대체됨」(`ResealReport::superseded`)으로 세고 남은 수에 넣지 않는다. 그래서 교체가 끝나고 옛 키를 버린다. 대가: 견준 뒤 푸시 전에 그 행이 또 바뀌어 거절되면 옛 판이 더 나중이었어도 서버에서 지워진다 — 그 값은 그것을 쓴 기기의 로컬에 남고, 그 기기가 새 키로 다시 붙을 때(진행을 비우고 모두 다시 올림) 돌아온다.
- **보안 저장소의 차례:** 새 키는 서버에 알리기 전에 `talkloft-sync-key-next`(새 키의 복구본은 `talkloft-sync-key-next-recovery`)에 둔다 — 알린 뒤 끊겨도 같은 키로 이어 한다. 서버가 받으면 옛 키를 `talkloft-sync-key-previous` 에, 새 키를 `talkloft-sync-key` 에 쓰고 `next` 를 지운다. 사이에 끊기면 다음 동기화(`resume_rotation`)가 남은 `next` 로 같은 교체를 다시 알리거나(지금 키가 아직 옛 것), 이미 지금 키가 된 `next` 를 지우고 이 기기의 진행을 다시 비운다(지금 키를 쓴 뒤 비우기 전에 끊겼을 수 있다). 다시 봉하기의 남은 수가 0 이 되면 `previous` 를 지운다. `previous` 가 남아 있는 동안 다시 교체하지 않는다(`rotation_in_progress`) — 옛 키를 덮으면 남은 옛 판 봉투를 아무도 열지 못한다.
- **이 기기의 진행 비우기**(`reset_for_new_key`): 새 키를 지금 키로 삼으면(교체, 복구 암호문구로 되찾음) 받은 순번 0, `sync_row` 비움, 보류를 모두 푼다. `sync_row` 의 순번은 옛 행 이름에 매긴 것이라 새 행 이름의 `base_seq` 로 쓰면 거절만 이어진다.
- **옛 키의 기기:** 풀 응답의 `key_version` 이 이 기기의 판보다 높으면 켜진 몫을 모두 `key_version` 으로 보류하고 받은 순번을 올리지 않는다. 보류한 몫은 올리지 않으므로 푸시도 없다. 풀과 푸시 사이에 교체가 끼면 푸시가 `stale_key` 로 끝나고 다음 풀이 보류한다. 「동기화」 화면은 「동기화 키 복구」 카드(복구 암호문구)와 다시 연결 안내를 보이고, 상태의 `needs_attention` 이 참이다.
- **새 키의 기기와 옛 판 봉투:** 이 기기의 판보다 낮은 판의 봉투는 보류하지 않고 건너뛴다(교체 도중 새 연결 코드로 붙은 기기). 교체한 기기가 다시 봉해 올리면 새 순번으로 온다.
- **해제 뒤 권고:** 기기 목록(`DeviceList.revoked_since_key_change`)은 마지막 키 교체 뒤(교체한 적이 없으면 계정을 만든 뒤) 해제한 기기 수다. 0 보다 크면 「동기화」 화면이 키 교체를 권한다. 다른 기기가 「연결 끊기 → 새 연결 코드」로 다시 붙는 동안에는 끊기가 그 기기를 해제하므로 잠깐 1 로 보이고, 같은 기기 ID 로 다시 붙으면 해제가 풀려 0 으로 돌아간다.
- **CLI 와 앱:** `talkloft sync rotate-key` 는 앱과 다른 프로세스라 앱의 「한 번에 하나」 잠금을 함께 쓰지 않는다. 앱이 옛 키를 읽은 직후 CLI 가 교체하면 앱의 그 한 번이 `key_version` 보류를 적고 CLI 의 진행 비우기와 엇갈릴 수 있다(`sync now` 와 같은 종류). 앱이 켜져 있으면 「동기화」 화면에서 바꾼다.

## 복구

D-71 「복구본」의 흐름이다. 모든 기기를 잃었거나, 다른 기기가 키를 바꿔 이 기기의 키가 옛 판일 때 쓴다.

- **복구 초대:** 관리자가 `talkloft-server invite create --recover <계정 ID>` 로 만든다. 링크는 `<서버 주소>/recover/<코드>` 이고 초대처럼 한 번·기본 7일이다. 앱은 `parse_recovery_link` 로 나눠 `/v1/connect/recover` 로 보낸다. 서버는 그 계정에 복구본이 없으면 초대를 쓰지 않고 409 `no_recovery_key` 로 거절한다 — 붙어도 키를 되찾을 길이 없다. 복구 초대 코드는 새 계정 초대 주소(`/v1/connect/invite`)에서 쓰지 못하고, 새 계정 초대 코드는 복구 주소에서 쓰지 못한다(`invite.recover_account_id` 로 가린다).
- **키 복구**(host `recover_key`): 기기 토큰으로 `/v1/recovery-key/get` 에서 복구본과 계정의 지금 키 판을 받아 암호문구로 연다. 복구본이 없으면 `no_recovery_key`, 복구본의 판이 계정의 판보다 낮으면 `recovery_stale`(옛 키를 감쌌다 — 정직한 서버는 교체 때 바꾸거나 지우므로 생기지 않는다), 열리지 않으면 `wrong_passphrase` 다. 되찾으면 지금 키로 두고 `previous`·`next` 를 지운 뒤 이 기기의 진행을 비운다(`reset_for_new_key`). 다음 동기화가 처음부터 받아 합친다.
- **복구 초대로 붙기**(host `connect_recovery`): 붙어 기기 토큰만 두고(지난 연결의 키 자리는 모두 지운다) 바로 키 되찾기를 한다. 암호문구가 틀리면 이 기기는 키 없이 연결된 채로 남고(초대는 이미 썼다), 상태의 `needs_key` 가 참이라 화면이 「동기화 키 복구」 카드로 다시 넣게 한다. 되찾으면 연결 코드로 붙을 때처럼 몫 고르기와 첫 동기화(④)로 간다 — 복구본은 이미 있으므로 ③(복구 암호문구 정하기)을 지나지 않는다. 처음에 맞혔든 「동기화 키 복구」에서 나중에 맞혔든 같다: `recover_key` 는 되찾기 전에 키가 아예 없었는지(`RecoveredKey::fresh`)를 돌려주고, 앱은 그때 ④를 기다리며(타이머를 멈춤) 화면이 몫 고르기로 간다. 새 기기의 처음 값은 지금 시각이라 서버의 옛 톰스톤을 이길 수 있어 「변경」을 고를 자리가 필요하다. 옛 키만 있던 기기(`fresh` 가 아님)는 곧 합치기로 돈다.
- **복구본을 둘 때**(`/v1/recovery-key`): 서버는 감싼 키 판이 계정의 지금 판일 때만 받는다(아니면 409 `stale_key`).

## 봉투

```text
평문 (JSON)   {collection, key, updated_at, updated_by, deleted_at, position, body, schema}
연관 데이터   칸("talkloft-sync/v1/row") ‖ 칸(계정 ID) ‖ 칸(컬렉션) ‖ 칸(row_id) ‖ 칸(키 판 4바이트)
암호          XChaCha20-Poly1305, 논스 24바이트 무작위
와이어        {row_id, collection, key_version, nonce(base64), ciphertext(base64)}
```

- 평문은 행 하나다. 테이블에 없는 열은 `null` 이다(문서 행의 `position`, 용어의 `body`). 지운 행은 그 칸을 적지 않는다(`DeletedPlain`) — 옛 앱도 없는 칸을 `null` 로 읽고, 지운 때가 들어가는 만큼 줄여야 용어를 지울 때 봉투가 커지지 않는다. 본문이 있는 행은 내용을 지키므로 지우면 12자쯤 커지고, 저장 한도에 막히면 내용을 뺀다. `body` 는 설정 DB `body` 열의 JSON 문자열 그대로, `schema` 는 쓴 앱의 설정 DB 스키마 판이다.
- D-71 은 연관 데이터에 「몫 이름」을 넣는다고 적었다. 문서 행은 몫이 키(문서 이름)로 갈려 서버가 볼 수 있는 자리에 몫을 두면 그만큼 더 알리게 되므로, 컬렉션(테이블 이름)을 넣는다. 서버가 봉투를 다른 계정·다른 컬렉션·다른 행 자리로 옮기면 열리지 않는다는 뜻은 같다.
- **열 때의 순서**(`envelope::open`): 키 판이 이 기기 것인지 → 복호화(실패면 `Undecryptable`) → 평문에서 `schema` 만 먼저 읽어 이 앱보다 새 판이면 나머지를 읽지 않고 `NewerSchema` → 전체를 읽고 평문의 컬렉션·키로 만든 행 이름이 봉투의 것과 같은지(다르면 `Malformed`, 키를 가진 쪽이 다른 행의 평문을 이 자리에 잠근 것) → 모르는 컬렉션이면 `UnknownCollection`(건너뜀) → 열 모양(`position`·`body` 유무)이 테이블과 맞는지.

## 충돌 규칙

```mermaid
flowchart TD
    r[받은 판 R] --> l{이 기기에<br/>그 행이 있나}
    l -->|없음| take[R 로 바꾼다]
    l -->|있음 L| c{"(updated_at, updated_by)<br/>R 과 L 비교"}
    c -->|R 이 나중| take2["R 로 바꾼다<br/>L 이 올리지 못한 다른 값이면 「진 변경」에 센다"]
    c -->|같음| same[그대로]
    c -->|L 이 나중| keep[그대로, 다음 푸시가 L 을 올린다]
```

- 비교는 `merge::compare`: 시각이 크면 나중, 같으면 기기 ID 가 큰 쪽. 기기 ID 는 ULID 라 값 순서와 글자 순서가 같다.
- 지우기도 한 판이다. 톰스톤이 나중이면 지워지고, 지운 뒤 다른 기기가 같은 키를 다시 더했으면 되살아난다.
- 「진 변경」(`PullReport::overwritten`)은 로컬 판이 `sync_row` 의 판과 다르고(올리지 못했고) 받은 판과 내용(지워짐 여부·`position`·`body`)도 다를 때만 센다. 「동기화」 화면의 「다른 기기의 더 나중 값으로 바뀜」이 이 수다.
- `position` 은 받은 그대로 둔다. 같은 값이 생겨도 읽는 순서 `(position, 키)` 가 정해져 있다. 사람이 같은 값의 두 이웃 사이에 넣을 때 그 구간을 새로 매기는 일은 설정 쓰기 경로(host `settings::rows::positions`)가 한다: 지금 순서를 지키는 가장 긴 항목들을 `(position, 키)` 로 고르므로 같은 값이라도 키 순서가 원하는 순서와 맞으면 그대로 두고(끝에 더하는 쓰기는 같은 값의 두 행을 고치지 않는다), 같은 값의 두 이웃 사이에 넣거나 같은 값끼리 순서를 바꿀 때만 앞 이웃은 두고 뒤쪽의 같은 값 구간을 이 쓰기 안에서 새로 매긴다.

## 프로토콜

HTTPS 위의 JSON 이다. 요청과 응답마다 `protocol`(지금 1)을 싣고, 모르는 판은 서로 거절한다. 한 요청의 행·한 쪽의 행은 `MAX_ROWS_PER_REQUEST`(500)개까지다. 주소·인증 머리말·오류 본문은 아래 「HTTP 와 인증」.

| 요청 | 본문 | 응답 |
| --- | --- | --- |
| 푸시 | `{protocol, rows: [{base_seq, envelope, replaces?}]}` | `{protocol, accepted: [{row_id, seq}], rejected: [{row_id, current_seq}]}` |
| 풀 | `{protocol, since, limit}` | `{protocol, rows: [{seq, envelope}], has_more, last_seq, key_version}` |

### 서버 규칙

`MemoryServer` 가 이 규칙의 정본 구현이고, 서버(`talkloft-sync-server`)는 같은 질문에 같은 답을 내는지 실제 HTTP 로 시험한다(아래 「시험」).

- 계정마다 순번 하나가 1부터 늘어난다. 0 은 「아무것도 받지 않음」이다.
- 행(`row_id`)마다 마지막으로 받은 봉투 하나만 둔다. 덮인 옛 순번은 풀에 다시 오지 않는다.
- 푸시는 행마다 따로 판정한다. 그 행의 지금 순번이 `base_seq` 와 같을 때(없는 행은 `base_seq` 가 `null` 일 때)만 받고 새 순번을 매긴다. 다르면 그 행만 거절하고 지금 순번을 알린다(행 단위 비교 후 교체).
- 풀은 `since` 보다 큰 순번의 행을 순번 오름차순으로 `limit` 개까지 주고, 더 있으면 `has_more`. 봉투가 아주 커서 한 쪽이 16 MiB(`MAX_PAGE_CHARS`)를 넘으면 `limit` 에 못 미쳐도 나누고 `has_more` 다. `last_seq` 는 그 계정에 마지막으로 매긴 순번이다(받을 행이 없어도 싣는다, 아래 「되감긴 서버」).

이 규칙과 위 충돌 규칙이 함께 서버의 상태를 늘 「모든 기기가 합친 결과」로 둔다: 기기는 서버 판을 받아 합친 뒤에만 올릴 수 있고(그렇지 않으면 거절), 합친 결과가 서버 판과 다르면 그것은 더 나중 판이다. 그래서 행마다 서버 판은 판 순서로만 커지고, 새 기기는 서버의 지금 상태만 받으면 된다.

## HTTP 와 인증

주소는 서버 주소 뒤에 붙인다(리버스 프록시의 경로 접두어를 가질 수 있다). 모두 `POST` JSON 이고(상태 확인·초대 안내만 `GET`), 본문에 `protocol` 을 싣는다. 주소 상수는 `talkloft_sync_proto::path` 다.

| 주소 | 인증 | 본문 → 응답 | 뜻 |
| --- | --- | --- | --- |
| `/v1/push` | 기기 | `PushRequest` → `PushResponse` | 위 「서버 규칙」 |
| `/v1/pull` | 기기 | `PullRequest` → `PullResponse` | 위 「서버 규칙」 |
| `/v1/connect/invite` | 없음 | `ConnectRequest` → `ConnectResponse` | 초대 코드로 새 계정과 첫 기기 |
| `/v1/connect/link` | 없음 | `ConnectRequest` → `ConnectResponse` | 연결 토큰으로 그 계정에 기기 하나 더 |
| `/v1/link-token` | 기기 | `Empty` → `LinkTokenResponse` | 새 기기에 건넬 연결 토큰(10분, 한 번) |
| `/v1/devices` | 기기 | `Empty` → `DeviceList` | 해제하지 않은 기기(이 기기 표시) |
| `/v1/devices/revoke` | 기기 | `RevokeDevice` → `Empty` | 같은 계정의 기기 해제(자기 자신도 된다). 그 기기 토큰과 그 기기가 만든 연결 토큰이 무효가 된다. 해제는 서버 접근만 끊는다 — 그 기기가 가진 동기화 키는 남는다(D-71 「대가」). 기기 목록이 키 교체를 권한다(위 「키 교체」) |
| `/v1/recovery-key` | 기기 | `PutRecoveryKey` → `Empty` | 복구본을 두거나 바꾼다. 감싼 키 판이 계정의 지금 판이어야 한다 |
| `/v1/recovery-key/get` | 기기 | `Empty` → `RecoveryKeyResponse` | 복구본(없으면 `null`)과 계정의 지금 키 판(위 「복구」) |
| `/v1/connect/recover` | 없음 | `ConnectRequest` → `ConnectResponse` | 복구 초대 코드로 기존 계정에 기기 하나. 복구본이 없으면 초대를 쓰지 않고 거절 |
| `/v1/key/rotate` | 기기 | `RotateKey` → `Empty` | 계정의 키 판 올리기(위 「키 교체」) |
| `GET /healthz` | 없음 | → `ok` | 컨테이너 상태 확인. 앱은 부르지 않는다 |
| `GET /invite/<코드>` | 없음 | → 안내 글 | 초대 링크를 브라우저로 열었을 때. 코드를 보지도 쓰지도 않는다(링크 미리보기가 초대를 써 버리지 않게) |
| `GET /recover/<코드>` | 없음 | → 안내 글 | 복구 초대 링크를 브라우저로 열었을 때. 초대 링크와 같다 |

- **인증:** `Authorization: Bearer <기기 토큰>`. 릴레이만 쓰는 기기(`relay`)의 토큰은 동기화 주소에서 `unauthorized` 다([통합 서버](server.md) 「기기의 종류와 릴레이」). 토큰·초대 코드·연결 토큰은 서버가 256비트 무작위로 만들고(base64url), 서버 DB 에는 SHA-256 해시만 둔다. 무작위가 256비트라 맞혀 보기 횟수 제한은 두지 않는다.
- **기기 ID:** `ConnectRequest.device_id` 는 이 기기 ID(설정 DB `device_id`, 행의 `updated_by`)다. 서버는 기기 ID 를 따로 매기지 않는다 — `sync_state.device_id` 와 서버의 기기 ID 가 같은 값이다. 같은 계정에 같은 ID 로 다시 붙으면 이름과 토큰을 바꾸고 해제를 푼다(붙이려면 초대 코드나 연결 토큰이 있어야 하므로 그것을 가진 쪽을 그 기기로 본다). 기기 이름은 서버가 평문으로 안다.
- **초대 링크:** `<서버 주소>/invite/<초대 코드>`. 관리 명령 `invite create --public-url` 이 찍고, 앱은 `parse_invite_link` 로 서버 주소와 코드로 나눠 `/v1/connect/invite` 로 보낸다. 초대는 한 번, 기본 7일이다. QR·연결 코드(`talkloft-sync:` URI)에는 서버 주소와 연결 토큰·동기화 키를 싣는다 — 형식은 아래 「연결 코드」.
- **오류:** HTTP 상태와 `ErrorResponse {protocol, error, message}`. `error` 는 `protocol`(400, 앱을 올리라고 알림)·`unauthorized`(401, 없거나 해제된 토큰)·`invalid_code`(403, 없거나 쓴 것이거나 지난 코드·토큰)·`not_found`(404)·`bad_request`(400)·`too_large`(413)·`stale_key`·`key_conflict`·`no_recovery_key`(409, 위 「키 교체」·「복구」)·`internal`(500)·`limit_exceeded`(402, 계정의 저장량이나 기기 수 한도)·`rate_limited`(429, 요청이 너무 잦거나 서버가 큰 올리기를 받는 중). 뒤의 둘은 머리말 `Talkloft-Limit`·`Retry-After` 로 까닭과 때를 알리고 본문의 칸은 같다([통합 서버](server.md) 「한도」·「늘 걸리는 보호」). `message` 는 영어이고 요청의 값을 되읊지 않는다(본문 해석 오류는 종류와 자리만). 판은 본문의 `protocol` 만 먼저 읽어 보므로, 다른 판의 요청은 모양이 달라도 `protocol` 오류다. `HttpTransport` 는 `unauthorized` 를 `TransportError::Unauthorized`, `protocol` 을 `ProtocolMismatch`, `invalid_code` 를 `InvalidCode`, 409 셋을 `StaleKey`·`KeyConflict`·`NoRecoveryKey`, 머리말이 `storage`·`devices` 인 402 를 `LimitExceeded`, `requests-per-minute` 인 429 를 `RateLimited`, 연결 실패·시간 초과(요청 하나 60초)를 `Unreachable`, 나머지(머리말이 없거나 모르는 한도 포함)와 JSON 이 아닌 오류 쪽(리버스 프록시)을 `Server` 로 돌려준다.
- **리다이렉트:** `HttpTransport` 는 같은 서버 안이라도 리다이렉트를 따라가지 않고, 3xx 를 상태 코드가 든 `Server` 로 돌려준다. 따라가면 연결 코드·감싼 키·봉투·기기 토큰이 사용자가 설정하지 않은 주소로 갈 수 있다([구현 안내](../implementation-guide.md) 규칙 11).
- **프록시:** `HttpTransport` 는 서버 주소의 스킴이 `http` 이거나 호스트가 루프백(`localhost`, 루프백 IP)이면 프록시를 쓰지 않고 바로 붙는다(`ClientBuilder::no_proxy`, 환경 변수 프록시와 macOS 시스템 프록시를 함께 끈다). 막지 않으면 reqwest 는 평문 `http` 요청을 환경 변수 프록시(`HTTP_PROXY`·`ALL_PROXY`)로 보내고, `talkloft-engine` 이 reqwest 의 `system-proxy` 를 켜는 데스크톱 앱·CLI 빌드에서는 macOS 의 웹 프록시(HTTP)로도 보낸다. macOS 쪽은 시스템 설정의 우회 목록을 보지 않아, 사설망을 우회 목록에 넣어도 거친다. `http` 는 연결 화면이 루프백·사설망 주소에만 받으므로(아래 「연결 코드」의 `check_server_url`) 늘 이 기기나 사설망으로 간다 — 프록시를 거치면 프록시가 연결 코드·감싼 키·기기 토큰을 평문으로 보고, 사설망에는 프록시가 대개 닿지도 못한다. 그 밖의 `https` 는 환경 변수 프록시(`HTTPS_PROXY`·`ALL_PROXY`, 예외는 `NO_PROXY`)를 따르고, 데스크톱 앱·CLI 빌드에서는 macOS 의 보안 웹 프록시(HTTPS)도 따른다(시스템 설정의 우회 목록은 보지 않는다). 회사망에서는 프록시 없이 밖으로 못 나가기 때문이다.
- **겉모양 검사:** 서버는 봉투를 열지 못하지만 정직한 클라이언트가 만들 수 없는 봉투는 받지 않는다 — `row_id` 는 base64url 1~128자, `collection` 은 `a-z0-9_` 1~64자, `key_version` 은 1 이상, `nonce` 는 24바이트, `ciphertext` 는 16바이트(태그) 이상이고 `MAX_CIPHERTEXT_CHARS`(base64 256 KiB) 이하. 하나라도 틀리면 그 푸시를 통째로 거절한다(400·413). 받아 두면 모든 기기의 그 몫이 보류된다(위 「보류」). 컬렉션 이름의 목록은 보지 않는다 — 컬렉션을 더하는 클라이언트 판(작업 D)이 서버를 올리지 않아도 되게.
- **크기:** 한 푸시는 `MAX_ROWS_PER_REQUEST` 행까지(넘으면 413). 푸시 본문 상한 `MAX_PUSH_BODY_BYTES` 는 행 수 상한 × (봉투 상한 + 1 KiB)다 — 클라이언트는 행 수로만 쪽을 나누므로, 이보다 작으면 정상 푸시가 영영 413 으로 막힌다. 이 큰 상한은 인증된 푸시에만 건다(인증은 본문을 읽기 전에 본다). 나머지 모든 주소, 특히 인증 없는 연결 주소(복구 연결 포함)는 `MAX_SMALL_BODY_BYTES`(16 KiB)다 — 누구나 큰 본문으로 서버 메모리를 채우지 못하게.

## 서버 저장소

계정 DB 의 파일·테이블·트랜잭션은 [통합 서버](server.md) 「계정 DB」가 원본이다.

## 서버 운영

실행·관리 명령·배포·백업은 [통합 서버](server.md)가 원본이다. **서버의 계정 DB 는 백업·스냅숏에서 되돌리지 않는다**([통합 서버](server.md) 「백업과 되돌리기」).

## 한 번의 동기화

```mermaid
sequenceDiagram
    participant H as 호스트(runtime·Android)
    participant C as SyncClient
    participant DB as 설정 DB
    participant S as 서버
    H->>C: sync_now(store, transport, gate)
    C->>S: 풀(since = pull_seq) … has_more 동안
    S-->>C: 봉투들
    C->>C: 열기 → 몫별로 나누기
    loop 켜져 있고 이번에 보류가 아닌 몫마다
        C->>DB: 쓰기 트랜잭션: 합치기·put_received·sync_row
        C->>H: gate.check(몫, 트랜잭션)
        alt 통과
            C->>DB: 커밋
        else 거부
            C->>DB: 롤백, 보류로 적음
        end
    end
    C->>DB: pull_seq, 보류 적기
    C->>S: 푸시(올리지 못한 행, base_seq = sync_row.server_seq)
    S-->>C: 받음·거절
    C->>DB: 받은 행의 sync_row
    opt 거절이 있으면(이어서 세 번까지)
        C->>S: 풀 → 푸시
    end
```

- 풀의 쪽은 순번이 `since` 보다 크고 쪽 안에서 오름차순이어야 한다. 아니면 `TransportError::Server` 로 멈추고 아무것도 적지 않는다 — 순번이 늘지 않는 쪽을 `has_more` 로 계속 주는 서버 하나에 풀이 끝나지 않고 메모리를 먹지 않게 한다(클라이언트에 타이머가 없다).
- 몫마다 한 트랜잭션이다. 몫 안의 참조(프로필 `default` ↔ 프로필 행)가 반쯤 들어오지 않게 몫 단위로 얹고 몫 단위로 보류한다.
- 풀은 이 기기가 받은 판이든 이 기기 판이 이기든 그 행의 `sync_row` 를 받은 순번·받은 판으로 적는다. 이 기기 판이 이겼으면 그 판이 `sync_row` 와 달라 다음 푸시에 오른다.
- 푸시는 켜져 있고 보류가 아닌 몫의 올리지 못한 행(톰스톤 포함)을 올린다. 받은 행은 보낸 판으로 `sync_row` 를 적는다 — 보내는 사이에 이 기기에서 또 고쳤으면 그 판은 여전히 다르게 남아 다음에 오른다.
- 푸시 거절이 세 번 이어지면(`MAX_REJECTED_PUSHES`) 멈추고 `gave_up` 을 알린다. 다음 때에 다시 한다.
- 전송 오류(오프라인 등)는 그 자리에서 `SyncError::Transport` 로 끝난다. 이미 커밋한 몫과 `sync_row` 는 그대로이고, 올리지 못한 변경은 로컬 행의 판과 상태 표가 기억한다.

### 저장 한도를 넘었을 때

서버의 저장 한도는 늘어나는 푸시를 통째로 거절한다([통합 서버](server.md) 「한도」). 푸시가 `LimitExceeded(Storage)` 면 `SyncClient` 가 그 자리에서 나눠 다시 올린다. **한도에 막히기 전에는 요청도 봉투도 앞과 같다.**

1. 서버에 있는 행을 지우는 것만, 내용 없이 올린다.
2. 서버에 내용을 품은 채 남은 지운 행을 내용 없이 다시 올린다(`drop_deleted_content`). 봉투가 작아지는 것만 올린다. 서버의 행을 받아 열어 보고 정하므로 다른 기기가 지운 것도 비운다. 어디까지 훑었는지(`swept`)는 host 가 이번 실행 동안 기억한다.
3. 남은 것을 설정과 기록으로 나눠 올린다. 한쪽이 막혀도 다른 쪽은 올린다.
4. 서버에 없는 행의 지운 표시를 올린다. 자리가 없으면 **오류 없이** 이 기기에 두고 다음에 다시 해 본다.

- **내용 없음의 꼴:** 설정은 본문이 `{}`, 기록은 글·앱·프로필 칸이 빈 것이다. 본문 칸은 남긴다 — 없으면 옛 앱이 열지 못해 그 몫을 보류한다.
- **판은 그대로다.** 이미 지운 기기는 받아도 제 행을 두고, 아직 살아 있는 기기는 지운다. 처음 붙는 기기는 지운 항목의 옛 내용을 받지 않는다. 같은 판의 내용이 기기마다 다를 수 있는 것은 지운 행뿐이다.
- 이 기기의 DB 에 있는 지운 행은 고치지 않는다.
- **서버에 없는 행의 지운 표시**는 추가했다가 막혀 도로 지운 항목이다. 화면에서 이미 사라져 사람이 할 수 있는 일이 없으므로 오류로 남기지 않고, 「업로드 대기」 수(`pending_count`)에도 넣지 않는다. 한도에 막히지 않으면 앞처럼 올린다: 되감긴 서버에서는 전에 올렸던 지운 표시도 이 꼴이라, 이 기기가 없어진 뒤 다른 기기가 옛 값을 다시 올리면 되살아난다. 두는 동안에도 이 기기의 행은 남아 있어 다른 기기가 같은 키를 올리면 판을 견줘 나중 쪽이 이긴다.
- **지운 발화의 수정**도 서버에 없으면 함께 둔다. 발화를 지워도 수정은 톰스톤이 되지 않아, 수정만 올라가면 다른 기기가 기록 몫을 보류한다.
- **얼마나 비는가**(봉투의 행 이름·논스·암호문 글자 수). 저장량의 대부분은 기록이다. 하루 100번이면 1년에 약 3,600만 자이고, 처음 설정(프로필 셋과 문서 하나)은 약 3,000자, 용어 100개는 약 3만 3천 자다. 그래서 화면은 사전이나 프로필을 삭제하라고 안내하지 않는다.

| 행 | 살아 있을 때 | 내용 없이 지운 뒤 |
| --- | --- | --- |
| 용어 하나(3글자) | 331 | 327 |
| 처음 프로필 하나 | 563~1,375 | 약 340(계산) |
| 발화 하나(32글자) | 1,007 | 631 |
| 발화 하나(198글자) | 2,591 | 631 |

- 3이 막히면 `limit_exceeded` 로 끝난다. 변경은 이 기기에 남아 자리가 나면 올라간다.

### 보류

| 사유 (`held_reason.kind`) | 언제 |
| --- | --- |
| `newer_schema` | 받은 행이 이 앱보다 새 값 판이다(설정 몫은 설정 DB 스키마 판, 기록 몫은 기록 값 판 — 위 「받아쓰기 기록 몫」). 앱을 올리라고 알린다. 봉투의 `schema` 는 쓴 앱의 판이라, 더 새 판 기기가 올린 행은 그 몫의 무엇이든(예: 3판 기기의 용어·치환·프로필·프롬프트, D-76) 모두 보류된다 — 한쪽만 앱을 올리면 그동안 다른 쪽은 아무 몫도 받지 않는다 |
| `key_version` | 다른 기기가 키를 바꿔 계정의 키 판이 이 기기의 것보다 높다(위 「키 교체」). 켜진 몫이 모두 보류되고, 새 연결 코드로 다시 연결하거나 복구 암호문구로 새 키를 되찾으면 풀린다 |
| `unreadable` | 열리지 않거나 모양이 틀린 봉투, 꼴이 틀린 `position` |
| `rejected` | 얹은 결과가 이 기기의 검증(`ApplyGate`)을 통과하지 못했다. `message` 에 이유(진단 줄). 받은 값이 이 기기에 없는 언어 팩을 고른 것이면 그 팩 `id` 를 `missing_language_packs` 에 따로 두고 그 진단 줄은 `message` 에서 뺀다(D-76 작업 F, 팩 본문은 동기화하지 않는다). 칸은 비면 저장하지 않아 이 칸이 생기기 전의 사유도 그대로 읽힌다 |

- 읽지 못한 행은 키를 모르므로 그 컬렉션이 걸친 몫을 모두 보류한다(문서 행이면 프로필·사전·프롬프트 셋, 기록 컬렉션이면 기록 몫 하나). 더 새 판 행도 평문을 읽지 않아 같다 — 3판 기기가 올린 `language` 문서 행 하나로 2판 기기는 프로필·사전·프롬프트 몫을 모두 `newer_schema` 로 보류한다(sync 시험 `newer_schema_language_row_holds_every_scope_of_the_document_collection`).
- 「동기화」 화면은 몫 줄 아래에 사유 문구를 보인다(`syncLogic.ts` `heldText`). `rejected` 에 `missing_language_packs` 가 있으면 팩 문구가 먼저 오고, 다른 진단 줄이 남았으면 일반 문구(「이 기기에서 고치면 다음 동기화가 다시 얹어요」)와 그 줄이 뒤따른다. 팩 `id` 만 보이고 팩 내용은 없다(이 기기에 없다).
- 보류한 몫의 받은 행은 하나도 얹지 않고, 그 몫의 이 기기 변경도 올리지 않는다(올리면 서버의 새 판을 옛 판으로 덮는다).
- 받은 순번은 보류된 몫의 이번 풀의 가장 이른 순번 앞까지만 올린다(`held_from_seq - 1`). 다음 풀이 그 행들을 다시 받아 다시 얹어 본다 — 사람이 이 기기에서 고쳤으면(제공자 추가 등) 통과하고 보류가 풀린다. 다른 몫의 행도 다시 받지만 같은 판이라 바뀌지 않는다.

### 몫 켜고 끄기, 연결

- `connect` 는 `sync_state` 를 적는다(받은 순번 0). 기기 토큰은 그 전에 `HttpTransport::connect_invite`·`connect_link` 로 받는다(아래 「HTTP 와 인증」). host 의 `SyncDriver::connect_invite`·`connect_code` 가 이 둘을 잇고 키·토큰을 보안 저장소에 둔다(아래 「호스트가 할 일」). 초대 링크로 붙는 첫 기기가 동기화 키를 만들고(`SyncKey::generate`), 연결 코드로 붙는 기기는 코드의 키를 쓴다.
- `set_scope_enabled` 로 꺼진 몫을 켜면 받은 순번을 0으로 되돌린다. 꺼진 동안의 풀은 그 몫의 행을 건너뛰고 순번만 올렸기 때문이다.
- `disconnect` 는 동기화 상태 표를 지운다. 로컬 값은 남는다. 보안 저장소의 키·토큰은 호스트가 지운다.

### 첫 동기화

연결 흐름 ④(D-71 「첫 동기화가 기기의 기존 값과 만날 때」)는 `SyncClient::preview_first` 로 서버의 지금 행을 받아(쓰지 않는다) 두 방식이 몫마다 바꿀 수를 센 뒤 `sync_first(mode)` 로 돈다.

| 방식 | 받은 행 | 서버에 없는 이 기기의 항목 | 수(`FirstSyncCounts`) |
| --- | --- | --- | --- |
| 합치기(`Merge`, 기본) | 평소의 충돌 규칙 | 그대로 두고 올린다 | `from_server`: 서버 판이 이기거나 새로 오는 것, `kept_local`: 이 기기 판이 이기거나 이 기기에만 있는 것 |
| 바꾸기(`Replace`) | 판을 견주지 않고 서버 판을 얹는다 | 지운다(이 기기 시각의 톰스톤, 다음 푸시가 올린다) | `from_server`: 값이 다른 것, `removed_local`: 지울 것 |

- **바꾸기는 서버에 없는 이 기기의 문서 `language` 를 지우지 않는다**(`kept_by_replace`). 2판 앱은 이 문서를 모르므로 서버에 없는 것은 「다른 기기가 언어를 고르지 않았다」가 아니라 「고를 수 없었다」일 수 있다. 지우면 판 올림이 적은 `hide`(1단계 처음 사전에서 지운 항목 끄기, [언어 팩](language-packs.md) 「기존 사용자와 새 사용자」)가 사람 뜻 없이 사라지고, 그 톰스톤이 지금 시각이라 다른 기기가 나중에 판을 올리며 적을 `hide`(처음 값 시각)도 이긴다. 남긴 `language` 는 이 기기 값으로 올라가고, 미리보기의 바꾸기 수에서 「이 기기 값 올림」(`kept_local`)으로 센다. 서버에 `language` 가 있으면 평소처럼 서버 값으로 바뀐다. 화면의 바꾸기 고르기 아래에 「서버에 받아쓰기 언어 고르기가 없으면 이 기기의 것을 남겨 올려요」를 보인다.
- 바꾸기도 같은 gate·같은 변경 기록(`sync`)을 지난다. 지운 항목도 `ScopeChange` 의 행(`after` 는 톰스톤)이라 바꾸기 전 값이 남는다. 서버에 행이 하나도 없는 몫도 본다 — 바꾸기를 고르면 그 몫의 이 기기 항목이 모두 지워진다(미리보기에 그 수가 보인다).
- **받기 전 언어 고르기의 알림**(D-76 작업 C 가 넘긴 몫): 이 기기의 `language` 가 합치기에서 서버의 것을 이기는데 서버 쪽에 다른 `hide` 가 있으면 미리보기의 `language_hide_at_risk` 가 참이고, 화면이 합치기 아래에 「다른 기기에서 지운 처음 사전 항목이 언어 팩 항목으로 다시 켜질 수 있어요 — 합친 뒤 「<팩> 팩에서」에서 끄거나 바꾸기를 고르세요」를 보인다. 막지는 않는다(사람이 이 기기에서 고른 값이다). `hide` 는 문서 본문의 칸 이름 하나로만 본다(이 크레이트는 config 를 모른다).
- 첫 동기화 뒤에는 평소 동기화(합치기)다. 데스크톱은 연결한 뒤 ④를 고를 때까지 타이머를 멈춘다(앱을 다시 켜면 풀리고 합치기로 돈다).

### 연결 코드

QR 과 연결 코드 글자는 같은 내용이다(`talkloft_sync::LinkCode`): `talkloft-sync:1?server=<서버 주소>&token=<연결 토큰>&key=<키 판>.<동기화 키>`. `1` 은 형식 판이고(더 새 판이면 `NewerFormat` 으로 거절해 앱을 올리라고 알린다), 값은 URL 쿼리 인코딩, 동기화 키는 base64url(채움 없음) 32바이트다. 연결 토큰은 10분·한 번이라 코드도 그렇다. 코드에 동기화 키가 들어 있어 `Debug`·로그에 내지 않고, 앱은 화면에 보일 때만 만든다(QR 은 앱 셸이 SVG 경로로 그린다, 오류 정정 M). 보안 저장소에는 동기화 키를 같은 `<키 판>.<base64url>` 글자로 둔다(이름 `talkloft-sync-key`, 기기 토큰은 `talkloft-sync-device-token`, 키 교체 도중의 옛 키·새 키는 `talkloft-sync-key-previous`·`talkloft-sync-key-next`, 새 키의 복구본은 `talkloft-sync-key-next-recovery` — 위 「키 교체」). 연결 코드에는 지금 키 하나만 싣는다.

서버 주소는 붙기 전에 `check_server_url` 로 본다(D-71 「서버」): `https` 는 받고, `http` 는 루프백·사설망 주소(`10/8`, `172.16/12`, `192.168/16`, `100.64/10`, IPv6 `fc00::/7`, `localhost`)만 받는다. 이름(도메인)은 풀지 않으므로 `http://<이름>` 은 사설망 이름이어도 거절한다 — 사설망은 주소나 `https`(Tailscale 의 `*.ts.net` 인증서)로 쓴다.

### 되감긴 서버

작업 C 가 아래 두 자리를 모두 구현했다(`SyncClient::pull`·`push`). 서버가 백업·스냅숏에서 되돌려지면 순번이 기기가 이미 받은 것보다 뒤로 간다. 그대로 두면 ① 되돌린 뒤 매긴 순번이 기기의 `pull_seq` 이하라 그 행들을 다른 기기가 **오류 없이** 받지 못하고, ② 기기가 기억하는 `sync_row.server_seq` 가 서버에 없어 그 행의 푸시는 거절만 이어져 `gave_up` 이 된다. 클라이언트는 이것을 알아보고 이 기기의 동기화 상태(받은 순번 0, `sync_row` 비움)를 지운 뒤 처음부터 받고 올린다. 충돌 규칙이 마지막 수정 우선이라 다시 합쳐도 같은 답이 나므로 D-71 의 결정은 그대로다. 알아보는 자리는 둘이고 둘 다 둔다.

- 푸시 거절의 `current_seq` 가 그 행의 `sync_row.server_seq` 보다 작거나 `None`.
- 풀 응답에 서버의 그 계정 `last_seq` 를 싣고(새 칸) `last_seq < pull_seq`. 앞의 것만으로는 아무 행도 올리지 않는 기기가 되감김을 모른다. 프로토콜 1판은 아직 배포 전이라 판을 올리지 않고 칸을 더한다(서버는 `account.last_seq` 를 그대로 싣는다).

- 알아보면 `reset_sync_progress`(받은 순번 0, `sync_row` 비움, 연결과 몫 켜짐은 그대로)를 적고 처음부터 받는다(풀 자리) 또는 다음 풀이 처음부터 받게 한다(푸시 자리, 받은 행의 순번도 되감기 뒤의 것이라 적지 않는다). 한 번의 동기화에서 처음부터 다시 받는 것은 한 번이고, 두 번째부터는 보통 거절로 센다(`MAX_REJECTED_PUSHES` 로 끝난다). 결과는 `PullReport::rewound`·`PushReport::rewound` 다.
- **남는 틈:** 되돌린 뒤 다른 기기가 먼저 올려 서버의 `last_seq` 가 이 기기의 `pull_seq` 이상으로 다시 차면, 아무것도 올리지 않는 이 기기는 그 사이 순번에 매긴 행을 받지 못한다(두 자리 모두 걸리지 않는다). 그 행이 다시 바뀌거나 이 기기가 그 몫의 행을 올리다 거절되면 풀린다. 막으려면 서버의 「판(되돌릴 때마다 바뀌는 값)」이 와이어에 있어야 한다 — 다음 프로토콜 판의 몫으로 남긴다.

악의 있는 서버의 되감기는 이것으로 막지 못한다(서버가 `last_seq` 를 속인다) — 정직한 복원만 다룬다. [통합 서버](server.md) 「백업과 되돌리기」는 그대로다.

## 호스트가 할 일

작업 C 가 `talkloft-host` 의 `sync` 모듈(OS 를 모르는 몫, D-72), runtime 의 `sync_schedule`(데스크톱 타이머), 앱 셸과 CLI 로 구현했다.

- **진입점 `SyncDriver`:** `Host::sync()` 가 하나를 들고, CLI(`talkloft sync status·now`)는 `SyncDriver::new` 로 받아쓰기 구성 없이 만든다(API 키를 읽거나 설정 DB 를 만들지 않는다). `sync_now`·`first_sync`·`preview_first`·`connect_invite`·`connect_code`·`connect_recovery`·`link_code`·`devices`·`revoke`·`set_recovery`·`rotate_key`·`recover_key`·`set_scope`·`disconnect`·`status`. 「연결 해제」는 키 자리 넷(지금·옛·새·새 복구본)과 기기 토큰을 모두 지운다. 한 번의 동기화·연결 바꾸기는 하나씩 돈다(비동기 잠금).
- **서버의 릴레이([D-91](../../adr/d-91-unified-server-admin-console.md) 「앱의 연결」):** `relay_offer` 는 기기 토큰으로 동기화 서버의 `/v1/info` 를 한 번 묻는다. 사람이 누르거나 연결하는 흐름에서만 부른다(규칙 11). 시간 제한은 릴레이 연결 확인과 같다. 401·404·빈 업스트림 목록은 `no_relay` 다. 제안 `RelayOffer` 의 `preselected` 는 쓰는 릴레이(`pipeline.relay`)가 없을 때 참이고, `already_used` 는 쓰는 릴레이가 이미 이 서버의 것일 때 참이다. 판정은 `relay::sync_relay_in_use` 하나이고 「릴레이」 화면의 단추도 그것을 쓴다(같은 origin 이고, 기록까지 맞아 동기화 토큰과 같은 값을 보낼 수 있을 때). 받아들이면 `relay_credentials` 의 주소(스킴은 소문자)·토큰으로 `relay::connect_token` 을 부른다. 「연결 해제」(`disconnect`)는 릴레이를 건드리지 않으므로 앱이 먼저 `relay::disconnect_synced` 를 부른다. 설정에서 사라진 릴레이의 토큰 사본도 여기서 지우고, 키를 잃은 제공자를 결과에 싣는다([D-93](../../adr/d-93-bind-relay-token-to-server.md), [모델 릴레이](relay.md) 「연결과 끊기」).
- **예약 이름([D-94](../../adr/d-94-reserved-secret-names.md)):** 동기화가 보안 저장소에 두는 이름은 모두 `talkloft-sync-` 로 시작하고 키 참조·API 키로 쓰지 못한다. 새 비밀을 더할 때도 이 접두어를 쓴다(host 시험이 `sync.rs` 의 상수를 본다).
- **따로 연 연결:** 동기화는 설정 DB 에 앱의 쓰기 경로와 다른 연결을 연다. 네트워크를 기다리는 동안(요청 하나 60초까지) 설정 화면의 저장을 막지 않고, 같은 행을 동시에 쓰면 SQLite 쓰기 잠금이 한 줄로 세운다. 받은 값의 커밋은 `data_version` 감시가 다른 연결의 커밋으로 알아보고 `poll_settings`(`reload_lock` 안)로 실행 중 설정을 바꾼다 — 단축키 다시 걸기 같은 앱의 후처리도 이 길을 지난다. 앱은 값이 바뀐 동기화 뒤 바로 부르고, Android 도 같다.
- **`SettingsGate`(`ApplyGate`):** 받은 행을 얹은 트랜잭션의 설정 전체를 쓰기 경로와 같은 `LoadedSettings::check` 로 본다(스키마, 없는 STT·LLM 제공자, 프로필 `stt.remote`, 단축키 겹침). 오류면 그 진단(파일·키 경로·사유, 값 없음)이 보류 사유(`rejected`)다. 더해서 **받은 값에 이 기기가 모르는 키가 새로 생기면 보류한다**(경고 「모르는 키다. 무시한다」가 바꾸기 전에는 없던 것): 더 새 판 앱이 더한 키를 옛 판이 무시하면 그 키가 정하는 것(예: 오디오를 보낼 곳)이 사람이 고른 것과 달라진다. 통과하면 같은 트랜잭션에서 바꾼 몫(프롬프트는 바뀐 문서만)의 바꾸기 전 값을 변경 기록 `sync` 로 남긴다. 바꾸기 전 값은 바꾼 뒤의 행에서 `ScopeChange.rows` 의 `before` 로 되돌려 만든다. 판만 다르고 값이 같은 행(두 기기가 같은 처음 값을 따로 만든 것)만 바뀐 풀은 기록을 남기지 않는다. gate 는 설정 행을 쓰지 않는다.
- **키·토큰:** `Secrets` 의 `SecretStore` 에 둔다(이름은 「연결 코드」). 없으면 `missing_secret` 으로 끝나고 서버에 보내지 않는다. `status` 는 보안 저장소를 읽지 않는다 — 키 판(`key_version`)·키 없음(`needs_key`)·교체 중(`rotating`)은 이번 실행에서 마지막으로 키를 다룬 때(동기화·교체·복구·연결)의 기억이고, 아직 다루지 않았으면 `null`(모름)이다. CLI 의 `talkloft sync status` 가 키체인을 건드리지 않게 한 것이라 **CLI 에서는 늘 `null`** 이고 글 출력도 「이 명령은 보안 저장소를 읽지 않는다」로 밝힌다 — 실제 값은 `talkloft sync now` 의 오류(`missing_secret`·`stale_key`)다. 데스크톱 화면은 모름을 「아니다」로 그리고, 앱 시작 때 곧 도는 동기화가 채운다. 몫의 `key_version` 보류에서 오는 `needs_attention` 은 설정 DB 에 있어 재시작 뒤에도 맞다.
- **키 교체·복구의 문구:** 복구 암호문구는 받자마자 감싸거나 열고 로그·변경 기록·결과 값에 넣지 않는다. 동기화 키·암호문구·복구본의 암호문이 교체·복구 중의 로그(가장 자세한 단계까지)와 상태·결과 JSON·변경 기록 어디에도 없는 것을 카나리아 시험(`rotation_and_recovery_leave_no_secret_in_logs_or_output`)이 본다. CLI(`talkloft sync rotate-key·recover·unlock`)는 암호문구를 인자로 받지 않고 표준 입력 첫 줄로만 받는다.
- **오류와 할 일:** `SyncProblem`(기계용 `kind`). 이번 실행의 마지막 오류와 처음 난 때를 기억하고, `needs_attention` 은 기기 토큰 거절(`unauthorized`)·판이 다름(`protocol`)·키 없음(`missing_secret`)·다른 기기가 키를 바꿈(`stale_key`·`key_conflict`, 몫의 `key_version` 보류)·키를 아직 되찾지 못함(`needs_key`)·저장 한도를 넘음(`limit_exceeded`)이면 바로, 그 밖의 오류는 마지막으로 받은 때(`sync_state.updated_at`, 없으면 처음 실패한 때)부터 하루가 지나면 참이다. 처음 실패한 때가 더 이르면 그때부터 센다 — 받기는 되고 올리기만 실패하면 받은 때가 계속 새로워지기 때문이다. 그때는 실패하는 동안에만 있는 데이터 폴더의 `sync_failing_since` 에 두어 앱을 다시 켜도 이어진다. 데스크톱은 이것을 홈·트레이 할 일(`sync_trouble`, 누르면 「동기화」 화면)로 보인다. 정상 동기화는 알리지 않는다.
- **언제 도는가(데스크톱):** `SyncSchedule` 이 앱 시작·설정 창 열기·「지금 동기화」(바로), 설정이 바뀐 5초 뒤(그사이 또 바뀌면 다시 5초, 올릴 것이 없으면 묻지 않는다), 15분마다를 정하고 앱의 루프가 1초마다 시각만 맞춘다. 연결하지 않았으면 서버에 묻지 않는다. 연결 흐름 ④를 고르기 전에는 돌지 않는다.
- **서버 주소:** 붙기 전에 `check_server_url`(위 「연결 코드」). 전송은 받은 주소로 보내기만 한다.
- **기록 몫:** `SyncDriver` 가 동기화 때마다 기록 DB 를 따로 열어 `sync_now_with_history`·`sync_first_with_history` 로 넘긴다(위 「받아쓰기 기록 몫」). 「올리지 못한 변경 수」는 두 몫을 합친 수(`pending_count`)다. `SyncOutcome::changed_settings` 는 받은 기록 행을 세지 않고(실행 중 설정을 다시 읽지 않는다), 기록을 받았는지는 `changed_history` 다.

## 시험

- 단위 시험(`crates/sync/src/tests.rs`, 모듈별 시험): 하위 키, 복구본(틀린 암호문구·계정·키 판, NFC·NFD, 길이 하한, 매개변수 상한), 봉투(행 이름이 키를 숨김, 옮김·바꿔치기·다른 키·다른 계정, 같은 키 바이트의 다른 판, 내용과 행 이름 불일치, 새 판, 모르는 컬렉션), 보류와 다시 얹기, gate 가 받는 바꾸기 전 행과 같은 트랜잭션의 변경 기록, 몫 켜고 끄기, 쪽 나누기, 순번이 늘지 않는 쪽, 보내지 않은 행 이름의 받음, `SettingsRow` 의 `Debug` 가 키를 숨김.
- 세 기기 흉내(`crates/sync/tests/three_devices.rs`): 기기마다 실제 설정 DB(임시 폴더)와 클라이언트, 메모리 서버 하나. 시각(`ManualClock`, 기기마다 어긋나게)과 난수(`Seeded`, splitmix64)를 주입해 결정적이다. 같은 행 동시 수정(진 변경 수, 같은 밀리초면 기기 ID), 풀과 푸시 사이에 끼어든 푸시의 거절, 지우기 대 고치기(되살리기 포함), 같은 `position`, 시계가 늦은 기기·앞선 기기, 오프라인, `config` 문서가 나가지 않음. 그리고 씨앗 셋으로 합쳐 1만 회 넘는 무작위 편집·풀·푸시·동기화·시계 진행·오프라인 뒤 모든 기기와 서버의 행이 같고, 행마다 어느 기기에서든 쓰인 가장 나중 판이 남았는지 본다(`TALKLOFT_SYNC_SIM_STEPS` 로 횟수를 바꾼다).
- 서버 단위 시험(`apps/sync-server/src/db/tests.rs`): 초대 한 번·만료·지우기, 토큰·코드가 DB 파일에 평문으로 없음, 연결 토큰 10분·한 번·같은 계정, 해제한 토큰 거절, 같은 기기 ID 다시 연결, 행 단위 비교 후 교체(같은 요청의 같은 행 포함), 쪽 나누기·`limit` 줄이기, 계정 분리, 다시 열어도 이어지는 순번, 계정 지우기, 복구본, `last_seen_at` 간격.
- HTTP 맞물림(`apps/server/tests/sync_http.rs`): 임시 데이터 폴더의 실제 서버를 루프백 임의 포트에 띄운다. 「서버 규칙」을 같은 차례로 물어 메모리 서버와 실제 서버의 답이 같은지, 실제 클라이언트 세 기기(초대·연결 토큰으로 붙음)가 같은 행 동시 수정·끼어든 푸시의 거절·지우기 대 고치기와 무작위 300걸음 뒤 서버와 같은 행을 갖는지, 1,100행이 푸시·풀 쪽으로 나뉘는지, 초대 링크·기기 목록·해제·복구본, HTTP 오류(상태·본문, 판, 값을 되읊지 않는 문구, 겉모양이 틀린 봉투·너무 큰 푸시), 그리고 틀리게 답하는 가짜 서버(보내지 않은 행 이름의 `accepted`, 순번이 늘지 않는 쪽, JSON 이 아닌 오류 쪽, 꺼진 서버).
- 되감김·첫 동기화(`crates/sync/tests/rewind_and_first_sync.rs`): 풀만 하는 기기가 `last_seq` 로, 다른 기기가 순번을 다시 채운 뒤에는 거절의 `current_seq` 로 되감김을 알아보고 처음부터 받아 수렴하는지, 첫 동기화 미리보기가 아무것도 쓰지 않고 두 방식의 수를 세는지, 합치기·바꾸기의 결과. 연결 코드·서버 주소 검사는 `link` 모듈 시험.
- 기록 몫(`crates/sync/src/history_tests.rs`, 메모리 서버와 실제 기록 DB 파일): 기본 꺼짐, 봉투 평문에 정한 칸만(선택 텍스트·트레이스 없음), 두 기기 수렴(다른 기기의 발화에 단 수정, 만든 기기의 상태 바꾸기), 더 새 기록 값 판은 기록 몫만 보류하고 설정 몫·기록 목록·통계는 그대로, 같은 판의 모르는 `status` 는 `unreadable`, 기록 DB 없이 켠 몫의 거절, 가리키는 발화가 없는 수정의 보류, 첫 동기화 바꾸기가 이 기기 기록을 남김, 되감긴 서버, 끄고 켜기. 첫 올리기 측정은 `#[ignore]`. store 쪽(`crates/store/src/history_sync_tests.rs`): 받은 판 쓰기(동기화 열만, 이 기기 트레이스 열 유지), 틀린 ID·없는 참조 거부, 로컬 쓰기 시각 규칙, 값 판 고정, 설정 DB `sync_row` 를 나눠 읽기, `open_for_sync`.
- host(`crates/host/src/sync/tests.rs`, 메모리 서버): 없는 제공자를 가리키는 받은 프로필의 보류와 제공자를 더한 뒤 다시 얹기, 받아쓰기 언어 고르기·`hide`·프로필 `language` 의 두 기기 왕복(`language_choice_hide_and_profile_language_round_trip_between_two_devices`), 없는 가져온 팩을 고른 받은 `language`·프로필의 보류(`missing_language_packs`)와 그 팩을 가져온 뒤 다시 얹기, 없는 팩과 다른 문제가 함께인 사유, 이 판이 모르는 키를 담은 받은 프로필의 보류, 바꾸기 전 값의 변경 기록과 되돌리기, 같은 처음 값의 두 기기, 상태와 할 일 판정, 연결 전 주소·코드 거절, 연결 끊기. 실제 서버와의 HTTP 맞물림은 `apps/server/tests/sync_host.rs`(초대 → 복구본 → 연결 코드 → 첫 동기화 → 변경 기록 → 기기 해제 → 연결 끊기, 백업으로 되돌린 서버).
- 키 교체(`crates/sync/tests/key_rotation.rs`, 메모리 서버): 새 판이 이미 있는 행의 다시 봉하기(거절돼도 옛 판이 지워지고 나중 판이 남음, 두 방향), 다시 봉한 봉투마다 다른 논스, 다시 봉한 뒤 서버의 봉투가 모두 새 판이고 옛 키로는 아무것도 열리지 않으며 옛 행 이름이 사라짐(새 키 바이트가 옛 것과 다름), 옛 키의 기기가 모든 몫을 보류하고 아무것도 올리지 않다가 새 키로 다시 연결하면 수렴, 풀과 푸시 사이에 낀 교체의 `stale_key`, 알린 뒤 끊긴 교체(같은 교체 다시 알리기, 다른 새 키의 충돌, 새 키로 붙은 기기가 옛 판을 건너뛰고 나중에 받음), 꺼 둔 몫의 행도 다시 봉함, 난수원이 같은 바이트를 내면 키를 만들지 않음. 첫 동기화 바꾸기의 `language` 남기기는 `rewind_and_first_sync.rs`. 서버 몫은 `apps/server/tests/sync_key_rotation.rs`(실제 HTTP: 다시 봉하기와 옛 판 거절, 복구 초대의 거절·한 번·주소 가르기, 복구본 꺼내기·판 검사·교체 때 지움, 새 주소의 해제 토큰 401·인증 전 16 KiB, 해제 뒤 권고 수). host(`crates/host/src/sync/tests.rs`): 교체 → 옛 키의 기기 보류 → 틀린·맞는 암호문구로 되찾기, 복구본이 없거나 옛 판일 때, 끊긴 교체를 다음 동기화가 같은 키로 이어 함, 먼저 바꾼 기기와의 충돌, 다시 봉하기가 남았을 때 두 번째 교체를 막음, 연결 끊기가 키 자리를 모두 지움, 카나리아. CLI(`apps/cli/tests/sync.rs`): 암호문구는 표준 입력으로만, 서버에 닿기 전의 오류.
- 서버 로그(`apps/server/tests/sync_log.rs`): 요청마다 한 줄에 종류·상태·크기·계정·기기가 있고, 본문·토큰·초대 코드·연결 토큰·기기 이름·`row_id`·컬렉션이 로그 어디에도 없다.
