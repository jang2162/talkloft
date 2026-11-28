# ffi 릴레이 로그 카나리아 시험이 가끔 실패한 까닭 판단 기록

D-76 작업 D 워커가 main `e7d1f3f` 의 `cargo test --workspace` 에서 `crates/ffi` 의 `relay_tests::connect_and_check_failures_keep_the_token_out_of_the_log` 가 한 번 실패하고 다시 돌리면 통과했다고 보고했다. 이 시험은 릴레이 연결·연결 확인의 실패 길이 토큰을 로그에 남기지 않는지 보는 보안 시험이라, 「실제로 샜다」인지 「시험이 로그를 잘못 잡았다」인지 가린다. 무음 트랙이고 실제 앱·데이터 폴더·키체인을 쓰지 않았다.

## 결론

- **실제 누출이 아니다.** 실패 길의 로그 줄 15개를 모두 찍어 보았고 카나리아가 든 줄은 없다. 토큰이 로그로 가는 코드 길도 없다(`relay::connect` 는 URI 를 `SecretString` 으로만 들고, 남기는 줄은 오류 문장·릴레이 ID·문제 설명이다).
- **다른 시험의 로그가 섞인 것도 아니다.** 시험은 `with_default` 범위 구독자를 썼고, 범위 구독자는 그 스레드의 줄만 받는다. `Captured` 는 시험마다 새로 만든다(전역이 아니다).
- **원인은 반대 방향이다: 잡혀야 할 줄이 빠졌다.** tracing-core 의 콜사이트 관심 캐시 때문이다. 줄이 빠지면 `lines.len() >= 5` 가 가끔 실패하고, 덜 빠지면 시험이 통과하지만 빠진 줄은 카나리아 검사를 비껴간다 — 보안 시험이 거짓으로 통과할 수 있는 결함이다.
- 원래 실패 메시지는 보고에 남지 않아 직접 보지 못했다. 위 결론은 기제를 결정적으로 재현해서 얻었다(아래).

## 기제

tracing 은 `info!` 같은 자리(콜사이트)마다 「받을 구독자가 있나」를 처음 지날 때 한 번 계산해 캐시한다. tracing-core 0.1.36 `callsite.rs` 에서:

- 살아 있는 디스패처가 하나 이하이면(`has_just_one`) 계산은 `Rebuilder::JustOne` 으로 **그 자리를 처음 지난 스레드의** 기본 구독자만 본다.
- ffi 시험 바이너리에는 전역 구독자가 없고 범위 구독자를 쓰는 시험은 셋뿐이라, 거의 늘 `has_just_one` 이다.
- 그래서 이 시험이 구독자를 만든 뒤, 병렬로 도는 다른 시험이 구독자 없는 스레드에서 같은 자리(`relay connection link refused`, `relay check failed`, `ffi 호출이 실패했다`, hyper 의 연결 줄 등)를 **처음** 지나면 그 자리는 `Interest::never` 로 캐시되고, 다음 `register_dispatch` 전까지 이 시험의 줄도 버려진다.

```mermaid
sequenceDiagram
    participant T as 이 시험 스레드
    participant O as 다른 시험 스레드(구독자 없음)
    participant C as 콜사이트 캐시
    T->>C: 범위 구독자 등록(이미 등록된 자리만 다시 계산)
    O->>C: 처음 지나는 자리 등록 — JustOne: 이 스레드 기본값(NoSubscriber)
    C-->>C: Interest::never 캐시
    T->>C: 같은 자리에서 줄을 냄
    C-->>T: never — 줄이 버려짐
```

저장소는 이 현상을 이미 알고 있었다. `docs/guides/design/workspace.md` 「시험」은 범위 구독자로 로그 내용을 보는 시험을 다른 시험과 같은 바이너리에 두지 말라고 하고, host `settings::tests`·`sync::tests` 는 같은 까닭으로 자식 프로세스 + 전역 구독자를 쓴다. ffi 시험(D-74 F)은 그 규칙 밖에 있었다.

## 재현

| 실행 | 수정 전 | 수정 뒤 |
| --- | --- | --- |
| 그 시험만 30회 | 실패 0 | 실패 0 |
| ffi 시험 바이너리 전체 40회(병렬) | 실패 0 | 실패 0 |
| ffi 전체 `--test-threads=32` 를 6개씩 동시에 60회 | 실패 0 | 실패 0 |
| ffi 전체 `--test-threads=1` 20회 | — | 실패 0 |
| `cargo test --workspace --no-fail-fast` | 4회 실패 0 | 6회 실패 0 |
| `cargo test --workspace --no-fail-fast -- --test-threads=1` | — | 1회 실패 0 |

자연 실패는 수정 전에도 다시 나지 않았다 — 창이 이 시험이 도는 수십 ms 이고, 그 사이 다른 시험이 같은 자리를 프로세스에서 처음 지나야 한다. 그래서 기제를 직접 일으켜 보았다.

- **수정 전 꼴에 다른 스레드를 끼움**: 구독자를 만든 뒤 다른 스레드에서 `relay::connect` 를 잘못된 링크로 한 번 부르고 나서 원래 본문을 돌렸다. 잡힌 줄이 15개에서 12개로 줄었다 — `relay connection link refused` 세 줄이 모두 빠졌다. 시험은 여전히 통과했다(12 ≥ 5). 빠진 줄에 토큰이 있었어도 보이지 않았을 것이다.
- **수정 뒤 꼴에 같은 것을 끼움**: 줄이 빠지지 않고 통과했다.

## 고친 것

시험만 고쳤다. 로그 출구 코드(`logging.rs`)는 그대로다 — 실제 앱은 `install_log_sink` 로 전역 구독자를 걸어 이 캐시 문제가 생기지 않는다(전역 구독자가 모든 자리에 관심을 낸다).

- `connect_and_check_failures_keep_the_token_out_of_the_log` 는 이 시험 바이너리를 자식 프로세스로 다시 띄운다(`--ignored --exact <자식> --test-threads=1`, 환경 변수 `TALKLOFT_FFI_RELAY_LOG_CHILD`). host 의 두 시험과 같은 꼴이다.
- 자식 `..._child`(무시 표시)는 `install_log_sink(Captured, Trace)` 로 **Android 와 같은 길**의 전역 구독자를 걸고 같은 실패 길을 지난다. 전역이라 tokio 작업 스레드의 줄도 잡힌다. 수준은 `Trace` 다(릴리스 기본 `Info` 보다 엄하다).
- `lines.len() >= 5` 를 「실패 길마다 그 줄이 실제로 잡혔다」로 바꿨다(`relay connection link refused` 3, `relay address refused`·`relay id refused`·`relay connected`·`relay check failed`·`ffi 호출이 실패했다` 각 1 이상). 줄이 빠지면 카나리아 검사를 비껴가지 않고 시끄럽게 실패한다.

판단: 별도 `tests/` 파일(workspace.md 규칙의 첫 해법) 대신 자식 프로세스를 골랐다. 이 시험은 `crate::relay::connect`·`crate::tests::open`·설정 DB 트리거 같은 크레이트 안 도구를 써서, `tests/` 로 옮기면 가짜 보안 저장소·호스트를 공개 겉면으로 다시 만들어야 한다. 자식 프로세스는 host 에서 이미 쓰는 같은 규칙의 둘째 해법이다.

## 구분력

- `relay::connect` 첫머리에 `tracing::info!(uri = uri.expose_secret(), "connect")` 를 넣자 부모·자식 모두 `talkloft_ffi::relay: token in the log` 로 실패했다. 되돌린 뒤 `git status` 깨끗.
- 수정 전 꼴의 「다른 스레드 끼움」에서 빠진 것은 `relay connection link refused` 세 줄이다 — 새 존재 단언이 그 경우 `0 lines` 로 실패한다.

## 같은 꼴의 다른 시험(ffi·host)

| 시험 | 위험 | 까닭 |
| --- | --- | --- |
| ffi `tests::the_log_sink_gets_redacted_lines` | 없음 | 줄을 내는 `warn!`·`info!` 가 이 시험 본문에만 있는 자리다. 다른 스레드가 먼저 지날 수 없다 |
| ffi `tests::a_failing_log_sink_does_not_panic_the_caller` | 없음 | 줄을 모으지 않는다. 자리도 이 시험에만 있다 |
| host `settings::tests::a_db_that_stays_broken_warns_once_per_commit` | 없음 | 이미 자식 프로세스 + 전역 구독자 |
| host `sync::tests::rotation_and_recovery_leave_no_secret_in_logs_or_output` | 없음 | 이미 자식 프로세스 + 전역 구독자 |

범위 밖이라 고치지 않았지만 같은 꼴(공유 자리의 줄을 범위 구독자로 같은 바이너리에서 봄)일 수 있는 후보: `crates/core/src/session/integrated/tests.rs`(540·595행 `with_default`), `apps/desktop/src-tauri/src/settings_db.rs`(380행). `crates/runtime/tests/logging.rs` 는 규칙대로 별도 바이너리다.

## 낡은 시험 바이너리(보고만)

워커 둘이 워크트리 `target/` 에서 다른 체크아웃 경로가 박힌 opus 시험(`encoder_label_matches_the_locked_version` 은 `env!("CARGO_MANIFEST_DIR")` 로 `Cargo.lock` 을 연다)을 만났다는 건을 보았다. 고치지 않았다.

- target 을 공유하는 설정은 찾지 못했다: 셸 환경에 `CARGO_TARGET_DIR`·`RUSTC_WRAPPER`·`SCCACHE` 없음, 저장소 `.cargo/config.toml` 없음, `~/.cargo/config*` 없음, `mise.toml`·`~/.config/mise/config.toml`·`orca.yaml`(셋업: `mise trust`·`mise install`·`pnpm install`·codegraph init)에 target 관련 줄 없음.
- 지금 `target/` 이 있는 워크트리 셋(`flaky-relay-log`·`android-screens-d`·`packs-docs-e`)의 `deps/*.d` 에는 자기 경로만 있다.
- 가설(확인 안 함): 워크트리 폴더가 무시 파일(`target/`)째 다른 체크아웃에서 복사됐거나, 지운 워크트리의 같은 이름 폴더에 `target/` 이 남아 다시 쓰였다. 다시 나면 그 워크트리의 `target/debug/deps/talkloft_opus-*.d` 첫 줄 경로와 `stat -f %SB target` 을 남겨 두면 가릴 수 있다.

## 검증

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음.
- `cargo test --workspace --no-fail-fast`: 시험 묶음 105개, 통과 2407·실패 0·무시 61(ffi 통과 59·무시 2 — 새 자식 시험이 무시 하나를 더한다).
- `scripts/check-ffi-sensitive.sh` 통과.
- 띄운 것: 시험 안 릴레이·wiremock·자식 시험 프로세스 / 끈 것: 모두(시험이 끝나며 끝남).
