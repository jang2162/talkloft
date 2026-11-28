# D-71 작업 F: 키 교체와 복구 흐름

- 범위: [D-71](../../adr/d-71-self-hosted-sync.md) 「구현 나누기」의 작업 F(키 교체, 복구 초대 + 암호문구로 복구)와 작업 A·B·C·D 판단 기록 「남은 것」의 F 몫, [D-76 작업 B 판단 기록](2026-11-26-language-packs-b.md) 「남은 것」의 작업 F 몫(첫 동기화 「바꾸기」가 판 올림 `hide` 를 지우는 길).
- 결정: [D-79](../../adr/d-79-sync-key-rotation-handover.md)(새 키를 받는 길, 코디네이터 판단). 설계: [동기화](../guides/design/sync.md) 「키 교체」·「복구」·「첫 동기화」.
- 무음 트랙. 실제 앱·실제 데이터 폴더·클립보드를 건드리지 않았다.

## 한 것

| 자리 | 내용 |
| --- | --- |
| `talkloft-sync-proto` | `PullResponse.key_version`, `PushRow.replaces`, `DeviceList.revoked_since_key_change`, `RotateKey`, `RecoveryKeyResponse`, 주소 `/v1/key/rotate`·`/v1/recovery-key/get`·`/v1/connect/recover`·`/recover/`, 오류 `stale_key`·`key_conflict`·`no_recovery_key`(409). 새 칸은 serde 기본값이 있고 1판 배포 전이라 판을 올리지 않았다(작업 C 의 `last_seq` 와 같다) |
| `talkloft-sync` | `SyncKey::next`(판 + 1, 새 바이트, 같은 바이트면 거절), `envelope::reseal`·`key_check`, `SyncClient::with_previous`·`announce_rotation`, 한 번의 동기화 맨 앞의 다시 봉하기(`SyncReport::resealed`), 계정 키 판이 더 높으면 켜진 몫 모두 `key_version` 보류, 더 낮은 판 봉투는 건너뜀, `reset_for_new_key`, `Transport::rotate_key`·`recovery_key`, 메모리 서버의 같은 규칙, `HttpTransport::connect_recover`·`parse_recovery_link`, 첫 동기화 바꾸기의 `language` 남기기 |
| `apps/sync-server` | 마이그레이션 `0002_key_rotation.sql`(`account.key_version`·`key_check`·`key_changed_at`, `invite.recover_account_id`), 옛 판 푸시 거절, `replaces` 지우기, 키 판 올리기, 복구 초대(`invite create --recover`), 복구본 꺼내기, 복구본의 판 검사, 해제 뒤 권고 수, `GET /recover/<코드>` 안내 |
| `talkloft-host` | `SyncDriver::rotate_key`·`recover_key`·`connect_recovery`, 끊긴 교체 이어 하기(`resume_rotation`), 보안 저장소 자리 셋(`talkloft-sync-key-previous`·`-next`·`-next-recovery`), `SyncStatus.key_version`·`needs_key`·`rotating`, `SyncDeviceList`, 오류 일곱 |
| CLI | `talkloft sync rotate-key (--passphrase-stdin|--no-recovery)`, `recover <링크>`, `unlock`. 암호문구는 표준 입력 첫 줄로만 |
| 데스크톱 | 명령 `sync_rotate_key`·`sync_recover_key`·`sync_connect_recovery`, `sync_devices` 가 `SyncDevicesView`, `SyncView` 에 세 칸. 「동기화」 화면: 연결 전 「복구 초대로 되찾기」, 키가 없거나 바뀌면 「동기화 키 되찾기」, 「동기화 키 바꾸기」(복구 암호문구 또는 「없이 바꾸기」를 골라야 단추가 켜지고 화면 안에서 한 번 더 묻는다), 기기 목록의 해제 뒤 권고, 첫 동기화 바꾸기 아래 `language` 문장. 한·영 사전, 바인딩 재생성 |
| 문서 | D-79, 결정 로그 표(79개, D-71 상태 칸), sync.md, language-packs.md 「확인할 것」 |

## 브리프·설계에 없던 판단

- **새 키를 받는 길은 코디네이터에게 물었다.** 처음 추천한 「새 키를 옛 키로 감싼 건넴을 서버에 둠」은 받지 않았다 — 교체가 막아야 할 상대(옛 키 + 서버 데이터)에게 새 키를 주기 때문이다. 판정대로 D-79 를 썼다(기기별 공개키는 다음 판 후보).
- **다시 봉하기는 봉투째다.** 이 기기의 설정 DB 를 거쳐 다시 올리면 이 기기가 꺼 둔 몫(기록 몫은 기본 꺼짐)과 이 앱이 모르는 더 새 판의 행이 새 판으로 가지 않고, 옛 판 봉투를 지우는 순간 그 몫을 켠 다른 기기가 잃는다. 그래서 평문의 행 자리만 읽고 바이트를 그대로 새 키로 잠근다.
- **옛 행 지우기를 푸시에 붙였다(`replaces`).** 따로 「옛 판 모두 지우기」 주소를 두면 아직 다시 봉하지 않은 행까지 지울 수 있다. 행마다 새 행을 받는 트랜잭션에서 옛 행 하나만 지우면 그런 틈이 없다. 서버는 지울 봉투의 판이 더 낮을 때만 지운다.
- **서버가 옛 판 푸시를 통째로 거절한다.** 행 단위 거절로 두면 옛 키의 기기는 거절 → 풀 → 푸시를 세 번 되풀이하고, 받아 두면 교체 뒤에 옛 키로 잠긴 행이 새로 생겨 새 키만 가진 기기가 읽지 못한다.
- **새 키의 기기는 더 낮은 판 봉투를 보류하지 않는다.** 교체 도중 새 연결 코드로 붙은 기기가 보류하면 교체가 끝나기 전까지 모든 몫이 멈춘다. 건너뛰어도 교체한 기기가 다시 봉해 올리면 새 순번으로 온다.
- **복구 초대는 새 열 `recover_account_id` 로 나눴다**(작업 B 가 F 에 넘긴 「뜻을 나눌지」). `account_id`(이 초대로 생긴 계정)를 복구에 함께 쓰면 관리 목록에서 두 뜻이 섞이고, 계정을 지울 때 새 계정 초대는 `SET NULL`, 복구 초대는 `CASCADE` 가 맞다.
- **복구본이 없는 계정의 복구 초대는 붙을 때 거절하고 초대를 쓰지 않는다.** 만들 때 거절하면 관리자가 복구본을 나중에 두는 경우를 막는다. 관리 명령은 만들 때 경고를 낸다.
- **복구 암호문구가 틀려도 초대는 쓴 것으로 남는다.** 붙은 뒤 기기 토큰으로 복구본을 받아 열므로, 틀리면 키 없이 연결된 채로 남아 다시 넣을 수 있다(`needs_key`). 붙기 전에 복구본을 내주는 인증 없는 주소는 두지 않았다 — 복구 초대 코드만 있으면 감싼 키 사본을 가져가 오프라인으로 맞춰 볼 수 있게 된다.
- **교체할 때 복구 암호문구를 넣지 않으면 서버의 옛 복구본을 지운다.** 옛 복구본은 옛 키를 감싸 새 키를 되찾지 못하고, 그것으로 복구한 기기는 바로 `key_version` 보류에 걸린다. 화면은 「없이 바꾸기」를 따로 고르게 하고 CLI 는 `--passphrase-stdin`·`--no-recovery` 중 하나를 요구한다. 「오래된 키 판의 복구 사본」(브리프)은 정직한 서버에서 생기지 않게 막았고(교체가 바꾸거나 지움, 복구본을 둘 때 판 검사), 그래도 받으면 클라이언트가 `recovery_stale` 로 거절한다.
- **교체 중 서버가 같은 교체를 다시 받게 확인 값(`key_check`)을 뒀다.** 알린 뒤 답을 받지 못하고 끊긴 기기가 다시 알릴 때, 확인 값이 없으면 「내 교체가 이미 들어감」과 「다른 기기가 먼저 바꿈」을 가릴 수 없다.
- **`status` 는 보안 저장소를 읽지 않는다.** 새 세 칸을 키체인에서 바로 읽으면 CLI `talkloft sync status` 가 키체인에 닿는다(작업 C 는 「설정 DB 만 읽는다」로 두었다). 이번 실행에서 마지막으로 키를 다룬 때의 기억으로 채운다. 대가: 앱을 켠 뒤 첫 동기화 전에는 세 칸이 비어 있다(`key_version: null`, `needs_key: false`).
- **첫 동기화 「바꾸기」의 `language`(D-76 B 이월)는 막았다.** 미리보기에서 알리는 것만으로는 사람이 「바꾸기」를 고르면 그대로 진다. 서버에 `language` 행이 없으면 「다른 기기가 언어를 고르지 않았다」가 아니라 「고를 수 없었다」(2판)일 수 있어 지우지 않고 올린다. 서버에 행이 있으면 평소처럼 서버 값으로 바뀐다. 미리보기는 그 행을 「이 기기 값 올림」으로 세고 화면에 한 줄을 보인다. 대가: 서버 쪽 기기가 3판인데 정말로 `language` 를 지운 경우에도 이 기기의 것이 남는다 — `language` 를 지우는 화면 길은 없고(가져오기 바꾸기로만), 남은 행은 서버 쪽 기기에서 고치면 진다.
- **경계 밖으로 고친 것:** `apps/sync-server`(코디네이터 허락), `docs/adr/`(D-79, 결정 로그 표), `docs/guides/design/language-packs.md` 「확인할 것」(F 몫 줄을 지금 동작으로), `apps/cli/Cargo.toml`(secrecy·zeroize), `apps/desktop/src-tauri/src/lib.rs`(명령 등록).

## 검증

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 0, `scripts/check-forbidden-deps.sh` 통과.
- `cargo test --workspace --no-fail-fast`: 103 묶음, 통과 2326·실패 0·무시 60(`test result` 줄의 합. `... ok` 줄로 다시 세면 2325 — 앞 판단 기록들과 같은 한 줄 섞임). 무시 하나가 는 것은 카나리아의 자식 프로세스 몫이다.
- 바인딩 재생성(`cargo run -p talkloft-app --example export_bindings`): 명령 셋·뷰 둘·칸을 더한 diff 를 첫 커밋에 넣었고, 다시 돌려 diff 없음.
- UI(CI 와 같은 명령): `pnpm --filter talkloft-ui typecheck`·`lint`·`test`(349 통과, 실패 0)·`build` 모두 exit 0.

### 구분력

커밋한 코드를 하나씩 되돌려 해당 시험 묶음을 `--no-fail-fast` 로 돌렸다. 복구는 `git checkout HEAD -- <파일>`, 끝에 `git status` 깨끗.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| 서버가 옛 판 푸시를 받음 | `key_rotation_over_http_reseals_rows_and_refuses_the_old_key`, `the_device_list_counts_devices_revoked_since_the_last_key_change` |
| 메모리 서버가 옛 판 푸시를 받음 | `a_push_sealed_with_the_old_key_after_the_rotation_is_refused` |
| 풀이 계정 키 판을 보지 않음 | `a_device_with_the_old_key_holds_every_scope_and_sends_nothing` |
| 더 낮은 판 봉투를 건너뛰지 않고 보류 | `an_interrupted_rotation_leaves_every_row_readable_and_finishes_later` |
| 다시 봉하기가 `replaces` 를 싣지 않음 | 키 교체 시험 넷(`rotation_reseals_…`, `rows_this_device_does_not_sync_…`, `a_device_with_the_old_key_…`, `an_interrupted_rotation_…`) |
| `next` 가 옛 바이트를 다시 씀 | `next_key_bumps_the_version_and_refuses_a_repeating_random_source` 와 키 교체 시험 넷 |
| 바꾸기가 `language` 를 지움 | `first_sync_replace_keeps_this_devices_language_when_the_server_has_none` |
| 서버가 복구본 없는 계정의 복구 초대를 받음 | `recovery_invites_are_refused_without_a_recovery_key_and_used_once` |
| 서버가 판이 다른 복구본을 받음 | `recovery_invites_are_refused_without_a_recovery_key_and_used_once` |
| host 가 옛 판 복구본을 받음 | `recovery_refuses_a_missing_or_stale_recovery_key` |
| 끊긴 교체를 이어 하지 않음 | `an_interrupted_rotation_resumes_with_the_same_key_on_the_next_sync` |
| 다시 봉하기가 남았는데 두 번째 교체를 함 | `a_second_rotation_waits_until_the_old_envelopes_are_resealed` |
| 복구 암호문구를 debug 로그에 남김 | `rotation_and_recovery_leave_no_secret_in_logs_or_output`(와 그 자식) |
| 연결 끊기가 옛 키·새 키 자리를 남김 | `disconnecting_forgets_every_key_secret` |
| 교체가 해제 뒤 권고 수를 비우지 않음 | `the_device_list_counts_devices_revoked_since_the_last_key_change` |
| UI `keyTrouble` 이 `needs_key` 를 보지 않음 | `asks for the passphrase when the key changed elsewhere or is missing here`(349 중 1 실패) |
| 영어 사전에서 새 키 하나를 뺌 | `tsc` 오류 3 |

### 비밀 규칙

- 카나리아(host `rotation_and_recovery_leave_no_secret_in_logs_or_output`): 교체(암호문구 포함) → 옛 키 기기의 보류 → 복구 → 동기화를 가장 자세한 로그 단계(TRACE)로 돌리고, 로그 전체·교체 결과·동기화 결과·상태 JSON·변경 기록에 옛 키·새 키의 base64·암호문구·복구본 암호문이 없음을 본다. 로그를 실제로 모았는지(`sync key changed` 줄)도 본다.
- CLI(`key_commands_take_the_passphrase_from_stdin_only_and_fail_before_any_request`): 암호문구 카나리아가 표준 출력·오류 어디에도 없다. 인자로 받는 길이 없다.
- 클립보드: 새로 클립보드에 올리는 값은 없다. 교체 뒤의 연결 코드는 작업 C 의 「복사」(기록 제외 표시, 60초 뒤 그대로면 지움)를 그대로 지난다.
- 서버 로그: 새 주소도 경로 틀만 남긴다(`/recover/{code}`). 본문(복구본·확인 값)은 남기지 않는다(기존 `log.rs` 규칙).

## 사람이 확인할 것

- **두 기기 실제 교체:** 기기 A·B 를 연결하고 B 를 해제한 뒤 A 의 기기 목록에 권고가 뜨는지, A 에서 복구 암호문구를 넣고 「키 바꾸기」 → B 의 「동기화」 화면에 「동기화 키 되찾기」 카드와 홈·트레이 할 일이 뜨는지, B 가 암호문구로 되찾거나 A 의 새 연결 코드로 다시 연결한 뒤 두 기기 값이 맞는지.
- **실제 복구:** 서버에서 `invite create --recover <계정>` → 새 기기의 「복구 초대로 되찾기」에 링크와 암호문구 → 틀린 암호문구면 「동기화 키 되찾기」 카드로 다시 넣게 되는지, 맞으면 몫 고르기와 첫 동기화로 가는지. 복구본이 없는 계정이면 「서버에 이 계정의 복구본이 없어요」가 뜨고 초대가 남는지(`invite list` 의 `used`).
- **끊김:** 「키 바꾸기」 도중 서버를 끄거나 네트워크를 끊었다가 되살린 뒤 「지금 동기화」가 교체를 이어 끝내는지(상태의 「키 교체가 아직 끝나지 않았어요」가 사라지는지).
- **Argon2id 시간:** 교체(감싸기)와 복구(열기)에 걸리는 시간. 데스크톱에서는 한 번씩이지만 저사양 Android 는 D-71 「확인할 것」 그대로 잰다.

## 남은 것

- **기기별 공개키로 감싼 건넴(D-79 「다음에 볼 것」):** 교체 뒤 다시 연결이 무거우면 연다.
- **Android:** ffi 가 `SyncDriver` 의 새 진입점(`rotate_key`·`recover_key`·`connect_recovery`)을 내보내는 것은 D-75 몫이다. 이 작업은 ffi 를 고치지 않았다.
- **교체 뒤 첫 동기화 전 상태 칸:** `status` 의 키 판·`needs_key`·`rotating` 은 이번 실행의 기억이라 앱을 켠 뒤 첫 동기화 전에는 비어 있다. 키체인을 읽는 가벼운 길(CLI 는 건드리지 않게)이 필요해지면 그때 본다.
- **아무도 열지 못하는 옛 판 봉투:** 교체한 기기도 열지 못한 봉투(바꿔치기·더 옛 판)는 서버에 남는다(「남은 수」로 보이고 `previous` 를 지우지 못한다 — 두 번째 교체가 `rotation_in_progress` 로 막힌다). 교체 도중 새 키로 붙은 기기가 같은 행을 먼저 올린 경우는 리뷰 반영으로 막았다(아래). 남은 경우는 지금 그 계정을 지우고 다시 연결하는 것밖에 없다. 「봉투 하나 지우기」 관리 명령(작업 B 가 남긴 것)과 함께 본다.

## 리뷰 반영 (2026-11-28)

리뷰 판정 「고친 뒤 병합」(암호·D-79 (c) 문제 없음)의 고칠 것 둘·권하는 것 셋과 main(e35645c, D-76 C) 위로 다시 얹기다.

- **F1 — 새 판이 이미 있는 행의 다시 봉하기.** 리뷰어 재현(교체를 알린 뒤 끊긴 사이 새 연결 코드로 붙은 C 가 같은 행을 먼저 올림 → 다시 봉하기가 `base_seq: null` 로 거절 → 옛 판 봉투가 영영 남아 `left: 1`, 옛 키를 버리지 못함)을 정식 시험으로 넣었다. 리뷰어 권고대로 **서버(와 메모리 서버)가 `replaces` 가 실린 행을 거절할 때도 새 행 이름에 봉투가 있으면 옛 판 봉투를 지운다.** 더해서 클라이언트는 같은 풀에서 받은 새 판의 판(`peek_stamp`)과 옛 판을 견줘, 옛 판이 나중이면 그 순번을 `base_seq` 로 실어 옛 판 값이 이기게 한다 — 서버 규칙만으로는 C 의 처음 값이 A 가 다시 봉한 더 나중 값을 서버에서 덮는다(값은 A 의 로컬에 남아 다음 합치기에서 돌아오지만, A 가 그 몫을 꺼 두었으면 돌아오지 않는다). 거절은 `ResealReport::superseded` 로 세고 남은 수에 넣지 않는다. 대안(「지우기만」 요청)은 프로토콜 칸이 하나 더 필요해 고르지 않았다. 시험 sync `a_row_already_uploaded_with_the_new_key_supersedes_the_old_envelope_and_the_rotation_finishes`(두 방향: C 의 판이 나중·A 의 옛 판이 나중), HTTP `a_rejected_reseal_of_a_row_already_on_the_new_key_still_removes_the_old_envelope`. D-79 「대가」와 sync.md 「키 교체」의 「새 판이 이미 있는 행」에 적었다. 남는 틈: 견준 뒤 푸시 전에 그 행이 또 바뀌어 거절되면 옛 판이 더 나중이었어도 서버에서 지워진다 — 그 값을 쓴 기기가 새 키로 다시 붙을 때 돌아온다.
- **F2 — 복구 초대 뒤 암호문구를 틀렸다가 되찾은 새 기기.** host `recover_key` 가 `RecoveredKey { fresh }`(되찾기 전에 키가 아예 없었다)를 돌려주고, 데스크톱 `sync_recover_key` 는 `fresh` 면 ④를 기다리며(`sync_first_pending`, 바로 돌지 않음) 화면이 몫 고르기로 간다(`flowAfterUnlock`). 옛 키만 있던 기기는 그대로 합친다. 시험 host `recovering_a_key_on_a_device_without_one_starts_the_connect_flow`, UI `a device that had no key walks the connect flow after recovering it; an old-key device just merges`.
- **F3 — 다시 봉하기의 논스.** 시험 `resealed_envelopes_never_share_a_nonce`(넷을 다시 봉해 논스가 모두 다르고, 0 이 아니고, 옛 논스와 겹치지 않음).
- **F4 — 상태의 키 칸.** `SyncStatus.needs_key`·`rotating` 을 `Option<bool>` 로 바꿨다(`null` = 이번 실행에서 아직 키를 보지 않음). CLI `talkloft sync status` 는 늘 `null` 이고 글 출력에 「이 명령은 보안 저장소를 읽지 않는다(`talkloft sync now` 가 키를 쓴다)」를 보인다. 데스크톱은 모름을 「아니다」로 그린다(앱 시작 때 곧 동기화가 채운다). 시험 host `key_fields_are_unknown_until_this_run_has_seen_the_keys`, CLI `status_after_connecting_reads_the_settings_db_only` 에 단언을 더함.
- **F5 — 작은 틈.** ① 지금 키를 쓴 뒤 진행을 비우기 전에 끊긴 경우 `resume_rotation` 이 진행을 다시 비운다(시험 `a_rotation_cut_after_the_key_switch_resets_progress_on_the_next_sync`). ② CLI 와 앱이 잠금을 함께 쓰지 않는 것, ③ 다시 붙는 동안 잠깐 뜨는 해제 뒤 권고는 sync.md 「키 교체」에 적었다(막지 않음).
- **D-76 C 가 넘긴 몫 — 받기 전 언어 고르기.** 첫 동기화 미리보기가 「합치면 이 기기의 `language` 가 이기는데 서버 쪽에 다른 `hide` 가 있다」를 `language_hide_at_risk` 로 알리고, 화면이 합치기 아래에 한·영 문구(합친 뒤 「<팩> 팩에서」에서 끄거나 바꾸기를 고름)를 보인다. 막지는 않는다. 시험 sync `first_sync_preview_flags_a_local_language_choice_that_would_drop_the_servers_hide`(`hide` 가 다름·같음·없음, 서버 쪽이 나중). language-packs.md 「확인할 것」의 「작업 F 다」를 이 동작으로 바꿨다.
- **main 위로 다시 얹기:** 충돌은 language-packs.md 「확인할 것」 하나였다. 리뷰어 안내대로 첫 줄은 main(D-76 C)의 문장을, 바꾸기 줄은 이 브랜치의 「지우지 않고 올린다」를 두었다.

### 리뷰 반영 검증 (다시 얹은 트리)

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 0, `scripts/check-forbidden-deps.sh` 통과.
- `cargo test --workspace --no-fail-fast`: 104 묶음, 통과 2366·실패 0·무시 60(`test result` 줄의 합. `... ok` 줄로 다시 세면 2365, 앞과 같은 한 줄 섞임). main 의 D-76 C 시험이 함께 든 수다.
- 바인딩 재생성: `FirstSyncView.language_hide_at_risk`·`SyncUnlockView` 를 더한 diff 를 리뷰 반영 커밋에 넣었고, 다시 돌려 diff 없음.
- UI(CI 와 같은 명령): `typecheck`·`lint`·`test`(357 통과, 실패 0)·`build` 모두 exit 0.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| 서버가 거절된 다시 봉하기의 옛 판을 남김 | `a_rejected_reseal_of_a_row_already_on_the_new_key_still_removes_the_old_envelope` |
| 메모리 서버가 같음 | `a_row_already_uploaded_with_the_new_key_supersedes_the_old_envelope_and_the_rotation_finishes` |
| 다시 봉하기가 새 판의 판을 견주지 않음 | 위와 같음(옛 판이 나중인 방향) |
| 거절을 남은 수로 셈 | 위와 같음 |
| 다시 봉하기의 논스를 0 으로 고정 | `resealed_envelopes_never_share_a_nonce` |
| `fresh` 를 늘 거짓으로 | `recovering_a_key_on_a_device_without_one_starts_the_connect_flow` |
| 미리보기가 `hide` 를 견주지 않음 | `first_sync_preview_flags_a_local_language_choice_that_would_drop_the_servers_hide` |
| 상태가 보지 않은 키를 본 것으로 | `key_fields_are_unknown_until_this_run_has_seen_the_keys` |
| UI `flowAfterUnlock` 가 늘 `null` | UI 시험 1 실패(357 중) |
| `resume_rotation` 의 진행 다시 비우기를 뺌 | **실패하지 않음** — 비우지 않아도 다시 봉한 행을 같은 풀에서 받아 `sync_row` 가 새 순번이 되어 풀린다(리뷰어가 예상한 그대로). 시험은 그 수렴을 지키는 것으로 두고, 다시 비우기는 깔끔함을 위한 것이라 남겼다 |

복구는 모두 `git checkout HEAD -- <파일>`, 끝에 `git status` 깨끗.

띄운 것: 없음(시험 바이너리와 시험 안의 루프백 서버만, 모두 끝남) / 끈 것: 없음.
