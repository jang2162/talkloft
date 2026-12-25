# 로컬 저장소 스키마 (D-10)

- 상태: 확정. 기록 DB 는 D-10, 설정 DB 는 D-27 이 정하고, 설정 DB 의 동기화 열과 표는 D-71, 언어 팩 표는 D-76 이 더한다.
- 관련 결정: [D-10](../../adr/d-10-storage-schema.md), [D-27 설정 저장](../../adr/d-27-settings-store.md), [D-68 데스크톱 UI 재설계](../../adr/d-68-desktop-ui-redesign.md)(기록 화면), [D-78](../../adr/d-78-insert-failed-status.md)(`status` 의 `insert_failed`), [D-09](config.md)

기록과 수정 로그는 SQLite 파일 하나(데이터 폴더의 `talkloft.db`, [config](config.md) 「위치」: macOS `~/Library/Application Support/talkloft/data/talkloft.db`, Windows `%LOCALAPPDATA%\talkloft\talkloft.db`)에 둔다. 설정·사전·프로필은 같은 폴더의 다른 파일인 설정 DB에 둔다(아래 「설정 DB」). 기록 DB는 2단계 동기화를 위해 처음부터 다음 네 가지를 지킨다.

- 모든 행의 ID는 ULID 문자열이다. 자동 증가 정수는 기기 간에 겹치므로 쓰지 않는다. ULID는 시간순 정렬도 된다. 예외: `prompt_version.id`는 조립된 프롬프트의 해시다(D-17). 내용 주소라 기기 간에 겹쳐도 같은 내용이다.
- ULID는 프로세스 전역 단조 생성기 하나로 만든다. 같은 밀리초에 쓴 행도 ID 순서가 쓴 순서와 같다.
- 모든 행에 `created_at`, `updated_at`(UTC 밀리초)과 `device_id`를 둔다.
- 삭제는 `deleted_at`을 채우는 방식(톰스톤)으로 하고, 실제 행 삭제는 보존 기간 정리 때만 한다.
- 오디오는 저장하지 않는다(`keep_audio` 디버그 설정과, 사용자가 켠 최근 오디오 보관(D-17) 제외).
- 플레이그라운드(D-17)에서 보정 과정을 재현할 수 있도록 트레이스 열(STT 매개변수, 사전 치환 내역, LLM 시도·프롬프트 버전·원본 응답·출력 검사, 말투 변화)과 `prompt_version`·`prompt_proposal` 테이블을 1단계부터 둔다. 목록은 [플레이그라운드의 "저장소 변경"](playground.md#저장소-변경-d-10-확장)에 있다.

## 테이블

```mermaid
erDiagram
    device ||--o{ utterance : records
    utterance ||--o{ correction : "corrected by"
    utterance {
        text id PK "ULID"
        int created_at
        text app_id
        text profile_id
        text raw_text
        text replaced_text
        text final_text
        text status
    }
    correction {
        text id PK "ULID"
        text utterance_id FK
        text corrected_text
        text source
    }
    device {
        text id PK "ULID"
        text name
    }
```

### `device`

기기 하나당 한 행. 이 기기의 행은 첫 실행 때 만든다. 2단계 동기화 뒤에는 다른 기기의 행도 들어온다.

- 어느 행이 이 기기인지는 데이터 폴더의 `device_id` 파일(ULID 한 줄)이 정한다. 동기화하지 않는 로컬 값이라 DB에 두지 않는다.
- 파일이 없으면 행을 새로 만들고 그 ID를 파일에 쓴다. 파일은 같은 폴더의 임시 파일에 다 쓴 뒤 덮어쓰지 않는 방식으로 올리므로, `device_id`는 「없음」 아니면 「완전한 한 줄」뿐이다. 앱과 CLI가 동시에 첫 실행해 이미 파일이 생겼으면 그 파일의 ID를 따르고, 방금 만든 행은 쓰지 않은 채 남는다.
- 파일은 있는데 행이 없으면(DB를 지운 경우) 같은 ID로 행을 다시 만든다. 톰스톤인 행은 되살린다.
- 파일이 ULID가 아니면 덮어쓰지 않고 오류로 알린다. 새 ID로 덮으면 지금까지의 기록이 다른 기기 것이 된다.
- `device_id` 파일을 지우고 DB는 남기면 다음 실행은 새 기기로 등록된다. 그때까지의 기록은 옛 기기 ID로 남는다.

| 열 | 형식 | 설명 |
| --- | --- | --- |
| `id` | TEXT PK | ULID |
| `device_id` | TEXT | 자기 `id`와 같다(모든 행에 `device_id`를 두는 규칙에 맞춘 열) |
| `name` | TEXT | 호스트 이름. 읽지 못하면 `unknown` |
| `created_at`, `updated_at` | INTEGER | UTC 밀리초 |
| `deleted_at` | INTEGER | NULL 가능 |

### `utterance` (받아쓰기 기록)

발화 하나당 한 행. 키를 뗀 뒤 처리가 끝나면(입력, 취소, 실패 모두) 기록한다. 발화 ID는 core가 녹음 세션을 시작할 때 만든다(로그가 발화를 ID로만 가리키므로, D-24). 나머지 테이블의 ID는 저장소가 만든다.

| 열 | 형식 | 설명 |
| --- | --- | --- |
| `id` | TEXT PK | ULID |
| `device_id` | TEXT | `device.id` |
| `created_at`, `updated_at`, `deleted_at` | INTEGER | UTC 밀리초, `deleted_at`은 NULL 가능 |
| `app_id` | TEXT | macOS 번들 ID 또는 Windows 실행 파일 이름 |
| `profile_id` | TEXT | `profiles.yaml`의 `id` |
| `language` | TEXT | 요청한 STT 언어(`stt.language`, 예: `ko`). 엔진에는 모델이 알린 표기(`ko-KR` 등)로 옮겨 넘기지만 여기에는 요청 값을 남긴다([제공자](providers.md) 「STT 제공자」). 자동 감지면 모델이 감지한 언어 |
| `raw_text` | TEXT | 조각별 STT 결과를 이어 붙인 원문 |
| `replaced_text` | TEXT | 사전 치환 후 텍스트 |
| `final_text` | TEXT | 실제로 입력한 텍스트. 취소·실패면 NULL. 미리보기 방식이면 패널에 띄운 정리 결과이고(고친 것은 `correction`의 `preview_edit`), 미리보기에서 `Esc`로 취소한 발화도 그 결과를 남긴다([D-52](../../adr/d-52-preview-cancel-keeps-result.md)). 결과가 나와 패널이나 입력 차례를 기다리다 취소된 발화도 남긴다(`preview_ms` 는 NULL, [D-92](../../adr/d-92-preview-editor-voice-edits.md)) |
| `status` | TEXT | `inserted`, `insert_unconfirmed`(붙여넣기 영수증 없음), `insert_failed`(넣을 글이 있고 앱이 입력 칸에 넣지 못했다고 알림, `final_text` 있음, [D-78](../../adr/d-78-insert-failed-status.md)), `clipboard_only`(포커스 변경 등으로 클립보드에만 남김), `empty`(전사 결과가 비어 입력하지 않음, `final_text` NULL, D-30), `cancelled`, `failed`. `restore: fixed_delay`는 영수증을 보지 않으므로 붙여넣기 키를 보냈으면 `inserted`다. 붙여넣기와 클립보드 쓰기가 모두 실패하면 `failed`이고(`final_text` NULL) 텍스트는 `raw_text`·`replaced_text`에 남는다. Android(D-72 `report_insert`)는 넣을 글이 있는 발화를 처리 끝에 `insert_unconfirmed` 로 쓰고, 넣었다고 알리면 `inserted`, 넣지 못했다고 알리면 `insert_failed` 로 바꾼다. `insert_failed` 는 「입력하지 못한 받아쓰기 · 넣기」(D-75)로 넣었다고 알리면 `inserted` 가 된다. 아무것도 알리지 않은 발화는 `insert_unconfirmed` 로 남아 통계의 「입력 성공」에 든다(D-78). Android 미리보기 띠에서 버린 발화는 데스크톱 미리보기의 `Esc` 처럼 `cancelled` 이고 `final_text` 가 남는다(D-75 작업 C, `report_preview`). 데스크톱은 `insert_failed` 를 쓰지 않는다(데스크톱 알림의 `insert_failed` 는 기록이 `failed` 인 경우다) |
| `stt_provider`, `stt_model` | TEXT | 처리한 제공자와 모델. STT 체인(D-55)에서 조각마다 제공자가 다르면 마지막으로 성공한 조각의 것이다(조각별은 트레이스 `chunks_json`) |
| `llm_provider`, `llm_model` | TEXT | `raw`로 끝났거나 LLM을 건너뛰면 NULL |
| `llm_skipped_reason` | TEXT | `short_utterance`(짧은 발화라 LLM을 건너뜀), `fallback_<분류>`(마지막으로 시도한 제공자의 오류 분류: `fallback_timeout`·`fallback_unavailable`·`fallback_auth`·`fallback_invalid_output`), `fallback_budget`(발화 예산이 끝나 남은 제공자를 건너뜀), `fallback_no_provider`(체인이 비었음), `disabled`(프로필이 `llm.enabled: false`라 LLM을 부르지 않음, D-29) |
| `input_device` | TEXT | 녹음에 실제로 쓴 입력 장치 이름. 설정의 장치가 없어 기본 장치로 녹음했으면 그 장치 이름. 마이크별 품질 비교용 |
| `mode` | TEXT | `dictate`, `dictate_with_context`, `command` (D-20) |
| `selected_text`, `selected_text_len`, `selected_text_hash`, `selection_source`, `selection_editable` | TEXT, INTEGER | 선택 텍스트 맥락과, 선택이 있던 곳이 편집 가능했는지 (D-20) |
| `output_mode` | TEXT | `auto`, `preview` (D-19). 프로필 값이 아니라 이번 발화가 실제로 간 쪽을 남긴다(녹음 중에 이번만 미리보기로 바꾼 것도 `preview`) |
| `preview_ms` | INTEGER | 미리보기를 연 뒤 입력·취소까지 걸린 시간 (D-19, D-18) |
| `preview_edit_count` | INTEGER | 미리보기에서 글에 남은 조작 수. 데스크톱은 직접 고친 것을 몇 번이든 1로, 음성 수정은 하나씩 센다. 글이 정리 결과와 같으면 0이다(D-92). Android 와 옛 행은 바꾼 조각 수다 (D-19) |
| `audio_ms` | INTEGER | 녹음 길이 |
| `latency_ms` | INTEGER | 키를 뗀 뒤 입력까지. 미리보기 방식이면 미리보기가 뜰 때까지 (D-19). 앞 붙여넣기가 끝나기를 기다린 시간(최대 10초)도 들어간다. 열린 미리보기 패널이 닫히기를 기다린 시간(다른 발화의 편집 시간)과 진행 중인 녹음이 끝나기를 기다린 시간은 넣지 않는다. 입력하지 못했거나 취소된 발화는 비운다. 미리보기면 패널이 떴을 때 남긴다(D-51). |
| `stt_tail_ms`, `llm_ms` | INTEGER | 키를 뗀 뒤 마지막 조각 전사 시간, LLM 시간 |
| `chunk_count` | INTEGER | VAD 조각 수 |
| `llm_input_tokens`, `llm_output_tokens` | INTEGER | API 사용량 확인용 |
| `chunks_json` | TEXT | 조각별 `{start_ms, end_ms, text, stt_ms, context_prompt, provider, model}` 배열. `context_prompt`는 그 조각에 넘긴 앞 조각 문맥(첫 조각은 null). 평가·디버깅용 |

인덱스: `created_at`, `(profile_id, created_at)`, `(app_id, created_at)`.

`retry_last`(hotkeys-profiles.md)로 다시 처리한 결과는 새 행으로 남는다(새 `id`, `mode=dictate`, `input_device` 는 원래 녹음 장치, `audio_ms`·`chunk_count` 는 지금 VAD 설정으로 다시 자른 조각 기준, `latency_ms` 는 `retry_last` 를 누른 때부터). 원래 행은 바꾸지 않는다. 두 행을 잇는 열은 없다. 기록 화면이나 통계가 「같은 녹음을 다시 처리했다」를 가려야 할 때 `retry_of` 열을 더한다(D-31).

- 1단계에 채우지 않는 열을 포함해 `id`·`device_id`·`created_at`·`updated_at`·`status` 밖의 열은 모두 NULL을 허용한다. 녹음 직후 취소나 포커스 앱을 못 읽은 경우가 있다.
- 열거형 열(`status`, `mode`, `selection_source`, `output_mode` 등)에는 CHECK를 걸지 않는다. SQLite는 CHECK를 바꾸려면 테이블을 다시 만들어야 한다. 값 검사는 store의 Rust 열거형이 읽을 때 하고, 모르는 값이면 오류(패닉 아님)다. `llm_skipped_reason`과 `tone_shift`는 자유 문자열이다.

### `correction` (수정 로그)

"원문 → 내가 원한 결과" 쌍. 개인화(사전 갱신, few-shot)의 재료다.

| 열 | 형식 | 설명 |
| --- | --- | --- |
| `id` | TEXT PK | ULID |
| `utterance_id` | TEXT FK | `utterance.id` |
| `device_id` | TEXT | |
| `created_at`, `updated_at`, `deleted_at` | INTEGER | |
| `corrected_text` | TEXT | 사용자가 고친 최종 텍스트 |
| `source` | TEXT | `history_edit`(기록 화면에서 수정), `fix_last`(단축키로 연 편집 창에서 수정), `preview_edit`(입력 전 미리보기에서 수정, D-19) |
| `edit_ops_json` | TEXT | 미리보기에서 한 조작. 형식은 아래 둘이다 |
| `use_as_example` | INTEGER | NOT NULL, 기본 0. 1이면 few-shot 예시 후보 |

인덱스: `(utterance_id, created_at)`(발화의 최신 수정 조회).

`edit_ops_json` 의 형식은 둘이고 읽는 쪽은 둘 다 받는다. 글·지시·알아들은 말은 넣지 않는다.

| 쓰는 곳 | 형식 | 조작 |
| --- | --- | --- |
| 데스크톱 패널([D-92](../../adr/d-92-preview-editor-voice-edits.md)) | 일어난 순서의 목록. `[{"op":"edit"},{"op":"edit_selection"}]` | `edit`(직접 고침), `edit_all`(전체 내용 수정), `edit_selection`(선택영역 수정), `respeak`(다시 녹음), `append`(커서에 추가) |
| Android 의 띠, D-92 전의 데스크톱 | 조각마다의 조작([D-19](../../adr/d-19-floating-ui.md)) | 직접 편집, 원문 되돌리기, 다시 말하기, 삭제, 전체 편집(`edit_all`) |

`edit_all` 은 두 형식에서 뜻이 다르다. 옛 형식에서는 손으로 글 전체를 고친 것이다.

- 다시 정리는 앞 조작을 버리므로 목록에 남지 않는다. 되돌린 조작도 남지 않는다.
- 명령 방식(`mode = command`)의 패널에서 고친 글도 `preview_edit` 로 남는다.
- 패널이 쓰는 행은 `use_as_example = 0` 이다. few-shot 예시 후보를 고르는 쪽(7단계)은 데스크톱 형식에 `edit_all`·`edit_selection` 이 있는 행과 명령 방식의 발화를 뺀다. 그 글은 말한 내용을 정리한 것이 아니라 지시로 다시 쓴 것이다.

- 쌍의 "원문"은 `utterance.raw_text`(STT 원문)와 `utterance.final_text`(LLM 결과) 둘 다 남아 있으므로 따로 복사하지 않는다. 사전 갱신은 `raw_text`와 `corrected_text`를, LLM few-shot은 `replaced_text`와 `corrected_text`를 비교한다.
- 한 발화에 수정이 여러 번이면 행을 추가한다(추가 전용). 가장 최근 행이 유효하다. 「가장 최근」은 `created_at`이 가장 큰 행이고, 같으면 `id`가 큰 행이다. 삽입 순서(`rowid`)는 기기마다 달라서 쓰지 않는다.

## 설정 DB (`settings.db`, D-27)

설정의 원본은 기록 DB와 다른 SQLite 파일, 데이터 폴더의 `settings.db`에 둔다. 기록 지우기·기록 DB 초기화가 설정을 건드리지 않게 하기 위해서다. 무엇을 어떻게 쓰고 읽는지는 [설정](config.md) 「불러오기, 검증, 변경 반영」에 있다.

- 열기·WAL·`busy_timeout`·`STRICT`·마이그레이션(`rusqlite_migration`, `user_version`)·읽기 전용 연결 규칙은 기록 DB와 같다(아래 「운영」). 마이그레이션은 앱만 하고, 그 전에 백업한다(이름은 [배포](distribution.md) 「버전과 호환」). 스키마 판은 기록 DB와 따로 센다.
- 앱도 이미 있는 설정 DB의 판은 읽기 전용 연결로 먼저 보고, 판이 맞을 때만 읽기 쓰기로 연다. 읽기 쓰기 연결은 닫을 때 남은 WAL을 본 파일에 옮겨 써서, 열지 않을 더 새 판 DB를 바꾸기 때문이다.
- 값 열(`body`)은 JSON 문자열이다. 값의 모양과 변환(YAML ↔ 값, 값 → `ConfigSet`, 판 사이 변환)은 `talkloft-config`가 정하고, store는 행 읽기·쓰기, 트랜잭션, 마이그레이션을 맡는다. 판을 올릴 때 값 모양을 바꾸는 마이그레이션은 config의 변환 함수를 쓴다.
- 값에는 사용자가 정한 키만 둔다. 가져온 YAML이나 화면에서 정한 키의 트리이고, 앱 기본값으로 채우지 않는다. 정하지 않은 키는 읽을 때 앱 기본값이 채운다.
- 행의 키는 D-09의 자연 키다(프로필 `id`, 치환 `match`, 용어 문자열, 문서 이름). 기록 DB의 ULID 규칙의 예외다. 2단계 동기화가 이 키로 항목을 합친다. 그 밖의 공통 열(`created_at`·`updated_at`·`device_id`·`deleted_at`)은 기록 DB와 같다. 지운 항목은 톰스톤으로 남기고, 같은 키를 다시 더하면 그 행을 되살린다(`created_at`은 처음 만든 때 그대로).
- 값이 그대로인 넣기는 행을 고치지 않는다(`updated_at`을 올리지 않는다). 가져오기의 바꾸기가 몫 전체를 다시 넣어도 바뀐 항목만 시각이 오른다. 동기화가 `(updated_at, updated_by)`로 나중 변경을 가리기 때문이다. 한 쓰기 트랜잭션 안의 행은 시각이 하나이고, 그 시각은 `max(지금, 그 트랜잭션이 고친 행들의 고치기 전 updated_at 중 가장 큰 값 + 1)`이다(2판, [D-71](../../adr/d-71-self-hosted-sync.md) 「시계가 틀린 기기 대책」). 다른 기기에서 받은 값을 고치면 이 기기 시계가 늦어도 받은 값을 이긴다. 동기화로 받은 판은 받은 시각 그대로 쓴다([동기화](sync.md) 「설정 DB」).
- 목록 순서(프로필 매칭 순서, 용어 우선순위, 같은 길이 치환 규칙의 순서)는 `position` 열이 정한다. 사전식으로 비교하는 문자열이고, 두 항목 사이에 넣을 때 그 사이 값을 새로 만들어 다른 행을 고치지 않는다. 같으면 키 순이다. 사이 값을 만드는 함수는 `talkloft_store::position_between`(여럿을 한꺼번에 만들 때는 `positions_between`)이고, 그 함수가 정본이다. 값은 `0-9A-Za-z` 글자(ASCII 순이라 SQLite의 BINARY 비교와 같다)이고 끝이 `0`이 아니다. 항목을 넣는 메서드는 이 꼴이 아닌 `position`을 거부한다.
    - 쓰기 경로는 순서가 그대로인 항목의 `position`을 두고, 새로 들어오거나 자리를 옮긴 항목에만 이웃 사이 값을 만든다. 끝에 더하기만 하면 다른 행은 바뀌지 않는다.
    - 같은 `position`을 가진 두 이웃 사이에는 다른 행을 고치지 않고 넣을 값이 없다. 1단계 쓰기 길에서는 같은 값이 생기지 않는다. 동기화로는 생길 수 있다(두 기기가 같은 끝에 동시에 더함). 읽는 순서는 `(position, 키)`라 그대로 두고, 동기화는 `position`을 다시 매기지 않는다. 사람이 같은 값의 두 이웃 사이에 넣을 때만 그 쓰기 트랜잭션 안에서 그 구간을 새로 매긴다([D-71](../../adr/d-71-self-hosted-sync.md)).
- 설정 DB의 톰스톤은 지우지 않는다. 항목 수가 작아 쌓여도 부담이 없고, 동기화가 지우기를 다른 기기에 전하는 재료다([D-71](../../adr/d-71-self-hosted-sync.md)).

```mermaid
erDiagram
    settings_document {
        text name PK "config · profiles · prompt_rules · prompt_styles · prompt_examples"
        text body "JSON"
    }
    profile {
        text id PK "프로필 id"
        text position
        text body "JSON"
    }
    vocabulary_term {
        text term PK
        text position
    }
    replacement {
        text match_text PK "치환 match"
        text position
        text body "JSON"
    }
    settings_change {
        text id PK "ULID"
        text source
        text before "JSON"
    }
    sync_row {
        text collection PK "테이블 이름"
        text key PK
        integer server_seq
    }
    sync_state {
        text server_url
        text account_id
        integer pull_seq
    }
    sync_scope {
        text scope PK "profiles · dictionary · prompts"
        integer enabled
        text held_reason "JSON"
    }
    settings_upgrade {
        text step PK "판 올림 뒤 할 일"
    }
```

| 테이블 | 한 행 | 열 |
| --- | --- | --- |
| `settings_document` | 문서 몫 하나. `config`(`config.yaml` 몫 전체), `profiles`(`profiles.yaml`의 목록 밖 키: `default`), `prompt_rules`(`prompts/rules.md` 본문, JSON 문자열), `prompt_styles`(`prompts/styles.yaml` 몫), `prompt_examples`(`prompts/examples.yaml` 몫). 행이 없으면 빈 문서로 읽는다. 빈 문서는 `{}` 행을 쓰지 않고 행을 톰스톤으로 둔다 | `name` TEXT PK, `body` TEXT, 공통 열, `updated_by` |
| `profile` | 프로필 하나 | `id` TEXT PK, `position` TEXT, `body` TEXT(`id` 밖의 프로필 키), 공통 열, `updated_by` |
| `vocabulary_term` | 용어 하나 | `term` TEXT PK, `position` TEXT, 공통 열, `updated_by` |
| `replacement` | 치환 규칙 하나 | `match_text` TEXT PK(규칙의 `match`), `position` TEXT, `body` TEXT(`to`, `regex`, `particles`), 공통 열, `updated_by` |
| `settings_change` | 가져오기·에이전트 적용·플레이그라운드 저장·되돌리기·값을 바꾼 동기화 풀 한 번 | `id` TEXT PK(ULID), `seq`(넣은 순서, 1부터), `created_at`, `updated_at`(늘 `created_at`과 같다), `device_id`, `source`(`import`, `agent_apply`, `playground`, `undo`, `sync`), `kinds`(바뀐 몫 이름 JSON 배열), `before`(그 몫들의 바꾸기 전 저장된 값, 몫 이름 → 값 JSON) |

- 공통 열은 `created_at`·`updated_at`(UTC 밀리초), `device_id`, `deleted_at`(NULL 가능)이다. `device_id`는 기록 DB의 `device`와 같은 이 기기 ID(데이터 폴더의 `device_id` 파일)다. 다른 파일이라 외래 키는 걸지 않는다. 항목 행의 `device_id`는 그 행을 처음 만든 기기이고, 고치거나 되살려도 바꾸지 않는다.
- 항목·문서 행(`settings_document`·`profile`·`vocabulary_term`·`replacement`)에는 2판부터 `updated_by`(그 행을 마지막으로 쓴 기기 ID)가 있다. 고치기·지우기·되살리기가 쓴 기기로 바꾼다. 1판에서 올릴 때는 `device_id`로 채운다([D-71](../../adr/d-71-self-hosted-sync.md)).
- 2판은 이 기기의 동기화 상태 표 `sync_state`(연결: 서버 주소·계정·기기 ID·받은 순번), `sync_row`(행마다 서버와 맞춘 순번과 판), `sync_scope`(몫마다 켜짐·보류)를 더한다. 동기화하지 않고, 「연결 해제」가 실제로 지우므로 `deleted_at`이 없다. 열과 쓰는 법은 [동기화](sync.md) 「설정 DB」가 원본이다.
- 처음 값을 넣었는지는 `SettingsStore::is_empty`로 본다. 문서·항목 행이 톰스톤까지 하나도 없고 변경 기록도 없으면 비었다. 톰스톤까지 세므로 사용자가 항목을 다 지운 DB는 비어 있지 않다([설정](config.md) 「시작할 때」).
- 언어 팩([D-76](../../adr/d-76-language-packs.md), 3판 `0003_language.sql`): `settings_document` 에 사전 몫의 문서 행 `language`(받아쓰기 언어 선택과 팩 항목 끄기, 사전과 함께 동기화)를 더하고, 파일로 가져온 팩은 새 표 `language_pack`(`id` TEXT PK, `revision` INTEGER, `body` JSON, 공통 열 `device_id`·`created_at`·`updated_at`·`deleted_at`. 동기화하지 않아 `updated_by` 가 없다)에 본문째 둔다. 표는 작업 B 가 만들고 쓰는 일(가져오기·지우기, `put_language_pack`·`delete_language_pack`)은 작업 C 가 했다 — 판을 한 번만 올리려고 함께 만들었다. 동기화하지 않으므로 이 표의 쓰기는 커밋 전 시각 맞추기(로컬 쓰기 시각 규칙)에 들지 않는다. `body` 는 읽을 때 가져올 때와 같은 팩 로더를 다시 지나고, 읽지 못하면 설정 DB 전체가 「읽지 못함」(내용 오류)이다([언어 팩](language-packs.md) 「가져온 팩」). `language` 행은 테이블을 바꾸지 않지만, 2판 앱이 이 행을 「모르는 문서 몫」으로 읽어 설정 전체를 읽지 못함으로 보는 대신 「더 새 판」으로 알아보게 하려고 판을 올린다. `language_pack` 은 동기화하지 않는다. 앱 내장 팩은 설정 DB 에 없다(실행 파일에 있다). 팩의 용어·치환은 사전 행으로 복사하지 않는다.
- 3판은 판 올림 뒤 앱이 한 번 할 일의 표 `settings_upgrade`(`step` TEXT PK 하나)도 더한다. 끝내면 실제로 지우므로 공통 열이 없고(`sync_state` 와 같은 예외) 동기화하지 않는다. store 는 이름의 뜻을 모른다. 지금 할 일은 `phase1_dictionary` 하나다: 마이그레이션이 행이 하나라도 있던 DB(1·2판에서 쓰던 DB)에만 남기고, host 가 설정 DB 를 열 때(`SettingsDb::open`) 한 쓰기 트랜잭션에서 **1단계 처음 사전 항목 중 사용자 행(톰스톤 아닌 행)에 없는 것** — 지웠거나 `match` 를 바꾼 것 — 을 문서 행 `language` 의 `hide` 로 적고 할 일을 지운다. 이미 `language` 행이 있으면(톰스톤 포함) 그대로 둔다. 그래야 한국어 팩의 같은 항목이 되살아나지 않고 정리 결과가 1단계와 같다([언어 팩](language-packs.md) 「기존 사용자와 새 사용자」). 지운 것과 처음부터 없던 것은 이 판 올림 때만 가를 수 있어서, 사이에 앱이 죽어도 다음 열기가 할 일을 이어 하도록 표에 둔다. 새로 만든 DB 와 처음 값을 넣기 전에 멈춘 빈 2판 DB 는 새 사용자와 같아 남기지 않는다.
- 그 `language` 행은 앱이 쓰는 값이지만 D-27 「앱이 사용자 모르게 값을 바꾸지 않는다」의 뜻(정리 결과)을 지키는 한 번의 옮겨 적기다. 사용자가 바꾼 사전 행은 건드리지 않고, 변경 기록은 남기지 않는다(되돌리면 1단계와 다른 결과가 된다). 같은 트랜잭션에서 판 올림 전에 남은 변경 기록(`settings_change.before`)의 사전 스냅숏 중 `language` 가 없는 것마다 그 스냅숏의 1단계 `hide` 를 넣는다 — 안 넣으면 그 기록을 되돌릴 때 사전 몫이 통째로 바뀌며 `language` 행이 지워져 지운 1단계 항목이 되살아난다. 행의 시각은 그 DB 의 가장 이른 `created_at`(처음 값을 넣은 때)이다 — 동기화로 다른 기기에서 사람이 고른 언어 값과 만나면 그쪽이 늘 나중이라 이긴다([동기화](sync.md) 「충돌 규칙」).
- 프롬프트 사용자 층은 문서 몫이다(2단계 동기화는 파일 단위, 위 「설정」 표). 스타일·예시를 항목 단위로 나눌지는 8단계(플레이그라운드)에서 다시 본다.
- `settings_change`는 동기화하지 않는 이 기기의 기록이다. 최근 50개만 남기고 오래된 행은 실제로 지운다(톰스톤 규칙의 예외). 최근의 기준은 넣은 순서(`seq`)다. 시계가 뒤로 가도 방금 넣은 기록을 지우지 않는다. 목록 순서도 `seq`를 따르고 시각은 보여 주기용이다.
- 설정 DB에는 받아쓴 내용이 없다. 프로필 지시문·프롬프트·창 제목 정규식은 사용자가 쓴 설정이라 들어가며, 진단 정보에는 DB 대신 가린 내보내기 사본만 넣는다([로그](logging.md) 「충돌 기록과 진단 정보 내보내기」).

## 수정을 어떻게 수집하나

다른 앱에 붙여 넣은 뒤 사용자가 그 앱에서 고친 내용은 읽어 올 수 없다. MVP는 아래 두 경로로만 모은다.

1. 기록 화면: 발화 목록에서 결과를 고쳐 저장한다.
    - 목록은 오늘 / 어제 / 날짜로 묶고 시각, 결과 텍스트, 앱 표시 이름(설치된 앱 목록에 없으면 번들 ID 그대로)과 프로필 색 점을 보인다. 행 끝에 복사·고치기를 마우스 올림·포커스 때 보인다(D-68).
    - 머리에 검색(「받아쓴 내용 검색」), 필터 칩(전체 / 주의 필요 / 고친 것), 앱·프로필 드롭다운을 두고 함께 거른다. 거르기와 검색은 store SQL 로 한다. 검색 대상은 목록이 보이는 결과 텍스트(가장 최근 수정, 없으면 `final_text`, 없으면 `replaced_text`)다. 검색어는 받아쓴 내용과 같이 `Sensitive` 로 다루고 로그에 남기지 않는다.
    - 「주의 필요」는 최근 7일(지금부터 168시간)의 톰스톤 아닌 발화 중 `status` 가 `clipboard_only`·`insert_unconfirmed`·`insert_failed`·`failed` 인 것이다(`insert_failed` 는 D-78. 데스크톱은 동기화로 받은 Android 발화에서만 본다). 「확인함」 상태는 두지 않아 7일이 지나면 저절로 빠진다. 설정 창 내비의 기록 배지와 필터 칩이 같은 수(설정 창이 한 번 센 값)를 보이고, 받아쓰기가 끝날 때(`dictation-finished` 는 기록을 DB 에 쓴 뒤에 나간다) 다시 센다. 7일이 지나 빠지는 것은 알리는 이벤트가 없어, 설정 창이 포커스를 다시 받을 때와 절을 옮길 때도 다시 센다.
    - 정상 발화(`inserted`)는 상태를 표시하지 않고, 그 밖의 상태만 색 바탕 + 아이콘 + 문장으로 보인다.
2. `fix_last` 단축키: 마지막 발화를 같은 편집 창으로 바로 연다. 기록 화면의 편집 기능을 그대로 쓰므로 MVP 1단계에 함께 넣는다.

## 운영

- 마이그레이션은 Handy와 같은 `rusqlite_migration`으로 하고 `user_version`으로 버전을 관리한다. 판을 올리기 전에 백업한다(설정 DB와 같은 규칙, 이름은 [배포](distribution.md) 「버전과 호환」).
- WAL 모드로 연다. 기록은 발화 처리 경로를 막지 않도록 백그라운드 작업으로 쓴다. 앱과 CLI가 같은 파일을 쓰므로 열자마자(WAL 전환 전에) `busy_timeout` 5초를 건다.
- 외래 키를 켠다(`foreign_keys=ON`): `utterance`·`correction`·`prompt_*`의 `device_id`, `utterance.prompt_version_id`, `correction.utterance_id`. 그래서 `device`·`prompt_version` 행을 먼저 넣어야 한다. 테이블은 `STRICT`로 만든다(SQLite는 번들판이라 3.37 이상).
- 읽기만 하는 쪽(`talkloft traces`·`stats`)은 파일을 만들지 않고 마이그레이션도 하지 않는 읽기 전용 연결로 연다. 스키마 판(`user_version`)이 그 실행 파일과 다르면 열지 않는다. 더 새 판이면 실행 파일을, 옛 판이면 앱을 한 번 실행해 올리라고 알린다. WAL 파일이 없으면 SQLite가 빈 `-wal`·`-shm`을 만드는데, 이것은 동시 읽기를 위한 조정 파일이고 DB 내용은 바뀌지 않는다. 그래서 그 폴더에 쓰기 권한이 있어야 한다.
- 플레이그라운드의 제안·적용(`talkloft prompt propose`·`apply`·`rollback`)은 기록 DB를 `Store::open_for_playground`로 연다. 읽기 전용 열기처럼 파일을 만들지 않고 마이그레이션도 하지 않으며 판이 다르면 열지 않는다. 쓰기 메서드는 `prompt_proposal` 넣기·적용 표시와 `prompt_version` 저장뿐이다(`PlaygroundStore`) — 발화·수정 기록에 쓸 길이 타입에 없다.
- `retention_days`가 정해져 있으면 하루 한 번 기간이 지난 행을 실제로 지운다. 수정 로그가 달린 발화는 지우지 않는다.
- 로컬 DB는 암호화하지 않는다. OS 디스크 암호화(FileVault, BitLocker)에 맡긴다. 2단계 동기화의 종단간 암호화는 동기화 계층에서 한다.
- 기록 동기화(D-71 작업 D, 기본 꺼짐)는 `device`·`utterance`·`correction` 의 정한 열만 주고받는다(규칙과 열 목록은 [동기화](sync.md) 「받아쓰기 기록 몫」). 동기화는 기록 DB 를 `Store::open_for_sync` 로 따로 연다(파일을 만들지 않고 마이그레이션도 하지 않으며 판이 다르면 열지 않는다). 기록 행은 그 행을 만든 기기만 쓰고, 고치는 쓰기(`status` 바꾸기, 톰스톤, 기기 행 되살리기)의 시각은 `max(지금, updated_at + 1)` 이다. `utterance.status`·`mode`·`output_mode`, `correction.source` 에 값을 더할 때는 기록 값 판(`HISTORY_SYNC_SCHEMA_VERSION`)을 함께 올린다 — 올리지 않으면 그 값을 모르는 판의 기기가 동기화로 그 행을 받아 기록 목록·통계 읽기가 통째로 오류가 된다.
- 기록 화면의 검색(위 「수정을 어떻게 수집하나」)은 인덱스 없이 `LIKE '%…%'` 로 보이는 결과 텍스트를 훑는다(`%`·`_` 는 글자 그대로, 대소문자는 ASCII 만 가리지 않음). FTS5 는 두지 않는다 — 기록 DB 스키마 판을 올려야 하고, 한국어는 기본 토크나이저로 낱말 중간(「배포할게요」 속 「배포」)을 찾지 못해 `trigram` 토크나이저가 필요한데 그러면 두 글자 검색어를 찾지 못한다. 잰 값(파일 DB, 한국어·영어 섞인 40~80자, 10% 수정, 화면 200줄, release 빌드, `history::tests::search_timing`): 10만 건에서 맞는 줄이 많은 검색 2.3ms, 고친 것 + 검색 5.9ms, 맞는 것이 없어 끝까지 훑는 검색 46ms(1만 건 3.7ms, 5만 건 22ms). 하루 100건씩 3년 가까이 쌓여야 10만 건이다. 맞는 것 없는 검색이 체감될 만큼(수백 ms) 느려지면 FTS5 를 다시 본다. 다시 재기: `cargo test -p talkloft-store --release history::tests::search_timing -- --ignored --nocapture`.
