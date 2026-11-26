# macOS 서명·공증과 출시 빌드 과정 판단 기록

[배포](../../guides/design/distribution.md) 「공개 배포: macOS」·「출시 빌드 과정」([D-25](../../adr/d-25-distribution.md))을 구현하며 내린 판단과 확인 결과를 남긴다. 사용자 요청(2026-11-26): Apple Developer 인증서·API 키는 사용자가 준비한다. Windows·자동 업데이트·라이선스 고지는 이번 범위가 아니다.

## 만든 것

- `scripts/macos-release-build.sh`: 출시 번들 → CLI 넣기 → 안쪽부터 서명(hardened runtime, entitlements, 보안 타임스탬프) → 앱 공증·`stapler` → `hdiutil` `.dmg` → `.dmg` 서명·공증·`stapler` → `.sha256`. 서명 값이 없으면 임시 서명(`-`)으로 같은 과정을 돌고 이름에 `unsigned` 를 붙인다.
- `apps/desktop/src-tauri/Entitlements.plist`(`com.apple.security.device.audio-input` 하나), `apps/desktop/src-tauri/tauri.release.conf.json`(`bundle.macOS.minimumSystemVersion`).
- `.github/workflows/release.yml`: `v0.*.*` 태그 → `ci.yml`(같은 시험·린트, `workflow_call` 을 더했다) → macOS arm64 빌드·서명·공증 → Release 초안. Windows 갈래는 자리만 주석으로 둔다.
- 설계 문서에 확정 값·비밀값 목록·로컬 명령, 수동 확인 절차에 「출시 빌드 (서명·공증)」 표.

## 최소 macOS 버전: 13.4

설계는 「구현 때 Tauri·transcribe.cpp 요구 사항을 보고 정한다」였다. 실제로 링크되는 것의 대상 버전(`vtool -show-build` 의 `minos`)을 쟀다(2026-11-26, macOS 27.2.1, Xcode SDK 27.2, rustc 1.99.0).

| 구성 요소 | 관찰한 값 | 요구 |
| --- | --- | --- |
| ONNX Runtime 정적 라이브러리(`ort` 2.0.0-rc.12 가 받는 `libonnxruntime.a`, Silero VAD 용, `vad-rs` 경유) | 오브젝트 1069개 모두 `minos 13.4` | **13.4** — 미리 빌드된 파일이라 우리가 낮출 수 없다 |
| transcribe.cpp(`transcribe-cpp-sys` 0.3.1, ggml Metal) | `MACOSX_DEPLOYMENT_TARGET` 없이 빌드하면 `minos 27.0`(빌드한 컴퓨터의 macOS) | 소스는 macOS 15 기능을 `@available(macOS 15.0, …)` 로 가린다. Metal 라이브러리는 실행 파일에 넣어(`GGML_METAL_EMBED_LIBRARY`) 실행 때 컴파일한다. 13.4 로 컴파일된다(아래 「확인」) |
| Rust(rustc `aarch64-apple-darwin`) | 실행 파일 `minos 11.0`(기본값) | 11.0 |
| Tauri 2 | 기본 `minimumSystemVersion` 10.13 | 10.13 |
| 앱 코드의 AppKit 호출 | `activateWithOptions`(10.6) 등. macOS 14 전용 API(`yieldActivation…`, `activate()`)는 쓰지 않는다 | 13.4 보다 낮다 |

가장 높은 요구가 ONNX Runtime 의 13.4 라 그 값으로 정했다. 선택지였던 14.0 은 근거가 없고(13.4 에서 막히는 것을 찾지 못했다), 13.4 보다 낮게 적으면 ONNX Runtime 코드가 그 아래 macOS 에서 깨질 수 있다.

**함께 찾은 문제.** 배포 대상 버전을 주지 않으면 transcribe.cpp(cmake) 오브젝트가 빌드한 컴퓨터의 macOS(27.0) 대상으로 컴파일되는데 실행 파일에는 rustc 기본값 11.0 이 적힌다. 컴파일러가 27.0 기준으로 가용성 검사를 하므로 낮은 macOS 에서 열린 뒤 없는 API 를 불러 깨질 수 있다. 그래서 출시 스크립트는 출시 설정의 값을 `MACOSX_DEPLOYMENT_TARGET` 으로 줘 rustc·cc·cmake 가 모두 같은 대상으로 컴파일하게 한다. 개발 빌드(`scripts/macos-dev-build.sh`)는 그대로다 — 빌드한 컴퓨터에서만 쓰므로 문제가 없고, 바꾸면 CLI·앱 빌드가 서로 다른 값으로 transcribe.cpp 를 다시 빌드할 수 있다.

**출시 전용 설정 파일로 둔 까닭.** 브리프는 `tauri.bundle.conf.json` 에 넣을 것으로 예상했다. 그 파일은 개발 빌드도 쓰므로 최소 버전을 거기 두면 개발 빌드의 `Info.plist` 도 바뀌고, Tauri CLI 가 그 값을 `MACOSX_DEPLOYMENT_TARGET` 으로 넘기면 개발 스크립트의 `cargo build -p talkloft`(값 없음)와 번들 빌드(값 있음)가 번갈아 transcribe.cpp 를 다시 빌드한다. 출시 스크립트만 `--config tauri.release.conf.json` 을 하나 더 합친다(Tauri CLI 는 `--config` 를 여러 번 받아 차례로 합친다).

## 서명 흐름 판단

- **Tauri 번들러의 서명·공증을 쓰지 않는다.** Tauri 가 번들을 서명한 뒤에 CLI 를 넣으면 봉인이 깨진다. 개발 스크립트와 같이 `APPLE_*` 환경 변수를 지우고 번들을 만든 뒤, CLI 를 넣고 직접 서명한다. 식별자는 개발 빌드와 같다(번들 `dev.talkloft.desktop`, CLI `--identifier dev.talkloft.cli`, D-32).
- **안쪽부터 서명, `--deep` 으로 서명하지 않는다.** `--deep` 은 검사(`codesign --verify --deep --strict`)에만 쓴다.
- **CLI 에도 audio-input entitlement.** hardened runtime 에서는 entitlement 가 없는 실행 파일이 마이크를 열면 무음이다. CLI 도 녹음을 열 수 있다. 설계는 앱에 대해서만 적었다.
- **다른 entitlement 는 넣지 않는다.** 앱은 시스템 프레임워크 말고 동적 라이브러리를 싣지 않고(ONNX Runtime·transcribe.cpp 모두 정적), WebView 의 JIT 는 시스템의 WebContent 프로세스가 한다. 그래서 `allow-jit`·`disable-library-validation` 이 필요 없다. 서명된 빌드로 실제 녹음·화면이 되는지는 사람이 본다(아래).
- **`unsigned` 빌드도 hardened runtime·entitlement 를 같게 한다.** 임시 서명(`-`)만 다르다. 비공개 테스터용 빌드가 출시 빌드와 같은 런타임 제약으로 돌아 entitlement 누락이 미리 드러난다.
- **공증을 두 번 한다(앱 zip, 그다음 `.dmg`).** 둘 다 `stapler` 로 붙인다. `.dmg` 만 공증하면 거기서 꺼낸 앱은 처음 열 때 Apple 서버에 물어야 한다. 설계 「통과하면 stapler로 결과를 붙인다」를 앱과 `.dmg` 둘 다에 적용했다. 대가는 공증 대기 시간(보통 몇 분씩)이다.
- **`.dmg` 는 `hdiutil` 로 만든다.** Tauri 의 dmg 번들은 Finder 를 AppleScript 로 움직여 창 배치를 꾸민다. CI 러너와 무음 트랙에서 화면을 건드리지 않게 앱과 `/Applications` 링크만 넣는다. 창 배경·아이콘 배치는 없다.
- **인증서는 있는데 공증 값이 없으면 실패한다.** 공증 안 된 Developer ID 빌드가 실수로 Release 에 올라가지 않게. 로컬에서 서명 흐름만 볼 때는 `TALKLOFT_SKIP_NOTARIZATION=1`(이름에 `unnotarized`).
- **개발용 `TALKLOFT_SIGNING_IDENTITY` 를 읽지 않는다.** 출시용은 `TALKLOFT_RELEASE_SIGNING_IDENTITY` 다. 셸에 개발용 자체 서명 인증서를 넣어 둔 사람이 출시 스크립트를 돌려도 그 인증서로 「서명된」 출시 빌드가 나오지 않는다.
- **CI 의 인증서 이름은 비밀값으로 받지 않는다.** 넣은 `.p12` 에서 「Developer ID Application」 인증서의 SHA-1 을 읽는다. 비밀값이 하나 줄고, 이름 오타로 실패하지 않는다.
- **태그와 버전.** 워크플로가 태그(`v0.1.0`)를 `TALKLOFT_EXPECT_VERSION` 으로 넘기고 스크립트가 앞의 `v` 를 떼고 `workspace.package.version` 과 비교한다. 다르면 빌드 전에 실패한다.

## 확인

이 컴퓨터(macOS 27.2.1, Apple Silicon)에서 돌렸다. 실제 앱은 띄우지 않았다(무음 트랙).

- **비밀값 없는 경로:** `scripts/macos-release-build.sh` → `target/release/dist/Talkloft_0.1.0_aarch64_unsigned.dmg` 와 `.sha256`(`shasum -c` 통과). 번들: `Contents/MacOS/` 에 `talkloft-app`·`talkloft`(CLI), `Contents/Resources/silero_vad_v4.onnx`, `LSMinimumSystemVersion` 13.4. 두 실행 파일 `minos 13.4`, 서명 `flags=0x10002(adhoc,runtime)`, 식별자 `dev.talkloft.desktop`·`dev.talkloft.cli`, entitlement `com.apple.security.device.audio-input`. `codesign --verify --deep --strict` 통과. 링크 때 「더 새 macOS 용으로 빌드된 오브젝트」 경고 0건. `.dmg` 를 `-nobrowse` 로 붙여 보니 `Talkloft.app` 과 `Applications` 링크가 있고, 안의 앱도 `--verify --deep --strict` 통과.
- **서명 경로:** 임시 키체인(로그인 키체인·검색 목록 밖)에 openssl 로 만든 자체 서명 코드 서명 인증서를 넣고 `TALKLOFT_RELEASE_KEYCHAIN`·`TALKLOFT_RELEASE_SIGNING_IDENTITY`(SHA-1)·`TALKLOFT_SKIP_NOTARIZATION=1` 로 돌렸다 → `…_unnotarized.dmg`. 앱·CLI 모두 `flags=0x10000(runtime)`, 보안 타임스탬프 있음, audio-input entitlement, `--verify --deep --strict` 통과. `.dmg` 도 서명·타임스탬프가 있다. 끝나고 키체인을 지웠고 `security find-identity` 에 남지 않았다.
- **실패해야 하는 경로:** 인증서만 있고 공증 값 없음, 공증 값 일부만 있음, 키체인에 없는 인증서 이름, 태그와 다른 버전(`TALKLOFT_EXPECT_VERSION=v0.2.0`) — 넷 다 빌드 전에 오류 문구로 멈췄다.
- **공증:** 실제 키가 없어 제출하지 않았다. `xcrun notarytool submit --help` 로 `--key`·`--key-id`·`--issuer`·`--keychain-profile`·`--wait`·`--timeout`·`--output-format json` 을, `notarytool log <id>`(출력 경로 생략 시 표준 출력)와 `stapler staple`·`validate` 사용법을 확인했다. 결과 JSON 의 `status`·`id` 를 `plutil -extract` 로 읽는 것은 예시 JSON 으로 확인했다.
- **워크플로:** `actionlint` 1.7.12(+ shellcheck 0.11.0, `mise exec` 로 받음) — `release.yml` 경고 0. `ci.yml` 에는 원래 있던 `$CRATES` 따옴표 정보 3건만 나온다(일부러 나누는 값이라 그대로 둠). 스크립트 `shellcheck` 경고 0.
- **기존 검증:** Rust 코드는 바꾸지 않았다. `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` 통과, `cargo test --workspace --no-fail-fast` 1868개 통과·실패 0·무시 57(시험 바이너리 69개). UI 는 바꾸지 않아 pnpm 검사는 돌리지 않았다. 새 코드는 셸 스크립트·워크플로라 Rust 시험을 더하지 않았고, 구분력은 위 「실패해야 하는 경로」 넷과 서명 검사 두 군데의 실제 실패로 갈음한다.
- **고친 것(확인 중에 나온 것):** ① 임시 서명의 플래그는 `0x10002(adhoc,runtime)` 라 `flags=0x10000(runtime)` 만 보던 검사가 틀렸다. ② `codesign … | grep -q` 가 `pipefail` 에서 SIGPIPE 로 맞는데도 실패로 읽혔다 — 출력을 변수에 받은 뒤 보게 고쳤다.
- **참고:** macOS 27 의 `hdiutil` 은 `create`·`attach` 에 「deprecated, `diskutil image` 를 쓰라」 경고를 내지만 동작한다. GitHub 러너의 macOS 에서도 쓸 수 있는 `hdiutil` 을 그대로 쓴다. 없어지면 `diskutil image create` 로 바꾼다.

## 리뷰 반영

리뷰어 판정 「고친 뒤 병합」(막음 0). 코디네이터 판정대로 모두 반영했다.

- **비밀값을 잡 env 에서 뺐다.** 처음 판은 다섯 비밀값을 잡 전체 env 에 둬 `pnpm install`·서드파티 액션·의존성 `build.rs`·`tauri build` 가 모두 환경 변수로 볼 수 있었다. 이제 비밀값은 「유무 확인」 스텝(출력 `signing=true|false` 만 낸다)과 「서명·공증」 스텝의 env 에만 있다. 서명 스텝에는 `signing == 'true'` 일 때만 값이 들어간다. 스텝 안에서도 스크립트를 부르기 전에 원래 비밀값 변수를 `unset` 한다.
- **빌드와 서명을 나눴다.** 스크립트에 `TALKLOFT_RELEASE_STEP=all|build|package` 를 더했다. `build` 는 서명 값을 읽지 않는다(엉터리 값을 줘도 번들을 만든다 — 확인함). 워크플로는 `build` 를 비밀값 없이 돌린 뒤, 서명 스텝 안에서 임시 키체인·`AuthKey.p8` 를 만들고 `package` 를 돌리고 `trap` 으로 바로 지운다. 그래서 잠금이 풀린 키체인과 키 파일이 빌드 동안 없다. 로컬 한 번에 돌리기(`all`, 기본)는 그대로다.
- **비밀값 일부만 있음은 실패한다.** 워크플로: 다섯 중 하나라도 있으면 다섯 다 있어야 하고, 아니면 빠진 이름을 출력하고 실패한다. 스크립트: 서명 인증서가 비었거나 `-` 인데 공증 값(프로필·키 경로·Key ID·Issuer 어느 것이든)이 있으면 실패한다.
- **게시된 Release 를 덮지 않는다.** 재실행 때 `gh release view --json isDraft` 가 `true` 일 때만 `--clobber` 로 올리고, 게시됐으면 실패한다.
- **정리.** 마지막 `if: always()` 정리 스텝이 `cert.p12`·`AuthKey.p8`·임시 키체인을 지운다(서명 스텝의 `trap` 이 못 도는 취소 등). 키체인 암호에 `::add-mask::` 를 붙였다.
- **러너의 Developer ID 중간 인증서.** 실제 인증서 없이는 확인할 수 없다. 첫 실제 서명 실행에서 볼 것으로 [수동 확인 절차](../../guides/manual-check.md) 「출시 빌드 (서명·공증)」의 「서명·공증」 줄에 적었다. 없으면 `.p12` 에 중간 인증서를 함께 넣거나 워크플로에서 Apple 의 중간 인증서를 임시 키체인에 더한다.

반영 뒤 확인:

- **워크플로의 유무 확인 스텝:** 그 `run` 을 뽑아 `env -i` 로 갈래마다 돌렸다. 없음 → 종료 0, `signing=false`. 다섯 다 → 0, `signing=true`. 하나씩만(다섯 갈래) → 모두 1. 넷(Issuer 빠짐) → 1, 「빠진 것: MACOS_NOTARY_ISSUER_ID」.
- **스크립트 갈래(종료 코드):** 인증서 없음 + 공증 프로필 → 1. 인증서 없음 + 키 셋 → 1. 인증서 없음 + Key ID 만 → 1(셋 다 있어야 함). 인증서 `-` + 프로필 → 1. 키체인에 없는 인증서(`package`) → 1. 잘못된 단계 이름 → 1. 번들 없이 `package` → 1. `build` + 엉터리 서명 값 → 0, `dist` 없이 번들(CLI 포함)만. 그 뒤 `package`(값 없음) → 0, `…_unsigned.dmg`. 임시 키체인의 자체 서명 인증서로 `package` + `TALKLOFT_SKIP_NOTARIZATION=1` → 0, `…_unnotarized.dmg`, 앱·CLI `flags=0x10000(runtime)`·타임스탬프, `--verify --deep --strict` 통과(키체인은 지웠다). `all`(값 없음) → 0, `…_unsigned.dmg`, 번들 안 CLI·Silero, `adhoc,runtime`, `.sha256` 일치.
- `actionlint`(+ shellcheck) 경고 0, 스크립트 `shellcheck` 경고 0.
- 공통 검증: `cargo fmt --all --check`·`cargo clippy --workspace --all-targets -- -D warnings` 통과, `cargo test --workspace --no-fail-fast` 1868개 통과·실패 0·무시 57(시험 바이너리 69개).

## 사용자가 준비해 넣을 것

GitHub 저장소 Settings → Secrets and variables → Actions → Repository secrets. 형식은 [배포](../../guides/design/distribution.md) 「서명·공증 비밀값」 표.

- `MACOS_CERTIFICATE_P12`: Developer ID Application 인증서 + 개인 키 `.p12` 의 base64 한 줄
- `MACOS_CERTIFICATE_PASSWORD`: 그 `.p12` 암호
- `MACOS_NOTARY_KEY_P8`: App Store Connect API 키 `AuthKey_<KEY_ID>.p8` 파일 내용
- `MACOS_NOTARY_KEY_ID`: Key ID
- `MACOS_NOTARY_ISSUER_ID`: Issuer ID(UUID)

로컬에서 돌릴 때는 인증서를 로그인 키체인에, API 키는 `xcrun notarytool store-credentials` 로 키체인 프로필에 넣고 `TALKLOFT_RELEASE_SIGNING_IDENTITY`·`TALKLOFT_NOTARY_PROFILE` 을 준다.

## 사람이 확인할 것

[수동 확인 절차](../../guides/manual-check.md) 「출시 빌드 (서명·공증)」 표: 실제 공증 제출, `spctl`·`stapler validate`, 브라우저로 받은 `.dmg` 설치, 마이크 권한 요청 창과 녹음이 무음이 아닌지, 접근성 권한과 덮어 설치 뒤 유지, 번들 안 CLI, 가능하면 13.4~14 대 macOS 에서 한 번.

## 남은 것

- 자동 업데이트(Tauri 업데이터, minisign 키, `latest.json`, 첫 실행 안내의 업데이트 확인 질문). 워크플로에 자리를 만들지 않았다.
- Windows x64 갈래(NSIS·서명, D-40).
- 라이선스 고지(`cargo-about`, 「정보」 창). 서명에는 영향이 없다 — 번들 리소스에 파일이 더해질 뿐이고, 서명이 번들 전체를 마지막에 봉인한다.
- 설정 창의 「CLI 설치」(D-21)는 아직 앱에 없다. 출시 번들 안의 CLI 는 `Contents/MacOS/talkloft` 경로로 직접 부른다.
