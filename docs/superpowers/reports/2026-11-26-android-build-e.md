# D-72 작업 E(Android 빌드와 호스트 Kotlin 시험) 판단 기록

[D-72](../../adr/d-72-android-ffi-boundary.md) 「구현 나누기」의 E 를 구현하며 내린 판단과 뒤 작업으로 넘긴 것을 남긴다. 설계는 [Android 앱](../../guides/design/android.md) 「빌드」·「core 열기」·「시험」, [FFI](../../guides/design/ffi.md) 「Android TLS 초기화」·「시험」, [저장소와 크레이트 구조](../../guides/design/workspace.md) 「2단계에서 더하는 크레이트」·「테스트와 CI」가 원본이다. 무음 트랙이다 — 에뮬레이터·기기를 쓰지 않았고, 실제 앱·데이터 폴더·단축키·클립보드를 건드리지 않았다. `crates/ffi` 는 Android 초기화 자리만 고쳤고 세션 쪽(작업 C)과 생성 Kotlin 은 건드리지 않았다(재생성해도 diff 없음).

## 범위

```mermaid
flowchart LR
    subgraph tools["판 고정"]
        rt["rust-toolchain.toml<br/>targets: aarch64·x86_64-linux-android"]
        mise["mise.toml<br/>cargo:cargo-ndk 4.1.2 · java"]
        ndk["libs.versions.toml<br/>ndk = 28.2.13676358"]
    end
    subgraph ci["CI"]
        and["android 잡 (Ubuntu)<br/>NDK · Android clippy · 릴리스 .so 크기 · opus 교차 · -Ptalkloft.rust=true Gradle"]
        fb["ffi-bindings 잡 (macOS)<br/>바인딩 diff · 내용 검사 · RealFfiTest"]
    end
    subgraph rust["crates/ffi"]
        jni["android.rs<br/>JNI PlatformTls.nativeInit → rustls-platform-verifier"]
        guard["open_core: tls_not_initialized"]
    end
    subgraph kt["apps/android :core-bridge"]
        tls["PlatformTls + org.rustls aar(판 = Cargo.lock)"]
        loader["TalkloftLoader.open(prepareNative)"]
        real["RealFfiTest (호스트 ffi, JNA jar)"]
    end
    tools --> and
    kt --> fb
    tls --> jni
    loader --> tls
```

- 판 고정: `rust-toolchain.toml` 의 `targets`, `mise.toml` 의 `cargo:cargo-ndk = 4.1.2`, `apps/android/gradle/libs.versions.toml` 의 `ndk = 28.2.13676358`(AGP `ndkVersion` 두 모듈과 CI `sdkmanager` 줄이 읽는다).
- `scripts/build-android-ffi.sh`(새): 릴리스 두 ABI 빌드, NDK `llvm-strip --strip-unneeded`, 크기 표(잡 요약에도).
- CI `android` 잡: Rust·`cargo-ndk`·NDK 설치, Android 대상 clippy, 릴리스 `.so` 크기, `talkloft-opus` 교차 빌드, `-Ptalkloft.rust=true` Gradle, 릴리스 `.so` 산출물. `ffi-bindings` 잡: JDK·Gradle 과 `RealFfiTest`.
- `crates/ffi`: `src/android.rs`(새, `cfg(target_os = "android")`), `open_core` 의 초기화 검사, Android 전용 의존 `jni` 0.22.4·`rustls-platform-verifier` 0.7.1(워크스페이스 판).
- `apps/android`: `PlatformTls`(새), `TalkloftLoader.open(prepareNative)` 와 코드 `platform_tls`(문자열 자원 두 언어), rustls 저장소(`settings.gradle.kts`, 모듈 하나로 좁힘)와 aar 의존(판은 `Cargo.lock` 에서), `consumer-rules.pro`, 호스트 ffi 시험 배선(`-Ptalkloft.hostFfiDir`, 시험용 JNA jar), `RealFfiTest`(새), 시나리오 표와 가짜 파사드 고침.
- 문서: android.md(빌드 표·strip·크기·CI·TLS 검증기·시험·릴리스 확인), ffi.md(상태·자리·오류 코드·Android TLS 초기화·검사·시험), workspace.md(상태·Android 대상 줄·CI 표 세 줄).

## 브리프·문서에 없던 판단

- **NDK 는 r28c(`28.2.13676358`)다.** AGP 9.5.1 의 기본 NDK(`SdkConstants.NDK_DEFAULT_VERSION`, `com.android.tools:common:32.5.1` 에서 읽음)와 같아 AGP 가 APK 를 만들 때의 strip 과 cargo ndk 의 링커가 한 판이고, 16 KB 페이지 정렬이 기본인 판이다(만든 `.so` 의 `LOAD` 정렬 `0x4000` 을 `llvm-readelf` 로 확인). 2026-11 의 최신은 r30(`30.0.16248370`)인데 나온 날짜를 저장소 목록(`repository2-3.xml`)에서 알 수 없어 「2주」 규칙을 확인하지 못했다.
- **`cargo-ndk` 는 4.1.2(crates.io 최신, 2025-08)다.** mise 의 `cargo:` 백엔드로 고정했다 — `cargo install` 로 깔리므로 CI 에서는 `rustup toolchain install` 뒤에 둔다.
- **Kotlin 은 `mise.toml` 에 더하지 않았다.** D-72 결정 5·브리프의 글(「`mise.toml` 에 JDK·Kotlin」)과 달라 리뷰에서 사용자 결정 [D-77](../../adr/d-77-kotlin-version-in-gradle-catalog.md)로 보완했다: Kotlin 판의 정본은 `apps/android/gradle/libs.versions.toml` 이고 `mise.toml` 에는 JDK 만 둔다(근거·대가는 D-77).
- **JVM 시험은 새 모듈이 아니라 `:core-bridge` 의 단위 시험이다.** 파사드(`RealTalkloft`·`TalkloftLoader`)와 시나리오 표가 그 모듈에 있고, AGP 단위 시험이 호스트 JVM 에서 돈다. 순수 Kotlin/JVM 모듈을 따로 두면 파사드 소스를 나눠 가져와야 한다. 대가는 `ffi-bindings` 잡(macOS)에 Android SDK 가 있어야 한다는 것이다(GitHub macOS 이미지에 있다 — 아래 「사람·CI 가 확인할 것」).
- **JVM 시험은 workspace.md 대로 `ffi-bindings` 잡(macOS)에 붙였다.** Linux `android` 잡에도 Rust 가 있어 붙일 수 있지만, 바인딩을 방금 만든 그 라이브러리로 돌려 체크섬 어긋남도 함께 잡는 자리가 `ffi-bindings` 다.
- **실제 ffi 시험은 「속성이 있을 때만 돈다, 있으면 반드시 돈다」다.** `-Ptalkloft.hostFfiDir` 가 있으면 시험 JVM 에 `talkloft.hostFfi=required` 가 들어가 라이브러리를 못 읽으면 실패한다. 없으면 `assumeTrue` 로 건너뛴다(Ignored 로 보인다). 개발 기기·`android` 잡이 Rust 빌드 없이 `testDebugUnitTest` 를 돌 수 있게 하려는 것이다.
- **시험용 JNA 는 jar 를 따로 둔다.** aar 에는 Android 용 `libjnidispatch.so` 만 있어 호스트 JVM 에서 JNA 가 뜨지 않는다. `testImplementation(libs.jna)`(같은 판의 jar)를 더하니 시험 클래스 경로에 둘 다 들어가고 호스트용 `libjnidispatch` 를 jar 에서 찾는다. 기존 `BridgeTest` 「`.so` 없는 열기」는 그대로 `no_native_library` 다(이제는 JNA 는 뜨고 `talkloft_ffi` 를 못 찾는 `UnsatisfiedLinkError`).
- **TLS 초기화는 UniFFI 밖의 JNI 함수 하나다.** UniFFI 는 `jobject`(Context)를 나르지 못한다. `Java_dev_talkloft_android_bridge_PlatformTls_nativeInit` 을 `#[unsafe(no_mangle)] extern "system"` 으로 내보내고, jni 0.22 의 `EnvUnowned::with_env(...).resolve::<ThrowRuntimeExAndDefault>()` 로 JNI 오류·패닉을 Kotlin `RuntimeException` 으로 바꾼다. 생성 바인딩에 나타나지 않으므로 C 의 재생성과 겹치지 않는다. Kotlin 쪽은 `System.loadLibrary` 로 같은 `.so` 를 읽는다 — JNA 가 같은 이름으로 읽는 것과 같은 라이브러리다(Android 링커가 같은 경로를 한 번만 올린다).
- **`open_core` 가 초기화를 검사한다(`Internal { code: "tls_not_initialized" }`).** 초기화 없이 첫 HTTPS 가 나가면 검증기가 `expect("Expect rustls-platform-verifier to be initialized")` 로 패닉하고, 그 패닉은 hyper 연결 작업 안이라 어떤 오류로 보일지 정해져 있지 않다. 열 때 막는 쪽이 원인을 바로 보인다. 문서 주석을 고치지 않아 생성 Kotlin 이 바뀌지 않았다.
- **`TalkloftLoader.open` 에 `prepareNative` 를 더하고, 그 실패는 `Unavailable("platform_tls")` 다.** 로그 출구를 먼저 걸고(초기화 실패도 Rust 로그가 남게) 준비를 부른 뒤 데이터 폴더·`openCore` 로 간다. `LinkageError`(`.so` 없음)는 그대로 `no_native_library` 다. 기본값이 빈 함수라 JVM 시험은 넘기지 않는다(호스트 ffi 에는 그 초기화가 없다).
- **rustls 의 Kotlin 구성 요소 판은 `Cargo.lock` 에서 읽는다.** crate README 가 권하는 방식이다(`ValueSource` 로 읽어 구성 캐시와 맞음, `strictly` 로 건다). 그 aar 는 Maven Central 이 아니라 `github.com/rustls/rustls-platform-verifier/raw/maven-archive/…` 에만 있다 — 저장소를 더하되 `content { includeModule("org.rustls", "rustls-platform-verifier") }` 로 그 모듈 하나만 받게 좁혔다. 군 이름은 README 의 예(`rustls`)가 아니라 실제 저장소의 `org.rustls` 다(`gh api` 로 가지의 파일 목록을 보고 확인).
- **strip 은 스크립트가 NDK 의 `llvm-strip --strip-unneeded` 로 한다.** `cargo-ndk` 4.1.2 에는 strip 선택지가 없고 출력이 strip 되지 않았다(`file`: not stripped). 워크스페이스 `[profile.release] strip` 은 데스크톱 릴리스까지 바꾸므로 두지 않았다. APK 안의 `.so` 는 AGP 가 같은 방식으로 strip 한다. 스크립트는 strip 전 크기를 cargo 원본(`target/<대상>/release/`)에서 잰다 — 다시 돌릴 때 `cargo-ndk` 가 출력 사본을 바꾸지 않아 이미 strip 된 크기가 「strip 전」으로 찍히던 것을 고쳤다.
- **Android 대상 clippy 를 CI 에 더했다.** `android.rs` 는 호스트 clippy 가 보지 못한다(`cfg(target_os = "android")`). `cargo ndk -t arm64-v8a clippy -p talkloft-ffi --all-targets -- -D warnings` 한 ABI 로 충분하다(두 ABI 가 같은 코드).
- **`talkloft-opus` 교차 빌드를 `android` 잡에 따로 두었다(D-74 B 가 넘긴 것).** ffi 가 아직 opus 에 의존하지 않아 ffi 빌드로는 보이지 않는다. 이 기기에서 두 대상 모두 3초에 빌드됐다.
- **`audio --no-default-features` 와 Android 빌드(D-72 A 가 넘긴 것).** 지금 ffi 는 audio 에 의존하지 않는다(ffi.md 「자리」: 작업 C 가 더한다). C 가 `audio`(`default-features = false`)를 더하면 `scripts/build-android-ffi.sh` 가 그 조합을 Android 대상으로 빌드하게 되므로 따로 줄을 두지 않았다 — `ort` 의 Android 바이너리 문제는 그때 이 스크립트에서 드러난다(C 의 첫 확인과 겹치지 않게 비웠다).
- **ONNX Runtime 은 자리만 둔다.** `-Ptalkloft.onnxruntimeDir`(D-75 A)는 그대로이고, CI 에 가져오는 단계를 넣지 않았다. android.md 「다음 작업이 더할 자리」의 D-72 C 줄에 「스크립트·Gradle 줄에 잇고 크기 표에 `libonnxruntime.so` 를 더한다」를 적었다.

## 실제 ffi 와 맞대 본 결과 (D-75 A 가 넘긴 것)

D-75 A 는 시나리오 표의 기대값이 「Rust 출처를 사람이 읽은 것」이라 E 전에는 표와 Rust 의 갈림이 잡히지 않는다고 적었다. 처음 실제에 돌리니 표 10개 가운데 6개가 실패했다. 원인은 둘이었다.

| 갈림 | 실제 | 가짜(전) | 고친 것 |
| --- | --- | --- | --- |
| 처음 데이터 | 기본 프로필 셋(`ai_coding`·`messenger`(기본)·`document`), 기본 사전(용어 `React`·`useEffect`·`Kubernetes`·`talkloft`, 치환 4) | 프로필 `default` 하나, 빈 사전 | 시나리오가 처음 상태에 기대지 않게(전후 비교, 기본 프로필 ID 를 읽음). 가짜의 처음 데이터(프로필·사전)는 그대로 — 화면 시험이 단순한 데이터를 쓰고, 실제 기본 프로필·사전을 Kotlin 에 두 벌 두지 않는다. 다만 아래 `apiKeys` 줄의 `referencedKeys` 기본값은 Android 기본 설정의 LLM 제공자를 Kotlin 에 한 벌 더 둔 것이다 — 어긋나면 같은 시나리오를 실제에 돌리는 `RealFfiTest` 가 잡는다 |
| `apiKeys()` | 설정이 **참조하는 키만**, 상태(있음·없음)와 쓰는 제공자 ID(`anthropic-fast`·`openai-fast`)와 함께. 참조되지 않은 이름에 넣은 키는 보이지 않음 | **넣은 키만** 「있음」으로, 제공자 목록 빔 | 가짜를 실제에 맞춤(`referencedKeys`, 기본값 = Android 기본 설정의 LLM 제공자). 시나리오 「apiKeys lists the referenced keys with their state」를 더함 |

`apiKeys()` 의 갈림은 화면에 그대로 보였을 것이다(첫 실행 키 화면에 「없음」 줄이 가짜에서는 안 보임).

## 검증

이 기기: macOS arm64, JDK temurin 21.0.12(mise), Android SDK(`platforms;android-36.1`), NDK 없음. NDK 는 **시스템에 깔지 않고** 세션 임시 폴더에 r28c 배포본(`android-ndk-r28c-darwin.zip`, SHA-1 `fc20a6bf…dc6d` 이 Google 저장소 목록과 같음)을 풀어 `ANDROID_NDK_HOME` 으로만 썼고, 끝에 지웠다. Gradle 은 `-Pandroid.builder.sdkDownload=false` 로 돌려 AGP 가 SDK 에 NDK 를 받지 않게 했다(끝에 `~/Library/Android/sdk` 에 `ndk` 폴더가 없음을 확인). `cargo-ndk` 는 `mise install` 로 깔았다(mise 설치 폴더).

- `scripts/build-android-ffi.sh`: 두 ABI 릴리스 빌드 성공(1분 26초, 처음). 크기(ONNX Runtime 없음):

  | ABI | strip 전 | strip 뒤 |
  | --- | ---: | ---: |
  | arm64-v8a | 16,118,592 B (15.4 MiB) | 11,135,056 B (10.6 MiB) |
  | x86_64 | 16,586,008 B (15.8 MiB) | 12,781,816 B (12.2 MiB) |

  strip 뒤에도 동적 심볼(uniffi 66개 + `Java_…PlatformTls_nativeInit`)이 남는다(`llvm-nm -D`). `NEEDED` 는 `libdl`·`libm`·`libc` 뿐(`libc++_shared` 불필요). `LOAD` 정렬 `0x4000`(16 KB).
- `cargo ndk -t arm64-v8a --platform 26 clippy -p talkloft-ffi --all-targets -- -D warnings`: 통과(`android.rs` 포함).
- `cargo ndk -t arm64-v8a -t x86_64 --platform 26 build -p talkloft-opus --release`: 통과.
- `./gradlew -Ptalkloft.rust=true assembleDebug`(임시 NDK 를 `ANDROID_NDK_HOME` 으로): 성공, APK 에 `lib/arm64-v8a/libtalkloft_ffi.so`·`lib/x86_64/libtalkloft_ffi.so`(디버그, 각 약 170 MB — SDK 에 NDK 가 없어 AGP 가 strip 을 건너뜀. CI 는 strip 된다). dex 에 `org.rustls.platformverifier.CertificateVerifier` 와 `PlatformTls` 가 있다.
- `./gradlew assembleDebug testDebugUnitTest lintDebug`(기본, 호스트 ffi 없음): 성공. 단위 시험(`--rerun-tasks`) **실행 42·통과 30·실패 0·무시 12**(`RealFfiTest` 12개 건너뜀). 모듈별: `:core-bridge` `BridgeTest` 6·`FakeContractTest` 2(시나리오 11개)·`FileSecretStoreTest` 8·`KeystoreFrameTest` 3·`LogTest` 5·`RealFfiTest` 12(무시), `:app` `ManifestTest` 4·`StringsTest` 2. 시작 커밋(D-75 A 병합 뒤)은 29개였다 — 늘어난 13개는 `RealFfiTest` 12·`BridgeTest` 1.
- `cargo build -p talkloft-ffi --lib` 뒤 `./gradlew :core-bridge:testDebugUnitTest -Ptalkloft.hostFfiDir=target/debug`: **실행 36·통과 35·실패 0·무시 1**(`BridgeTest` 「`.so` 없는 열기」가 호스트 ffi 에서 건너뜀). `RealFfiTest` 12개 모두 통과(0.73초).
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy -p talkloft-ffi --features bindgen --all-targets -- -D warnings`, `scripts/check-forbidden-deps.sh` 통과. `scripts/gen-ffi-bindings.sh` 뒤 `crates/ffi/bindings` 에 변경 없음.
- `actionlint` 1.7.12 + `shellcheck` 0.11.0: 새 줄에는 지적 없음(기존 `rust-linux` 잡의 `$CRATES` SC2086 정보 셋만). `shellcheck scripts/build-android-ffi.sh` 통과.
- `cargo test --workspace --no-fail-fast`: **통과 2070·실패 0·무시 57**(`test result:` 줄 84개 합산). 이 작업은 Rust 시험을 더하지 않았다(새 Rust 코드는 Android 에서만 컴파일된다).

## 구분력

수정을 먼저 커밋(`f5dad7e`)한 뒤 한 자리씩 되돌려 돌렸다. 복구는 `git checkout HEAD -- <파일>` 이고 끝에 `git status` 가 깨끗했다.

| 되돌린 것 | 돌린 것 | 실패한 시험 |
| --- | --- | --- |
| `FakeTalkloft.apiKeys` 를 전의 「넣은 키만 있음」으로 | 기본 `:core-bridge:testDebugUnitTest` | `FakeContractTest.fakeMatchesEveryScenario`(새 시나리오 「apiKeys lists the referenced keys…」) |
| `TalkloftLoader` 가 `prepareNative` 를 부르지 않음 | 호스트 ffi | `BridgeTest.aFailingNativePreparationIsPlatformTlsAndSkipsOpening`(열려 버림) |
| 시험용 JNA jar(`testImplementation(libs.jna)`) 뺌 | 호스트 ffi | 13개 — `RealFfiTest` 12개 전부와 위 `BridgeTest` 하나. 건너뛰지 않고 실패한다(「속성이 있으면 반드시 돈다」) |
| rustls aar 판을 읽는 crate 이름을 틀리게 | `:core-bridge:assembleDebug` | 구성 실패 「rustls-platform-verifier-andr0id not found in …/Cargo.lock」 |
| Rust `crates/ffi/src/core.rs` 의 `content_field` 코드를 바꿈(호스트 라이브러리 다시 빌드) | 호스트 ffi | `RealFfiTest.realMatchesEveryScenario` — Rust 겉면의 계약 변화가 Kotlin 쪽 시험에서 잡힌다 |

처음 실제에 돌렸을 때 6개가 실패한 것(위 「실제 ffi 와 맞대 본 결과」)도 시나리오 표가 실제와 가짜를 가른다는 실증이다.

실증하지 못한 것: Rust 의 `tls_not_initialized` 검사와 `PlatformTls` → JNI 초기화는 Android 에서만 돈다. 호스트에는 그 코드가 없어 되돌려 볼 시험이 없다(기기 확인 몫).

## 사람·CI 가 확인할 것

- **CI 를 GitHub 러너에서 아직 돌려 보지 않았다.** 특히: macOS 이미지(`macos-latest`)에 Android SDK 가 있어 `ffi-bindings` 잡의 `:core-bridge:testDebugUnitTest` 가 구성되는지(없으면 `ANDROID_HOME` 을 잡는 단계가 필요하다), Ubuntu 이미지의 `$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager` 경로, `mise-action` 이 `cargo:cargo-ndk` 를 `cargo install` 로 까는 시간(캐시 전 약 1분), `-Ptalkloft.rust=true` 의 디버그 Rust 빌드 두 ABI 를 더한 잡 시간, rustls maven 저장소(GitHub raw)가 Gradle 에서 받아지는지(이 기기에서는 받아졌다).
- **모든 Rust 잡이 Android 표준 라이브러리 두 벌을 더 받는다**(`rust-toolchain.toml` 의 `targets`, D-72 가 정한 자리). 잡마다 내려받기가 조금 는다.
- **기기 확인(D-75 작업 F, 사람):** `PlatformTls.init` 이 실제 기기에서 성공하는지, 공인 인증서 서버에 HTTPS 로 닿는지, 자체 서명·사설 CA·사용자 CA 서버는 거절되는지. android.md 「릴리스 확인」에 줄을 더했다. JVM 시험은 이 길을 보지 못한다(호스트 빌드에는 초기화가 없다).
- **`tls_not_initialized` 검사는 Android 에서만 컴파일돼 시험이 없다.** Android 대상 clippy 가 컴파일만 본다.
- **사설 CA 안내(D-72 「확인할 것」):** 이 앱은 시스템 CA 만 믿으므로 사설 CA 로 연 셀프 호스팅 서버는 연결되지 않는다. 안내는 「공인 인증서(Let's Encrypt 등) 주소로」로 android.md 에 적었고, 화면 문구·오류 코드 연결은 D-75 작업 D 몫이다.

## 남은 것

- D-72 C: audio 를 더한 뒤의 Android 빌드, ONNX Runtime `.so` 가져오기를 스크립트·Gradle·크기 표에 잇기, 세션 겉면을 `RealFfiTest` 에(진행 중 HTTP 를 끊는 취소, `SessionListener` 콜백 예외).
- D-72 「확인할 것」의 크기: 첫 값은 위 표(ONNX Runtime 없음). `TalkloftCore` 를 여는 시간은 기기 몫(F).

## 리뷰 반영

리뷰 판정 「고친 뒤 병합」(막는 지적 없음). 로컬 `main`(`cd740e4`) 위로 rebase 했다 — 충돌은 `docs/guides/design/workspace.md` 두 자리였고 두 쪽을 모두 살렸다(ffi 상태 문단: 이 작업의 「작업 E 도 됐다」 + main 의 「`host --> sync` 는 D-71 작업 C 가 이었다」, 「테스트와 CI」 표: main 의 「금지 의존」 줄(릴레이 크레이트 몫이 늘어난 것) + 이 작업의 Android 빌드·FFI 바인딩·Android 앱 세 줄).

### 고칠 것 1 — `cargo:cargo-ndk` 가 쓰지 않는 잡에도 깔림

`jdx/mise-action` 을 `install_args` 없이 부르면 `mise.toml` 의 도구를 모두 깐다. 이 작업이 `cargo:cargo-ndk` 를 더하면서 `ci.yml` 의 `ui` 잡과 `release.yml` 의 `macos` 잡이 쓰지 않는 cargo-ndk 를, 그것도 `rustup toolchain install` **앞**에서 `cargo install` 로 빌드하게 됐다(러너의 rustup 이 그 자리에서 1.99.0 을 받아 주느냐에 기댐). D-75 A 의 `java` 도 같은 까닭으로 두 잡에 깔리고 있었다. 두 잡에 `install_args: node pnpm cmake` 를 주었다 — 두 잡이 원래(Android 도구가 들어오기 전) 받던 셋이다. `cmake` 는 두 잡 모두 데스크톱 앱(transcribe-cpp)을 빌드하므로 남겼다. `release.yml` 은 mise-action 스텝의 `with:` 만 더했고 서명 스텝·비밀값의 범위는 건드리지 않았다.

잡마다 mise 가 까는 것:

| 워크플로 · 잡 | `install_args` | 깔리는 것 | rustup 과의 순서 |
| --- | --- | --- | --- |
| `ci.yml` `ffi-bindings` | `java` | JDK | rustup 뒤 |
| `ci.yml` `android` | `java cargo:cargo-ndk` | JDK, cargo-ndk | rustup 뒤(cargo-ndk 는 `cargo install`) |
| `ci.yml` `ui` | `node pnpm cmake` (이번에 더함) | node, pnpm, cmake | 앞(셋 다 cargo 가 필요 없음) |
| `release.yml` `macos` | `node pnpm cmake` (이번에 더함) | node, pnpm, cmake | 앞(같음) |
| `ci.yml` `rust`·`rust-windows`·`rust-linux` | mise-action 없음 | — | — |

`mise.toml` 의 cargo-ndk 주석에 「`cargo install` 로 깔리므로 rustup 이 먼저, CI 는 잡마다 `install_args`」를 적었다. GitHub 러너에서 실제로 도는지는 여전히 CI 몫이다.

### 고칠 것 2 — Kotlin 과 D-72 결정 5

사용자 결정으로 [D-77](../../adr/d-77-kotlin-version-in-gradle-catalog.md)을 새로 썼다(D-72 결정 5 보완). `docs/adr/readme.md` 에 D-77 줄, D-72 상태 칸 「D-73·D-74·D-75·D-77에서 보완」, 머리의 결정 수(77개)와 D-77 한 줄 설명을 맞췄다. android.md(「판」의 플러그인 줄, 「빌드」 표에 Kotlin 줄)·workspace.md(「FFI 바인딩」 줄)·`mise.toml` 주석·`ci.yml` 주석이 D-77 을 가리킨다. 확정 D-72 는 고치지 않았다.

### 사소

1. **`#[unsafe(no_mangle)]` 근거 주석** — 반영. `crates/ffi/src/android.rs` 에 「JNI 맹글링 이름이라 이 함수만 쓰는 심볼, 몸에 unsafe 없음, JNIEnv 수명은 `EnvUnowned`」를 적었다.
2. **`Cargo.lock` 에 verifier 판이 둘일 때** — 반영. `CargoLockVersion` 이 `rustls-platform-verifier-android` 항목이 둘 이상이면 `GradleException`(「appears N times … expected one version」)으로 멈춘다. 구분력: 커밋 뒤 `Cargo.lock` 끝에 같은 이름의 가짜 항목(0.9.9)을 붙이고 `:core-bridge:assembleDebug` → 구성 단계에서 「appears 2 times」로 실패, `git checkout HEAD -- Cargo.lock` 로 복구, `git status` 깨끗.
3. **rustls maven 저장소(GitHub raw 의 `maven-archive` 가지)의 내용이 바뀔 수 있음** — 남은 위험으로 둔다. crate README 가 권하는 받는 길이고 저장소를 그 모듈 하나로 좁혔지만, 이 저장소에는 Gradle 의존 검증(`gradle/verification-metadata.xml`)이 없어 같은 판 번호의 aar 가 바뀌어도 잡지 못한다. 막으려면 Gradle 의존 검증을 프로젝트 전체에 들이는 일이 되므로(모든 AndroidX·플러그인 의존의 해시) 이 작업 범위 밖으로 보았다. 들일 때 그 aar(`org.rustls:rustls-platform-verifier:0.2.0`)의 SHA-256 을 함께 고정한다.
4. **`referencedKeys` 기본값이 Android 기본 설정의 제공자를 Kotlin 에 한 벌 더 둔다** — 위 「실제 ffi 와 맞대 본 결과」 표의 문구를 고쳐 그렇다고 적었다. 어긋나면 `RealFfiTest.realMatchesEveryScenario` 의 「apiKeys lists the referenced keys…」가 실패한다.

### rebase 한 트리에서 다시 돈 검증

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `scripts/check-forbidden-deps.sh` 통과. `scripts/gen-ffi-bindings.sh` 뒤 `crates/ffi/bindings` 변경 없음.
- `cargo test --workspace --no-fail-fast`: **통과 2141·실패 0·무시 57**(`test result:` 줄 89개 합산, exit 0). 리뷰 전보다 늘어난 몫(71개, 줄 5개)은 rebase 로 들어온 main 의 시험이다.
- Gradle 기본 `assembleDebug testDebugUnitTest lintDebug --rerun-tasks`(앞서 결과 XML 을 지움): 성공, **실행 42·통과 30·실패 0·무시 12**(`RealFfiTest` 12).
- `cargo build -p talkloft-ffi --lib` 뒤 `:core-bridge:testDebugUnitTest -Ptalkloft.hostFfiDir=target/debug --rerun-tasks`(XML 지움): 성공, **실행 36·통과 35·실패 0·무시 1**(`BridgeTest` 「`.so` 없는 열기」). `RealFfiTest` 12개 모두 통과.
- `actionlint` 1.7.12 + `shellcheck` 0.11.0(`ci.yml`·`release.yml`): 새 지적 없음(기존 `rust-linux` 잡 `$CRATES` SC2086 정보 셋만).
- NDK 가 없어 Android 대상 빌드(`scripts/build-android-ffi.sh`, Android clippy, opus 교차)는 다시 돌리지 않았다. rebase 로 들어온 main 변경이 ffi 의 Android 빌드에 닿는지는 CI `android` 잡이 본다.

띄운 것: Gradle 데몬(temurin, 이 워크트리), cargo test / 끈 것: Gradle 데몬(`./gradlew --stop`), cargo test 는 끝남.
