# 로그 캡처 시험이 줄을 잃어 거짓 통과하는 꼴 판단 기록

[ffi 릴레이 로그 카나리아 판단 기록](2026-11-28-flaky-relay-log.md)이 찾은 기제(tracing 의 콜사이트 관심 캐시)가 워크스페이스의 다른 로그 캡처 시험에도 있는지 보고, 위험한 것을 같은 꼴(자식 프로세스 + 전역 구독자)로 고쳤다. 다음 시험이 같은 실수를 하지 않게 공용 도우미 `talkloft_core::test_support` 를 두고 [로그 설계](../../guides/design/logging.md) 「구현 규칙」의 시험 쪽에 한 문단을 더했다. 무음 트랙이고 실제 앱·데이터 폴더·키체인을 쓰지 않았다. 시작 커밋은 `cbbd4b5` 다.

## 결론

- 위험한 시험은 셋이었고 모두 고쳤다: core `session::integrated::tests` 의 두 시험, desktop `tests/content_log.rs`. desktop `settings_db::tests` 의 시험은 캐시 위험은 없었지만 캡처 범위가 좁아 같은 꼴로 바꿨다(아래 판단).
- **content_log 는 실제로 거짓 통과했다.** 블로킹 스레드의 `correction saved` 줄에 고친 텍스트를 일부러 넣어도 옛 꼴(`set_default`)은 통과했고, 새 꼴(전역)은 `text leaked into the general log` 로 실패했다. 범위 구독자는 그 스레드의 줄만 받으므로 `spawn_blocking` 안의 줄은 처음부터 검사 밖이었다 — 시험 주석도 「그 로그 줄은 블로킹 스레드라 이 범위 구독자 밖이다」라고 적고 있었다.
- 나머지 13개 파일은 이미 자식 프로세스 + 전역 구독자이거나, 시험 하나뿐인 별도 실행 파일에서 전역 구독자를 걸거나, 보는 줄이 그 시험 본문에만 있는 자리라 위험이 없다.

## 기제(요약)

원본은 ffi 판단 기록 「기제」다. 두 갈래가 있다.

1. **관심 캐시**: 살아 있는 디스패처가 하나 이하이면 tracing-core 는 콜사이트를 처음 등록할 때 그 자리를 처음 지난 **스레드의** 기본 구독자만 본다. 범위 구독자로 모으는 동안 구독자 없는 다른 시험 스레드가 같은 자리를 먼저 지나면 그 자리는 `Interest::never` 로 굳고, 다음 `register_dispatch` 까지 이 시험의 줄도 버려진다.
2. **스레드 범위**: `with_default`·`set_default` 는 건 스레드의 줄만 받는다. 시험 하나뿐인 바이너리여도 블로킹·작업 스레드의 줄은 오지 않는다. 그 스레드가 먼저 지난 자리는 1 의 길로 이 스레드에서도 굳을 수 있다.

전역 구독자는 둘 다 없앤다 — 모든 스레드의 기본값이 되고, 콜사이트 등록이 어느 스레드에서 일어나도 전역 구독자를 본다.

## 세는 범위와 방법

범위: 저장소에 커밋된 `crates/**.rs`·`apps/**.rs`(시작 커밋 `cbbd4b5`, `git grep`). 시험 안에서 tracing 줄을 모아 단언하는 시험을 센다. 실제 실행 파일을 자식으로 띄워 그 표준 오류를 보는 CLI 시험(`apps/cli/tests/playground.rs`·`proposal.rs`)은 프로덕션 `logging::init`(전역)을 지나므로 위험 밖으로 두고 세지 않았다.

- **방법 A — 구독자를 거는 쪽**: `subscriber::with_default`·`dispatcher::with_default`·`*::set_default`·`set_global_default`·`.init()`·`install_log_sink(`·`impl tracing::Subscriber` 가 있고 시험 표시(`#[test]`·`#[tokio::test]`·`fn main`)가 있는 파일. `src/main.rs`(프로덕션) 제외. **16개.**
- **방법 B — 단언하는 쪽**: `logs.contains`·`log.contains`·`general.contains`·`captured_logs`·`lines.lock`·`logging::init(`·`logging::build(` 가 있는 파일. **20개.** 이 가운데 tracing 줄을 모아 단언하지 않는 7개를 뺐다: `apps/cli/src/logging.rs`·`apps/cli/src/main.rs`·`apps/desktop/src-tauri/src/shell/mod.rs`(프로덕션 `logging::init`), desktop `reload.rs`·`settings_screen/tests.rs`(`logging::build` 를 내용 로그 손잡이로만 쓰고 줄을 보지 않는다), `apps/cli/tests/playground.rs`·`proposal.rs`(위 범위 밖). 남은 **13개.**
- 둘의 차이: A 에만 있는 것은 `apps/desktop/src-tauri/src/settings_db.rs`(자체 `Subscriber` 구현, 단언이 `lines.len()`), `crates/audio/src/segment.rs`·`crates/host/src/settings/tests.rs`·`crates/host/src/sync/tests.rs`(단언 이름이 `logs()`·`captured()` 등이라 B 의 낱말에 안 걸림). B 에만 있는 것은 `crates/runtime/tests/pipeline_canary.rs`(`logging::init` 이라 A 의 낱말에 안 걸림). **합집합 17개 파일**이고 아래 표가 전부다. A 만 썼으면 1개, B 만 썼으면 4개를 놓쳤다.

## 판정

| 파일 | 꼴 | 위험 | 까닭 · 한 것 |
| --- | --- | --- | --- |
| core `session/integrated/tests.rs` (시험 2) | `with_default`, 같은 바이너리 | **있음 → 고침** | `Trace::from_session` 의 `dictionary applied`·`relay replaced text differs` 와 `set_integrated_prompt` 의 자리를 다른 core 시험이 구독자 없이 지난다. 「경고가 없다」(`warned=false` 갈래)·「카나리아가 없다」가 거짓 통과할 수 있었다 |
| desktop `tests/content_log.rs` | `set_default`, 시험 하나뿐인 바이너리 | **있음 → 고침** | 블로킹 스레드 줄이 검사 밖(위 「결론」, 실제로 거짓 통과를 보였다) |
| desktop `src/settings_db.rs` | 자체 `Subscriber` + `with_default` | 캐시 위험 없음, 범위 좁음 → 고침 | `of_settings_reset` 의 `warn!` 자리를 지나는 시험이 이것뿐이고 `len()==1` 이 「있다」를 본다. 다만 초기화(`recovery.reset()`)를 범위 밖에서 불러 그 길의 줄은 경로 검사를 받지 않았다 |
| core `trace/tests.rs`·`chain/tests.rs` | 자식 + 전역 | 없음 | 이미 같은 꼴 |
| audio `segment.rs`(2)·engine `stt.rs`(3)·host `settings/tests.rs`·`sync/tests.rs` | 자식 + 전역 | 없음 | 이미 같은 꼴 |
| ffi `relay_tests.rs` | 자식 + 전역 | 없음 | 앞 판단 기록에서 고침 |
| ffi `tests.rs`(2) | `with_default` | 없음 | 줄을 내는 자리가 그 시험 본문에만 있다(앞 판단 기록) |
| runtime `tests/logging.rs`(범위 구독자 9곳 + 자식 3) | 별도 바이너리, `with_default` | 없음 | 「없다」를 보는 줄(`debug-hidden`·`ort-info`·카나리아 등)이 모두 그 시험 본문의 자리이고 범위 안에서만 지난다. 라이브러리 자리(`emit_warnings` 의 `warn!`)는 「있다」로 본다 — 빠지면 시끄럽게 실패한다. 블로킹 스레드 길이 없다 |
| runtime `tests/canary.rs`·`tests/pipeline_canary.rs` | 시험 하나 + 전역 | 없음 | |
| engine `tests/supervisor.rs` | `harness = false` + 전역 | 없음 | |
| relay `tests/log.rs`·sync-server `tests/log.rs` | 시험 하나 + 전역 | 없음 | |

## 고친 것

- **공용 도우미** `crates/core/src/test_support.rs`(`#[cfg(any(test, feature = "test-support"))]`): `run_log_child(child)` 가 이 시험 바이너리를 `--ignored --exact <child> --nocapture --test-threads=1` 로 다시 띄우고 `test <child> ... ok` 줄까지 확인한다. 자식의 `capture_logs()` 는 환경 변수 `TALKLOFT_LOG_CAPTURE_CHILD` 가 있을 때만 `TRACE` 까지 받는 전역 구독자를 걸고 `CapturedLogs`(`take`·`lines`)를 돌려준다. 사건은 `LEVEL target: 메시지 칸=값`, 스팬 생성·나중 기록도 한 줄씩이다 — 스팬 칸으로 새는 것도 잡는다.
- core `a_replacement_mismatch_with_the_relay_is_warned_without_content`·`the_device_prompt_is_recorded_and_compared_with_the_relay`: 부모 + `_child`(무시 표시)로 나눴다. 갈래마다 `logs.take()` 로 그 발화의 줄만 보고, 「있다」 단언으로 같은 발화의 `dictionary applied` 줄이 잡혔는지 먼저 본다.
- desktop `a_failed_reset_shows_the_path_but_does_not_log_it`: 같은 꼴. 이제 `recovery.reset()` 부터 `of_settings_reset` 까지의 줄을 모두 본다. 「있다」는 `kind=SettingsReset … command failed` 정확히 1줄.
- desktop `content_log`: `set_default` 를 `set_global_default` 로 바꿨다(실제 앱 `logging::init` 과 같은 길). 「있다」 단언에 블로킹 스레드의 `correction saved` 를 더했다.
- `docs/guides/design/logging.md` 「구현 규칙」 시험 쪽에 공용 도우미·「있다」 단언·시험 하나뿐인 바이너리도 전역으로 건다는 문단을 더했다.

판단:

- **도우미 자리**: 새 시험 전용 크레이트 대신 core 의 `test-support` 기능을 골랐다. 새 크레이트는 [워크스페이스](../../guides/design/workspace.md) 크레이트 표·그림을 바꿔야 해 이 작업의 경계 밖이고, platform 이 이미 같은 꼴(`test-support` 기능, dev-dependencies 에서만 켬)을 쓴다. 로그를 캡처하는 크레이트는 모두 core 에 의존한다. 도우미는 `tracing` 만 쓰고(구독자를 손으로 구현) core 에 새 의존을 더하지 않는다. `std::process::Command` 를 쓰지만 시험 기능 뒤에만 있다.
- 이미 같은 꼴을 손으로 쓴 시험(audio·engine·core chain/trace·host·ffi)은 경계 밖이라 도우미로 옮기지 않았다. 옮기면 각 크레이트의 `run_log_child`·`capture_logs` 사본이 사라진다 — 다음 작업 후보다.
- content_log 는 시험 하나뿐인 바이너리라 자식 프로세스 없이 전역으로만 바꿨다. 쓰는 스레드는 `drop(logging)` 이 닫아 남은 줄을 흘리고, 전역 디스패치는 프로세스 끝까지 남는다.

## 구분력

모두 고친 것을 커밋(`515ec9c`)한 뒤 프로덕션 코드에 누출을 일부러 넣고 `--no-fail-fast` 로 돌렸다. 복구는 `git checkout HEAD -- <파일>`, 복구 뒤 `git status` 깨끗.

| 넣은 것 | 시험 | 결과 |
| --- | --- | --- |
| `trace.rs` 치환 불일치 `warn!` 에 `leak = outcome.replaced_text.expose()` | core 치환 불일치 시험 | 실패(자식 줄에 `leak=카나리아치환`) |
| `trace.rs` 프롬프트 판 `warn!` 을 같을 때도 냄 | core 프롬프트 시험 | 실패(`warned=false` 갈래 `left: true, right: false`) |
| `commands/error.rs` `of_settings_reset` 의 `warn!` 에 `%detail`(경로 포함) | desktop 초기화 실패 시험 | 실패(`settings_db.rs:377` 경로 단언) |
| `history.rs` `correction saved` 에 `leak = text.expose()`(블로킹 스레드) | desktop `content_log` 새 꼴 | 실패(`text leaked into the general log`, 줄 `leak="카나리아편집문장.`) |
| 같은 누출 | desktop `content_log` 옛 꼴(`cbbd4b5` 의 파일) | **통과** — 거짓 통과를 실증 |

## 검증

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음.
- `cargo test --workspace --no-fail-fast` 병렬 3회, `-- --test-threads=1` 1회: 네 번 모두 시험 묶음 106개, 통과 2411·실패 0·무시 65. 무시에는 새 자식 시험 3개(core 2, desktop 1)가 든다.
- 띄운 것: 시험 안 자식 시험 프로세스 / 끈 것: 모두(시험이 끝나며 끝남).

## 남은 것(보고만)

- [워크스페이스](../../guides/design/workspace.md) 「시험」의 「범위 구독자로 로그 내용을 검사하는 시험은 … `tests/` 아래 별도 파일로 둔다」는 이번에 본 대로 모자라다(시험 하나뿐인 별도 파일도 블로킹 스레드 줄을 놓쳤다). 그 줄을 이렇게 바꾸기를 제안한다: 「로그 내용을 검사하는 시험은 범위 구독자(`set_default`·`with_default`)를 쓰지 않고 전역 구독자로 본다. 같은 바이너리에 다른 시험이 있으면 `talkloft_core::test_support` 로 자식 프로세스에서 돌린다([로그](logging.md) 「구현 규칙」).」 이 작업의 경계 밖이라 고치지 않았다.
- 손으로 쓴 같은 꼴의 사본(audio `segment.rs`, engine `stt.rs`, core `chain/tests.rs`·`trace/tests.rs`, host `settings/tests.rs`·`sync/tests.rs`, ffi `relay_tests.rs`)을 공용 도우미로 옮기는 일.
