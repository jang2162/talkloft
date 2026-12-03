# 이월 정리와 macOS 번들 라이선스 고지 판단 기록

무음 트랙이다. 실제 앱을 띄우지 않았고, 실제 데이터 폴더·키체인을 쓰지 않았다. 시작 커밋은 `a3923de` 다. 사용자는 이 작업과 README 가 끝나면 macOS 앱을 먼저 릴리스하므로 1 이 릴리스를 막는 항목이었다.

## 한 것

| 커밋 | 내용 |
| --- | --- |
| `3c76ca7` | 1. 데스크톱 번들의 라이선스 고지: `notices/`(cargo-about 설정·꼴, 생성된 Cargo·npm 의존 목록), `scripts/gen-licenses.sh`(`--check`), `scripts/check-bundle-notices.sh` 와 그 시험, 출시 번들 설정·출시 스크립트·CI, 설정 창 「정보」 화면(명령 `about_view`·`license_notice`, 한·영 문구, 시험), `mise.toml` 의 cargo-about, distribution.md 「라이선스 고지」, config.md 「설정 창의 틀」, `THIRD_PARTY_NOTICES.md` |
| `f4b2e74` | 2. 로그 시험 사본 일곱 곳을 `talkloft_core::test_support` 로 옮김, `CapturedLogs::text()` |
| `99a9e71` | 3. `check-ffi-sensitive.sh` 가 함수·생성자 인자를 본다. 처음 돌려 걸린 `connect_relay(uri: String)` 을 `SensitiveText` 로 바꾸고(바인딩 재생성) Android 파사드를 맞춤, ffi.md 「검사」 |
| `8da06e7` | 4. `talkloft stats` 텍스트 출력의 받은 기록 줄과 시험, stats-dashboard.md 「CLI와 MCP」 |
| `9199a7e` | 5. 쓰기 경로가 새로 들어오는 꼴 밖 릴레이 ID 만 거절, 시험, relay.md 「연결과 끊기」 |
| (이 커밋) | 이 기록 |

## 1. 데스크톱 번들의 라이선스 고지

- **번들에 싣는 것:** `Contents/Resources/notices/` 에 다섯 파일 — `THIRD_PARTY_NOTICES.md`, ONNX Runtime 1.24.2 `LICENSE`·`ThirdPartyNotices.txt`, `cargo-licenses.txt`, `npm-licenses.txt`. 출시 번들 설정(`tauri.bundle.conf.json`)의 `bundle.resources` 맵이 원본 경로에서 바로 싣는다. `tauri.release.conf.json` 은 이 설정 위에 얹히므로(출시 스크립트의 `pnpm … bundle --config tauri.release.conf.json`) 출시 빌드에도 실린다.
- **ONNX Runtime 원문은 Android 자산 하나를 함께 쓴다.** 데스크톱의 `ort 2.0.0-rc.12` 가 받는 pyke 미리 빌드본은 `ms@1.24.2` 다(`ort-sys` 의 `build/download/dist.txt`). Android 와 같은 판이라 원문을 복사하지 않고 `apps/android/app/src/main/assets/notices/` 를 가리켰다. sha256 은 D-75 D 기록·`THIRD_PARTY_NOTICES.md` 의 값과 같다(`2f07c727…922c`, `0e07b95f…cee2`).
- **Rust 의존 목록이 출시에 필요한가 — 필요하다고 판단했다.** distribution.md 「라이선스 고지」가 「`cargo-about`·npm 라이선스 도구로 만든 의존성 라이선스 목록을 앱에 넣고 "정보" 창에서 보여 준다」고 정해 두었다. MIT·BSD·Apache 모두 바이너리 배포에 고지 동봉을 요구한다. `07-release-check.md` 는 README·사용자 문서 목록이라 이 판단에 보탤 것이 없었다.
- **목록을 커밋한다(빌드 때 만들지 않는다).** 리뷰가 라이선스 변화를 diff 로 보고, 출시 빌드가 도구·네트워크 없이 같은 파일을 싣는다. 대신 CI `ui` 잡이 `scripts/gen-licenses.sh --check` 로 잠금 파일과 맞는지 본다. Cargo 목록은 `--frozen`(네트워크 없이 크레이트 소스의 라이선스 파일만)이라 컴퓨터·때와 상관없이 같다. 일부 크레이트 라이선스 파일이 CRLF 라 LF 로 맞췄다(맞추지 않으면 git 이 줄 끝을 바꿔 `--check` 가 어긋난다 — 실제로 경고가 나서 고쳤다).
- **Cargo 목록의 범위:** 워크스페이스 전체를 `aarch64-apple-darwin`·`aarch64-linux-android`·`x86_64-linux-android` 대상으로, 빌드·개발 의존과 우리 크레이트(`publish = false`)를 빼고. 데스크톱·CLI·Android 가 한 목록을 같이 쓰도록 넓게 잡았다(릴레이·동기화 서버의 의존도 들어 있어 약간 넘친다 — 넘치는 고지는 해가 없다). 456개 크레이트, 라이선스 8종(MIT 399, Unicode-3.0 19, Apache-2.0 11, MPL-2.0 11, BSD-3-Clause 9, ISC 4, Zlib 2, BSD-2-Clause 1). `accepted` 밖 라이선스(GPL 류)가 들어오면 생성이 실패한다. MPL-2.0(uniffi·cssparser 등)은 파일을 고치지 않고 쓰는 한 원본 위치를 알리는 것으로 족하다고 보고 허용했다 — **사람이 확인할 것**.
- **npm 목록도 넣었다.** 화면 코드의 런타임 의존은 넷(`@tauri-apps/api`·`react`·`react-dom`·`scheduler`)뿐이라 `pnpm licenses list --prod --json` 과 각 패키지의 라이선스 파일 원문으로 만든다. 라이선스 파일이 없는 패키지가 생기면 생성이 실패한다.
- **cargo-about 는 GitHub 릴리스 바이너리(`github:EmbarkStudios/cargo-about` 0.9.3, 2026-10-26 판, mise 가 SLSA 출처를 확인)로 깐다.** crates.io 판을 `cargo:` 로 깔면 `cli` 기능이 없어 실행 파일이 생기지 않았다.
- **「정보」 화면을 새로 만들었다.** 설정 창에 판 정보·라이선스를 볼 자리가 없었다. D-68 틀대로 내비 「관리」 끝에 「정보」(아이콘 `info`, 경로 `/about`)를 두고, 판 줄과 고지 다섯 줄(묶음 카드의 줄, 오른쪽 「보기」)을 보인다. 「보기」를 누를 때만 원문을 읽어 줄 아래 360px 높이 상자에 펼친다(큰 것은 수백 KB). 화면은 고지 ID(`NoticeId`)로만 고르고 경로를 보내지 않는다. 번들에 없으면 `notice_missing`(한·영 문구). 개발 빌드(`debug_assertions`)만 저장소 원본으로 물러선다 — 출시 빌드는 번들에 실린 것만 보인다. 트레이의 「정보」 메뉴는 두지 않았다(트레이 항목은 D-68 범위 밖이고 최소로 갔다).
- **확인:** 출시 스크립트의 build 단계(`TALKLOFT_RELEASE_STEP=build scripts/macos-release-build.sh`, 서명·공증 없음)로 번들을 두 번 만들었다. 두 번째는 커밋 `3c76ca7` 의 파일로, 스크립트 안의 `check-bundle-notices.sh` 가 「고지 5개가 원본과 같다」로 통과했고 exit 0 이다. 번들의 ONNX Runtime 두 파일 sha256 도 위 값과 같다. 스크립트는 package 단계(서명 직전)에도 같은 검사를 한다.

## 2. 로그 시험 도우미로 옮기기

옮긴 것: audio `segment.rs`(1), engine `stt.rs`(2), core `chain/tests.rs`(1)·`trace/tests.rs`(1), host `settings/tests.rs`(1)·`sync/tests.rs`(1), ffi `relay_tests.rs`(1) — 시험 8개. 각 크레이트의 `run_log_child`·`capture_logs`·`Captured`·`Buf` 사본을 지웠다.

- 도우미의 줄 꼴(`LEVEL target: 메시지 칸=값`)이 tracing-subscriber `fmt` 와 달라도 단언(`matches`·`contains`·첫 낱말이 수준)이 그대로 맞았다. 단언을 바꾼 곳은 없다. 글 하나로 보는 단언이 많아 `CapturedLogs::text()`(줄을 이은 글)를 더했다.
- ffi `relay_tests` 는 구독자를 `capture_logs` 로 바꾸지 않았다. 그 시험은 Android 와 같은 `install_log_sink` 길을 보는 것이 목적이라 자식 띄우기(`run_log_child`)와 자식 판별(`LOG_CHILD_ENV`)만 도우미로 옮겼다(`sync_tests.rs` 와 같은 꼴).
- 옮기지 않은 것: runtime `tests/logging.rs` 의 `run_child` 는 사본이 아니다 — 프로덕션 `logging::init` 이 파일·표준 출력에 쓰는 것을 자식 폴더로 보는 시험이라 도우미의 전역 수집기로 바꾸면 보는 것이 달라진다.
- engine 은 `tests/supervisor.rs` 가 아직 tracing-subscriber 를 써서 dev 의존을 남겼다. audio·host 는 지웠다(`Cargo.lock` 의 두 줄).

## 3. `check-ffi-sensitive.sh` 의 함수 인자

- 바인딩의 `fun`·`constructor` 인자 목록(여러 줄이면 닫는 괄호까지 모은다)을 필드와 같은 규칙(글자를 담는 타입 + 목록 낱말로 시작하는 이름)으로 본다. 콜백 인터페이스 메서드(Rust → Kotlin)도 같은 꼴이라 함께 본다. `data class X (` 는 `fun`·`constructor` 가 아니라 필드 검사로만 간다(두 번 걸리지 않는다).
- **처음 돌린 결과 진짜 구멍이 하나 나왔다:** `connectRelay(relayId, uri: kotlin.String)` — 토큰이 든 연결 URI 를 Android 가 평범한 `String` 으로 넘기고 있었다(인터페이스와 구현 두 줄). 오탐이 아니라 D-72 「`Sensitive<String>` 을 FFI 너머로 지킨다」에 어긋난 것이라 고쳤다: ffi `connect_relay(relay_id, uri: Arc<SensitiveText>)`, 바인딩 재생성, Android 파사드 `connectRelay(relayId, uri: CharSequence)`(동기화 입구 `syncConnect(input: CharSequence)` 와 같은 꼴, 호출하는 쪽은 `String` 을 그대로 넘겨 컴파일된다), `RealTalkloft` 가 `SensitiveText(…).use { … }` 로 감싼다. 고친 뒤 지금 바인딩에서 걸리는 것 0.
- 남은 틈(ffi.md 「보지 않는 것」에 적음): 목록 낱말이 아닌 이름의 인자. 특히 `setApiKey(name, value: kotlin.String)` 의 `value` 는 API 키 값인데 걸리지 않는다(`key` 를 목록에 넣지 않는 까닭은 ffi.md). `syncConnect(input)` 를 `String` 으로 되돌려도 걸리지 않는다(아래 구분력 「harmless」 줄).

## 4. `talkloft stats` 텍스트 출력

품질 줄 아래에 `saved.unmeasured`·`quality.preview_unmeasured` 가 하나라도 0 이 아니면 「다른 기기에서 받은 기록은 재는 값이 없어 뺐다: 절약한 시간 N건, 미리보기 수정 M건」 한 줄. 둘 다 0 이면 숨긴다(화면의 D-82 한 줄과 같은 규칙). CLI 의 다른 줄처럼 한국어만이다(CLI 텍스트 출력은 D-70 범위 밖).

## 5. 꼴 밖 릴레이 ID 가 새로 들어올 때

- **넣었다.** host `settings::write_inner` 가 검증을 통과한 뒤, 바꾸기 전 `config` 문서의 `pipeline.relays` 키에 없던 ID 가운데 `relay_id_problem` 에 걸리는 것을 오류(`config.yaml`, `pipeline.relays.<id>`)로 내고 아무것도 쓰지 않는다(`WriteError::Invalid`). 바꾸기 전·뒤가 모두 손에 있어(relay-ffi-f 기록이 말한 「변경 비교」) 검증 자체를 바꿀 필요가 없었다.
- **막지 않는 것:** 이미 저장된 꼴 밖 ID 는 시작 때 경고로 읽히고(`SettingsDb::open` 이 연다), 그 릴레이의 다른 칸이나 다른 설정을 바꾸는 쓰기도 지난다. **되돌리기(`Edit::Undo`)는 검사하지 않는다** — 전에 이 기기에 있던 값으로 돌아가는 것이라 꼴 밖 ID 를 지운 뒤 되돌리면 되살아나야 한다고 보았다(브리프에 없던 판단). 에이전트 제안·플레이그라운드 저장은 검사한다(둘 다 `config` 몫을 쓰지 못해 실제로 걸릴 일은 없다).
- **동기화는 해당이 없다.** `pipeline` 은 기기 설정 `config` 문서에 있고, sync.md 「몫」대로 `config` 문서는 올리지도 얹지도 않는다. 그래서 `SettingsGate` 에는 넣지 않았다.
- 가져오기 미리보기(`prepare_settings_import` 등)는 검증만 보므로 「통과」로 보였다가 적용에서 이 오류가 날 수 있다. 오류는 다른 검증 오류와 같은 꼴로 화면·CLI 에 오므로 그대로 두었다(남은 것).
- 영향: ffi `an_imported_relay_id_outside_the_shape_can_still_be_disconnected` 가 꼴 밖 ID 를 화면 쓰기로 만들어 쓰고 있어 실패했다. 꼴 안의 자리표시 ID 로 쓴 뒤 설정 DB 본문을 SQL 로 바꿔 「규칙 전에 들어온 ID」를 흉내 내게 고치고, 같은 시험에 「새 꼴 밖 ID 는 거절」 단언을 더했다.

## 구분력

수정을 커밋한 뒤 되돌리거나 누출을 넣고 돌렸다. 복구는 `git checkout HEAD -- <파일>`, 매번 끝에 `git status` 깨끗.

| 항목 | 넣은 것 | 결과 |
| --- | --- | --- |
| 1 | 번들 설정에서 `onnxruntime-ThirdPartyNotices.txt` 줄을 뺌 | `about::tests::every_notice_is_mapped_…` 실패, `scripts/tests/check-bundle-notices.sh` 7 통과 1 실패 |
| 1 | `notices/npm-licenses.txt` 에 한 줄 더함 | 실제 출시 번들에 `check-bundle-notices.sh` exit 1(「원본과 다르다」), `gen-licenses.sh --check` 실패(diff) |
| 1 | `about.toml` 의 `accepted` 에서 `MPL-2.0` 을 뺌 | `gen-licenses.sh --check` 가 `failed to satisfy license requirements` 로 실패 |
| 1 | (스크립트 시험 안) 번들에서 파일 하나 지움 / 바이트 하나 더함 | 둘 다 exit 1 |
| 2 | audio: 첫 VAD 오류만 남기는 조건을 `>= 1` 로 | 실패(`vad failed` 줄 수) |
| 2 | engine: `warm_up_ms` 에 1 더함 | 실패 |
| 2 | engine: 「model takes no」를 `warn!` 으로 | 실패(`INFO` 단언) |
| 2 | core chain: 「provider ignores vocabulary; dropped」를 `warn!` 으로 | 실패 |
| 2 | core trace: `dictionary applied` 에 `leak = 치환한 글` | 실패(자식 줄에 `leak=카나리아7f3e`, `trace/tests.rs` 의 카나리아 단언) |
| 2 | host settings: 같은 커밋의 두 번째부터 `debug!` 를 `warn!` 으로 | 실패(수준 목록) |
| 2 | host sync: `rotate_key_with` 첫머리에 `trace!(leak = 암호문구)` | 실패(`passphrase leaked`) |
| 2 | ffi relay: `connect` 첫머리에 `warn!(leak = URI)` | 실패(`relay_tests.rs:644` `token in the log`) |
| 3 | 생성 Kotlin 사본: `syncConnectRecovery(link: kotlin.String, …)` | 새 검사 실패 / **옛 검사(`HEAD~1`) 통과** — 브리프의 「동기화 연결 코드 인자를 String 으로」 |
| 3 | 사본: `connectRelay(…, uri: kotlin.String)`(고치기 전 꼴) | 실패 |
| 3 | 사본: 여러 줄 인자 목록의 `passphrase: kotlin.String?` | 실패 |
| 3 | 사본: 콜백 메서드 `onDictated(promptText: List<kotlin.String>, …)` | 실패 |
| 3 | 사본: 필드 `ApiKeyDeleted.rawText: ByteArray`(필드 검사가 그대로인지) | 실패 |
| 3 | 사본: `syncConnect(input: kotlin.String)` | **통과** — 목록 밖 이름이라 보지 않는 틈(ffi.md 「보지 않는 것」) |
| 4 | 줄을 내는 조건을 `false &&` 로 | `received_rows_left_out_…` 실패 |
| 4 | 조건을 `true` 로(늘 보임) | 같은 시험 실패(「뺀 것이 없으면 숨긴다」) |
| 5 | 새 ID 검사를 끔 | host `only_a_new_relay_id_…` 실패, ffi `an_imported_relay_id_…` 실패 |
| 5 | 「이전에 없던」 조건을 뺌(이미 있던 ID 도 거절) | host 시험 실패(이미 있는 ID 의 다른 칸 쓰기에서) |
| 5 | 되돌리기도 검사 | host 시험 실패(되돌리기에서) |

## 검증

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음(exit 0).
- `cargo test --workspace --no-fail-fast`: 시험 묶음 106개, 통과 2465·실패 0·무시 66.
- `scripts/check-ffi-sensitive.sh` 통과(1 파일), `scripts/check-forbidden-deps.sh` 통과.
- 바인딩 재생성(`scripts/gen-ffi-bindings.sh`, `cargo run -p talkloft-app --example export_bindings`) 뒤 diff 없음.
- UI(CI 와 같은 명령): `typecheck`·`lint`·`build` 통과, `test` 381개 통과·실패 0.
- `scripts/gen-licenses.sh --check` 통과, `scripts/tests/check-bundle-notices.sh` 8개 통과.
- Android JVM 시험(`--no-daemon`): `:core-bridge:testDebugUnitTest -Ptalkloft.hostFfiDir=target/debug` 37개(실제 ffi `RealFfiTest` 12개 포함, 건너뜀 1)·`:app:testDebugUnitTest` 106개, 실패 0.
- 출시 스크립트 build 단계: exit 0, 번들 고지 5개가 원본과 같음.

## 사람이 확인할 것

- 출시 빌드(서명·공증)로 만든 앱의 설정 창 「정보」에서 다섯 고지가 열리는지, ONNX Runtime 고지·Cargo 목록(수백 KB)을 펼칠 때 느린지. 이번에는 번들 안 파일만 스크립트로 보았고 앱 화면은 띄우지 않았다.
- `about.toml` 의 허용 라이선스 목록, 특히 MPL-2.0(uniffi·cssparser 계열 11개)을 허용한 판단.
- 「정보」를 내비 「관리」 끝에 둔 자리와 문구(한·영).

## 남은 것

- **Android 의 「판 정보·라이선스」에 Cargo 목록 싣기.** 이제 `notices/cargo-licenses.txt` 가 있으므로 `noticesAsset<Variant>` 처럼 자산으로 복사하면 된다(android.md 「릴리스 확인」의 ① 「배포 전에 할 것」). 이 작업의 경계(android.md·Android 앱) 밖이라 하지 않았다. android.md 「화면」의 「Cargo 의존의 라이선스 목록은 아직 없다」 문장도 그때 고친다 — 넣을 문장: 「Cargo 의존의 라이선스 목록은 `scripts/gen-licenses.sh` 가 만든 `notices/cargo-licenses.txt` 를 자산으로 복사해 보인다(데스크톱과 같은 파일).」
- `THIRD_PARTY_NOTICES.md` 의 opus-rs 절은 Android 가 Cargo 목록을 싣기 전까지 남겨 두었다(머리말에 적음).
- `setApiKey(name, value: String)` 의 키 값과, 이름이 목록 밖인 비밀 인자는 `check-ffi-sensitive.sh` 가 보지 않는다(ffi.md). 키 값도 `SensitiveText` 로 받으려면 ffi·파사드·화면을 함께 바꾼다.
- 가져오기 미리보기가 새 꼴 밖 릴레이 ID 를 미리 알리지 않는다(적용에서 오류). 미리보기에도 같은 `new_relay_id_problems` 를 붙이면 된다.
- workspace.md 「시험」의 범위 구독자 문장(로그 캡처 판단 기록 「남은 것」의 제안)은 이번 경계 밖이라 그대로다.

띄운 것: 시험 안의 자식 시험 프로세스·루프백 릴레이·wiremock, 출시 번들 빌드 두 번(`target/release/bundle/macos/Talkloft.app`, 실행하지 않음), Gradle(`--no-daemon`, `:core-bridge:testDebugUnitTest`·`:app:testDebugUnitTest`) / 끈 것: 모두(시험·빌드가 끝나며 끝남, Gradle 데몬은 남지 않음을 `pgrep` 로 확인). 에뮬레이터·앱은 띄우지 않았다.

## 리뷰 반영 (2026-12-03, 판정 「고친 뒤 병합」)

main `98c5570`(README 병합) 위로 옮긴 뒤(충돌 없음) 넷을 넣었다.

| 지적 | 반영 |
| --- | --- |
| 1. MPL-2.0 §3.2(a) 소스 위치 | `notices/cargo-licenses.hbs` 머리에 「Source code for each crate listed here is available at https://crates.io/crates/<name>/<version>.」 한 줄, `scripts/gen-licenses.sh` 로 다시 만듦. `--check`·`scripts/tests/check-bundle-notices.sh`(8) 통과 |
| 2. README 에서 화면 안내 | `README.md`·`README.ko.md` 「License」 절에 한 문장. `docs/manual` 에는 라이선스·「정보」 화면을 말하는 자리가 없어 더하지 않았다 |
| 3. ONNX Runtime 판 어긋남 | `about::tests::the_onnx_runtime_notice_matches_the_linked_version`: `Cargo.lock` 의 `ort-sys` 판으로 cargo 레지스트리의 `dist.txt` 를 읽어 `aarch64-apple-darwin` 미리 빌드본의 판(`ms@1.24.2`)을 얻고, 화면 문구(ko·en), `about.rs` 주석, `check-bundle-notices.sh`, `THIRD_PARTY_NOTICES.md`(태그), `scripts/onnxruntime-android.env` 가 그 판을 말하는지 본다. 크레이트 소스가 없으면(빌드 전) 실패한다 — 시험은 빌드 뒤에 돌므로 늘 있다 |
| 4. 꼴 밖 릴레이 ID 백업 가져오기 | 거절은 그대로 두고 문장을 키·할 일로 바꿨다: host `new_relay_id_message`(「가져올 설정의 릴레이 ID 가 꼴 밖이라 아무것도 가져오지 않았다: `pipeline.relays.<id>`. 가져올 파일에서 그 ID 를 영문 소문자·숫자·`-`·`_` 1~32자(예: `home`)로 바꿔 다시 가져온다」). 설정 창 미리보기(`prepare_import`)와 CLI 미리보기(`--yes` 없음)가 쓰기 전에 같은 검사(`new_relay_id_problems`)를 돌려 먼저 거절한다. 설정 창은 새 칸 거절 코드 `new_relay_id { id }` 로 한·영 문장을 고르고(`ImportPrepared::Rejected` 에 `errors` 를 더함, 쓰기 경로의 거절도 `FieldError::from_diagnostics` 가 같은 코드를 단다), 셸 문장 목록(`fieldErrors.shell.json`)을 다시 만들었다. 점이 든 ID 는 표시 경로가 `pipeline.relays["My.Relay"]` 라 코드는 경로 칸에서 읽는다 |

시험: desktop `a_backup_with_a_relay_id_outside_the_shape_is_refused_with_its_key_and_what_to_do`(처음 값 설정 DB + 꼴 밖 ID 백업 → 미리보기 거절·코드·키·할 일, 미리보기를 건너뛴 쓰기도 같은 코드로 거절·아무것도 안 씀, 꼴 안으로 고치면 통과), CLI `import_refuses_a_new_relay_id_outside_the_shape_and_says_what_to_do`(`--yes` 없음·있음 둘 다 거절·키·할 일·DB 그대로, 고치면 들어감), UI `screen.test.ts`(한국어 사전 = 셸 문장, 영어 문장). 셸 시험 주석과 UI 시험 이름의 「37개」는 이미 낡아 있었다(고치기 전 46개) — 지금 수 47 로 고쳤다.

링크 검사(`git ls-files` 기준, 추적되지 않은 파일·없는 앵커를 깨짐으로 본다, 코드 블록·HTML 주석 안은 뺀다): `README*.md`·`CONTRIBUTING.md`·`packs/README.md`·`THIRD_PARTY_NOTICES.md`·`docs/manual/**/*.md`·이 작업이 고친 설계 문서 다섯과 이 기록, 35 파일 링크 300개, 깨짐 0. 검사기가 잡는지 `README.md` 에 추적되지 않은 `AGENTS.md`·없는 앵커를 넣어 보았다(둘 다 잡음, 되돌림). 처음 돌렸을 때 README 의 주석 처리된 스크린샷 자리 둘이 걸려 HTML 주석을 빼도록 고쳤다(렌더되지 않는 자리, 기존 것).

구분력(커밋 `35536e1`·`58916f4`·`b65e955` 뒤 넣고 `git checkout HEAD --` 로 복구, 끝에 `git status` 깨끗): 꼴을 바꾸고 다시 만들지 않음 → `gen-licenses.sh --check` 실패 / 영어 화면 문구를 `1.24.1` 로 → 판 시험 실패 / `onnxruntime-android.env` 를 `1.25.0` 으로 → 판 시험 실패 / 설정 창 미리보기 검사를 끔 → desktop 시험 실패 / 코드 달기를 뺌 → desktop 시험 실패 / CLI 미리보기 검사를 끔 → CLI 시험 실패 / host 문장만 바꿈 → 셸 문장 시험 실패.

검증: `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` exit 0, `cargo test --workspace --no-fail-fast` 묶음 106개·통과 2468·실패 0·무시 66. `check-ffi-sensitive`·`check-forbidden-deps` 통과. 바인딩 재생성(ffi Kotlin, `bindings.ts`) diff 없음. `gen-licenses.sh --check` 통과, `scripts/tests/check-bundle-notices.sh` 8개 통과. UI `typecheck`·`lint`·`build` 통과, `test` 381개 통과·실패 0.

