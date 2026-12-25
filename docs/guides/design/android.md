# Android 앱 (`apps/android`, D-75)

- 상태: 확정. 받아쓰기 키보드, 앱 화면, 동기화까지 구현돼 있다. 실제 기기 확인(D-75 작업 F, 아래 「릴리스 확인」)은 아직이다.
- 관련 결정: [D-75](../../adr/d-75-android-ime-app.md)(이 앱), [D-72](../../adr/d-72-android-ffi-boundary.md)(ffi 경계·저장소·Keystore·Android 빌드), [FFI](ffi.md)(겉면), [D-70](../../adr/d-70-desktop-ui-languages.md)(화면 언어), [로그](logging.md), [저장소와 크레이트 구조](workspace.md)

Android 앱은 D-72 의 ffi(`libtalkloft_ffi.so`, 생성 Kotlin 바인딩) 위에 올라가는 Kotlin 셸이다. 받아쓰기·프로필 결정·기록은 Rust 가 하고, 이 앱은 OS 만 가진 것(마이크, 입력 칸, Keystore, 카메라, 백그라운드 작업)을 잇는다. 이 문서는 프로젝트의 모양, 빌드, Kotlin 쪽 약속(비밀·로그·매니페스트), 시험과 릴리스 확인을 적는다.

## 자리

```mermaid
flowchart TB
    subgraph app[":app (dev.talkloft.android)"]
        main["MainActivity<br/>런처 · IME 설정 화면"]
        appobj["TalkloftApp<br/>프로세스에 core 하나 · CoreState"]
    end
    subgraph bridge[":core-bridge (dev.talkloft.android.bridge)"]
        facade["Talkloft 인터페이스"]
        real["RealTalkloft"]
        fake["FakeTalkloft"]
        loader["TalkloftLoader → OpenResult"]
        secret["FileSecretStore + KeystoreSecretCipher"]
        host["AndroidHostInfo"]
        log["RingLogSink · LogRing(500) · AppLog"]
    end
    gen["생성 바인딩 dev.talkloft.ffi<br/>crates/ffi/bindings/kotlin (소스로 가져옴)"]
    so["libtalkloft_ffi.so (cargo ndk)<br/>libonnxruntime.so"]
    main --> appobj --> loader --> real --> gen --> so
    loader -. 콜백 .-> secret
    loader -. 콜백 .-> host
    loader -. 콜백 .-> log
    fake -. 시험 · 미리보기 .-> facade
    real --> facade
```

| 자리 | 담는 것 |
| --- | --- |
| `apps/android/` | Gradle 프로젝트 하나(래퍼 커밋). `settings.gradle.kts`, 판 목록 `gradle/libs.versions.toml` |
| `:app` | `TalkloftApp`(Application), `MainActivity`, 매니페스트, 문자열 자원, 받아쓰기 키보드(`ime/`, 아래 「키보드」), 앱 화면(`ui/`, 아래 「화면」), `VadModel`, 라이선스 고지 자산(`assets/notices/`), 동기화(`sync/`, 화면은 `ui/SyncScreen.kt`, 아래 「동기화」) |
| `:core-bridge` | 생성 바인딩을 소스로 쓰고, 그 위의 파사드와 콜백 구현. Android 라이브러리 모듈 |
| `:lint-rules` | Android lint 사용자 규칙 `TalkloftSensitiveLog`(Kotlin JVM 모듈, `:app`·`:core-bridge` 가 `lintChecks` 로 건다, 아래 「`HostInfo`·로그」) |

- **화면·IME 코드는 생성 바인딩의 객체(`TalkloftCore`, 앞으로의 `DictationSession`)를 직접 부르지 않고 `Talkloft` 파사드만 부른다.** 화면 시험이 `.so` 없이 `FakeTalkloft` 로 돌게 하려는 것이다(D-75 「앱 구성」). 레코드(`ProfileView` 등)·`SettingValue`·`TalkloftException` 은 생성 바인딩의 타입을 그대로 쓴다(기록·진단 사본처럼 `SensitiveText` 를 든 레코드는 세션 결과와 같이 파사드 타입 `HistoryEntry`·`HistoryDetail`·`DiagnosticsFile` 로 감싼다 — 작업 D) — 평범한 Kotlin 클래스라 만들 때 네이티브 라이브러리를 읽지 않는다. `SensitiveText` 는 생성자가 Rust 를 부르므로 가짜 파사드 쪽 겉면에 그대로 싣지 못한다. 그래서 세션 겉면은 파사드의 Kotlin 타입으로 감싼다(작업 B): 내용은 `DictatedText`(`expose()`·`charLen()`, 실제는 `SensitiveText` 를 감싸고 가짜는 글자를 든다), 세션은 `Dictation`(`feed`·`finish`·`cancel`·`close`), 결과는 `DictationResult`, 콜백은 `DictationListener`, 시작 요청은 `DictationRequest`(선택 텍스트는 `CharSequence` 로 받아 실제 파사드가 `SensitiveText` 로 감싼다). 셋 다 `toString` 에 내용을 싣지 않는다. 상태 열거형(`DictationStatus`·`SessionState`·`InsertMode`·`InsertResult`·`ProfileChoiceSource`)과 `ProfileChoiceView` 는 생성 바인딩의 것을 그대로 쓴다.
- 파사드 메서드는 ffi 겉면과 일대일이다. ffi 가 겉면을 더하면 `Talkloft`·`RealTalkloft`·`FakeTalkloft` 셋을 함께 고친다.
- `FakeTalkloft` 는 설정 검증 전체를 흉내 내지 않는다(규칙은 Rust 시험이 본다). 대신 화면이 기대는 겉면 계약은 실제 ffi 와 같게 둔다: ffi 가 쓰기 전에 거절하는 칸(기기 `hotkeys`·`logging.content_debug_until`·`history.keep_recent_audio`·`history.keep_audio`, 프로필 `hotkey`·`output` 은 `desktop_only`, `llm.instructions` 는 `content_field`, 그 칸의 아래·조상까지), 없는 용어·치환을 지우면 오류 없이 성공, 같은 패턴의 치환은 제자리에서 바꿈, 없는 프로필은 `no_profile`, 없는 기본 프로필은 `invalid`/`default`, API 키 이름·값의 앞뒤 공백을 떼고 비면 `empty_key_name`·`empty_key`. 그 밖의 거절은 `failNext` 로 넣는다. 세션 쪽(작업 B)은 새 core 의 `startDictation` 이 `no_stt`, `reportInsert` 가 없는 발화에 `false`·ULID 가 아니면 `Internal(utterance_id)`, `chooseProfile` 의 칩 → `match.android_package`(대소문자를 가림, `window_title` 이 있으면 맞지 않음, 꺼진 프로필은 건너뜀) → `default`, `needsLeadingSpace` 의 표(host 규칙의 사본)다. 가짜 세션은 대본대로 돈다(`sttReady`·`nextResult`·`processing`·`startFailure`, 한 번에 하나, D-78 의 상태 바꾸기). 릴레이 쪽(D-74 작업 F)은 연결 URI 읽기·ID 꼴·주소 규칙(`relay_url_problem` 의 사본)과 그 거절 코드, 토큰을 키 저장소에만 둠, 끊기, 연결 확인의 `unknown_relay`·`Auth`(그 밖은 `relayCheck` 대본, 없으면 `Network(connect)`), 전송 표시의 고르기, 통합 처리 릴레이만 있어도 `startDictation` 이 막히지 않음이다. 설정 화면 쪽(작업 D)은 맵 값으로 쓴 제공자를 `deviceSettings` 의 제공자 목록으로 읽기(원격 STT 는 원격 종류만), 원격을 쓰는 경로의 STT 키가 `apiKeys` 에 듦, `sttDisclosure` 의 고르기(종류 → 회사·보존), `checkStt` 의 `not_configured`(그 밖은 `sttCheck` 대본, 없으면 `connect_failed`), 받아쓰기 언어(내장 팩 `ko` 하나, 없는 팩은 `invalid`/`language.primary`), 기록의 거절 코드(`empty_text`·`no_utterance`·`utterance_id`), 프로필 표시 칸이다. 동기화 쪽(작업 E, `FakeSync`)은 대본 서버(`serverRows`·`held`·`devices`·`failWith`)로, 입력 꼴의 거절(`bad_invite`·`bad_link_code`·`bad_recovery_link`·`insecure_http`), `already_connected`·`not_connected`(연결 전 상태는 몫이 빔), 연결 흐름 기다림·겹침·변경 뒤 올릴 것 없음·IME 1분 간격의 `syncOn` `null`, 짧은 암호문구 `recovery`, 기록 몫 처음 꺼짐, 동기화 몫의 쓰기가 올릴 것을 늘림이다. 계약은 `FakeContractTest` 의 시나리오 표(Rust 출처를 함께 적음)가 고정한다.

## 판

| 칸 | 값 | 까닭 |
| --- | --- | --- |
| 패키지·`applicationId` | `dev.talkloft.android` | 데스크톱 `dev.talkloft.desktop`, ffi `dev.talkloft.ffi` 와 같은 줄기(D-75) |
| `minSdk` | 26 | D-72 의 NDK API 수준과 같다. 26 아래로 내리지 않는다 |
| `targetSdk` | 36 | 작업 A 때(2026-11)의 Google Play 요구 판 |
| `compileSdk` | 36.1 (`release(36) { minorApiLevel = 1 }`) | `targetSdk` 와 같은 36. 마이너 판 1 은 이 기기에 깔린 플랫폼(`platforms;android-36.1`)이다 |
| ABI | `arm64-v8a`·`x86_64` (`ndk.abiFilters`) | D-72. 의존 aar 의 다른 ABI 라이브러리(JNA `libjnidispatch.so` 등)도 함께 빠진다 |
| `versionName` | 워크스페이스 `Cargo.toml` 의 `[workspace.package] version` | 데스크톱과 같은 판 줄기(D-75 「배포와 서명」) |
| `versionCode` | `major·1_000_000 + minor·1_000 + patch` | 판에서 계산한다. minor·patch 는 999 까지, 꼬리표(`-rc.1`)가 붙은 판은 빌드가 거절한다 |

- **의존 판은 `compileSdk 36` 이 받는 것으로 고른다.** 2026-11 의 최신 AndroidX(`core` 1.19, Compose 1.12 = BOM 2026.09 이후)는 `compileSdk 37` 을 요구한다. `compileSdk` 를 올리는 일은 `targetSdk` 와 따로 할 수 있지만 D-75 가 「`compileSdk` 도 같다」로 정했으므로, `core-ktx` 1.18.0·Compose BOM 2026.06.01(Compose 1.11)로 둔다. 다음에 `targetSdk` 를 올릴 때 함께 올린다.
- 판은 `gradle/libs.versions.toml` 한 곳에서 고정한다(구현 안내 규칙 16 의 Gradle 몫). 올릴 때는 나온 지 2주가 지난 판을 고른다.
- 플러그인: AGP 9.5.1(Kotlin 은 AGP 에 들어 있는 것을 쓰고 `org.jetbrains.kotlin.android` 를 걸지 않는다), Compose 컴파일러 플러그인 Kotlin 2.4.21(Kotlin 판의 정본은 이 판 목록이고 `mise.toml` 에는 두지 않는다, [D-77](../../adr/d-77-kotlin-version-in-gradle-catalog.md)), Gradle 9.8.2(래퍼, 배포본 SHA-256 고정).

## 빌드

| 도구 | 판 고정 | 자리 |
| --- | --- | --- |
| JDK | `temurin-21.0.12.1+1.0.LTS` | `mise.toml` (`java`) |
| Kotlin | 2.4.21 | `gradle/libs.versions.toml` (`kotlin`). `mise.toml` 에 두지 않는다(D-77) |
| Gradle | 9.8.2 | `gradle/wrapper/gradle-wrapper.properties` (SHA-256) |
| Android SDK | `platforms;android-36.1`, `build-tools` 는 AGP 기본 | `sdkmanager` 판 번호. 개발 기기와 CI 이미지의 SDK 를 쓴다 (`ANDROID_HOME` 또는 `local.properties` 의 `sdk.dir`). 새 워크트리에는 `local.properties` 가 없으므로 `ANDROID_HOME` 을 주거나 `sdk.dir` 을 쓴다(macOS 기본 `~/Library/Android/sdk`). 둘 다 없으면 Gradle 이 `SDK location not found` 로 끝나 시험이 하나도 돌지 않는다 |
| NDK | `ndk;28.2.13676358` (r28c) | `gradle/libs.versions.toml` 의 `ndk` 하나. AGP 의 `ndkVersion`(`:app`·`:core-bridge`)과 CI 의 `sdkmanager` 줄이 이 값을 읽는다 |
| `cargo-ndk` | 4.1.2 | `mise.toml` (`cargo:cargo-ndk`) |
| Rust Android 대상 | `aarch64-linux-android`·`x86_64-linux-android` | `rust-toolchain.toml` 의 `targets` |

- **NDK 를 r28c 로 고른 까닭:** AGP 9.5.1 이 기본으로 쓰는 NDK 와 같아(`SdkConstants.NDK_DEFAULT_VERSION`) AGP 의 strip 과 cargo ndk 의 링커가 한 판이고, 16 KB 메모리 페이지 정렬이 기본인 판(r28 부터)이다 — 2025-11 부터 Play 가 `targetSdk` 35 이상 앱의 네이티브 라이브러리에 요구한다. 2026-11 의 최신 r30 은 나온 지 2주가 지났는지 확인하지 못해 고르지 않았다. 올릴 때는 `ndk` 한 줄을 바꾸고 CI 가 새 판을 받는지 본다.
- **NDK 를 개발 기기에 까는 법:** Android Studio 의 SDK Manager 나 `sdkmanager "ndk;28.2.13676358"`. SDK 밖에 둔 NDK 는 `ANDROID_NDK_HOME` 으로 가리킨다(아래 `cargoNdk` 작업이 본다). Rust 대상은 `rustup` 이 `rust-toolchain.toml` 을 읽고 깔고, `cargo-ndk` 는 `mise install` 이 깐다.

명령(저장소 루트에서 `cd apps/android`):

```sh
./gradlew assembleDebug testDebugUnitTest lintDebug
```

**Rust ffi 이어 붙이기.** `:core-bridge` 는 Gradle 속성 `talkloft.rust` 가 참일 때만 변형마다 `cargoNdk<Variant>` 작업을 등록하고, 그 출력 폴더(`core-bridge/build/rustJniLibs/<variant>/<abi>/`)를 변형의 `jniLibs` 로 더한다. 작업은 저장소 루트에서 `cargo ndk -t arm64-v8a -t x86_64 --platform 26 -o <출력> build -p talkloft-ffi`(릴리스 변형이면 `--release`)를 부른다. cargo 가 스스로 증분 빌드하므로 Rust 소스를 Gradle 입력으로 적지 않고 늘 돈다.

- **도구가 없으면 작업이 까닭을 말하며 실패한다.** NDK 는 AGP 가 아는 자리(`androidComponents.sdkComponents.ndkDirectory`, 곧 SDK 의 `ndk;<판>` 또는 `ndkVersion`)를 먼저, 없으면 환경 변수 `ANDROID_NDK_HOME` 을 보고, 찾은 자리를 `cargo ndk` 에 `ANDROID_NDK_HOME` 으로 넘긴다. 둘 다 없으면 「NDK 를 찾지 못했다」, `cargo ndk --version` 이 실패하면 「cargo-ndk 가 없다」로 끝난다. 둘 다 이 작업이 실행될 때만 보므로 `talkloft.rust` 가 꺼진 빌드나 NDK 가 없는 기기의 구성은 실패하지 않는다.
- **기본은 끔이다**(`gradle.properties` 의 `talkloft.rust=false`). NDK·`cargo-ndk` 가 없는 기기에서도 화면·시험을 빌드할 수 있게 하려는 것이다. 기기에 올릴 빌드와 CI 는 `-Ptalkloft.rust=true` 로 켠다. 꺼진 APK 에는 `libtalkloft_ffi.so` 가 없고, 앱은 core 를 열 때 「core 없음」(`no_native_library`)을 보인다.
- **strip:** APK 에 들어가는 `.so` 는 AGP 가 패키징할 때 `ndkVersion` 의 NDK 로 strip 한다(디버그 변형도). 그 NDK 가 SDK 에 없으면 「Unable to strip」 경고를 내고 그대로 넣는다 — 디버그 `.so` 는 디버그 정보 때문에 ABI 마다 170 MB 쯤이다(2026-11-26, 작업 E 측정).
- **ONNX Runtime:** ffi 가 Silero VAD(`vad-rs` → `ort`)를 들이므로 두 ABI 모두 ONNX Runtime 1.24.2 공식 배포본의 `libonnxruntime.so` 에 동적으로 링크하고 APK 에 함께 넣는다(D-72 작업 C, [FFI](ffi.md) 「ONNX Runtime」). `ort` 의 미리 빌드본은 `x86_64-linux-android` 가 없어 그대로는 x86_64 빌드가 `ort-sys` 에서 실패한다. `scripts/fetch-onnxruntime-android.sh` 가 판·sha256(`scripts/onnxruntime-android.env` 한 곳, 빌드 스크립트·Gradle 도 그것을 읽는다)을 고정해 `target/onnxruntime-android/<판>/<abi>/` 에 받는다. Gradle 작업은 `-Ptalkloft.onnxruntimeDir=<폴더>`(기본은 그 자리)의 `.so` 로 ABI 마다 `cargo ndk` 를 따로 부르고(`ORT_LIB_LOCATION`·`ORT_PREFER_DYNAMIC_LINK=1`, 대상 하나에 하나), 같은 출력에 `.so` 를 복사한다. 그 폴더에 두 ABI 가운데 하나라도 `.so` 가 없으면 빠진 파일을 말하고 스크립트를 돌리라며 실패한다. `-Ptalkloft.onnxruntimeDir`·`ORT_ANDROID_DIR`(빌드 스크립트, 상대 경로는 저장소 루트 기준)로 준 폴더는 sha256 을 보지 않는다 — 직접 빌드한 ONNX Runtime 처럼 고정 sha256 과 다른 것을 쓰려는 덮어쓰기 자리라서다. 기본 자리는 fetch 가 AAR 의 sha256 을 확인하고 꺼낸 것이고, CI 는 기본 자리만 쓴다. 고지는 아래 「릴리스 확인」.
- **릴리스 `.so` 와 크기:** `scripts/build-android-ffi.sh`(`ANDROID_NDK_HOME` 필요)가 `cargo ndk … build -p talkloft-ffi --release` 로 두 ABI 를 빌드해 `target/android-jniLibs/<abi>/` 에 두고, AGP 와 같은 `llvm-strip --strip-unneeded` 로 strip 한 크기를 적는다(`cargo-ndk` 4 는 스스로 strip 하지 않는다). 동적 심볼(uniffi 함수, JNI 진입점)은 남는다. 크기 목표는 두지 않는다(D-72). 잰 값(2026-11-26): `libtalkloft_ffi.so` arm64-v8a 18.1 MiB → **12.3 MiB**, x86_64 19.1 MiB → **14.5 MiB**, 그 옆의 `libonnxruntime.so`(배포본 그대로) arm64-v8a **24.6 MiB**, x86_64 **29.8 MiB**. `libtalkloft_ffi.so` 의 큰 몫은 aws-lc(reqwest 의 rustls 암호 백엔드)·SQLite·tokio 다 — 줄일 일이 생기면 그때 크레이트별로 잰다. 스크립트는 ONNX Runtime 을 받아 ABI 마다 빌드하고 그 크기도 표에 적는다. 두 `.so` 모두 `LOAD` 정렬 `0x4000`(16 KB 페이지)이고, `libtalkloft_ffi.so` 의 `NEEDED` 는 `libonnxruntime.so` 와 시스템 라이브러리뿐이다(`libc++_shared` 없음).

**Silero VAD 모델(APK 자산).** 받아쓰기 세션의 조각 나누기는 Silero 다(Android 기본 `vad.backend: silero`, D-72). 모델은 저장소에 커밋하지 않는다(models.md). `-Ptalkloft.rust=true` 일 때만 `:app` 의 `sileroAsset<Variant>` 작업이 `scripts/fetch-silero-vad.sh --dest target/silero/silero_vad_v4.onnx` 로 받은 파일(`-Ptalkloft.sileroModel=<경로>` 로 바꿈, 저장소 루트 기준)의 sha256 을 그 스크립트의 `SILERO_SHA256` 줄과 맞춰 보고 자산 `silero_vad_v4.onnx` 로 넣는다. 파일이 없거나 sha256 이 다르면 까닭을 말하며 실패한다. 앱은 core 를 연 뒤 한 번 자산을 `noBackupFilesDir/talkloft/models/` 에 풀고(같은 크기 1,807,522 바이트면 그대로) `setVadModel(path)` 로 알린다(`VadModel`). 꺼진 빌드에는 모델도 core 라이브러리도 없다.

**CI `android` 잡(Ubuntu).** `rustup toolchain install`(Android 대상 포함) → `mise` 로 JDK·`cargo-ndk` → `sdkmanager` 로 위 NDK → Android 대상 clippy(`cargo ndk -t arm64-v8a clippy -p talkloft-ffi`, `#[cfg(target_os = "android")]` 코드는 호스트 clippy 가 보지 못한다) → `scripts/build-android-ffi.sh`(크기를 잡 요약에) → `talkloft-opus` 의 Android 두 대상 교차 빌드(D-74 작업 B, ffi 가 아직 의존하지 않아 따로) → Silero 모델 받기(`scripts/fetch-silero-vad.sh --dest target/silero/silero_vad_v4.onnx`) → `./gradlew -Ptalkloft.rust=true assembleDebug testDebugUnitTest lintDebug :lint-rules:test` → 디버그 APK 와 릴리스 `.so` 를 산출물로 올린다.

**릴리스 서명.** 환경 변수 `TALKLOFT_ANDROID_KEYSTORE`(`.jks` 경로)·`TALKLOFT_ANDROID_KEYSTORE_PASSWORD`·`TALKLOFT_ANDROID_KEY_ALIAS`·`TALKLOFT_ANDROID_KEY_PASSWORD` 가 있으면 `assembleRelease` 가 그 키로 서명한다. 없으면 서명하지 않은 릴리스가 나온다. 키 저장소는 저장소 밖에 두고(`apps/android/.gitignore` 가 `*.jks`·`*.keystore` 를 막는다), **키를 잃으면 같은 패키지로 업데이트할 수 없다** — Android 는 서명 키가 앱의 정체다(D-75 「배포와 서명」). 릴리스 빌드는 R8 줄이기를 끈다: 생성 바인딩이 JNA 로 이름을 찾아 부르므로 켜려면 보존 규칙과 기기 확인이 함께 필요하다.

## ffi 바인딩

- `:core-bridge` 의 `main` 소스에 `crates/ffi/bindings/kotlin` 을 그대로 더한다(복사하지 않는다). 바인딩을 다시 만드는 것은 `scripts/gen-ffi-bindings.sh` 이고 이 모듈은 고치지 않는다.
- 바인딩이 부르는 JNA 는 aar(`net.java.dev.jna:jna:<판>@aar`, `libjnidispatch.so` 포함), 비동기는 `kotlinx-coroutines-android` 다. JNA 는 `libtalkloft_ffi.so` 를 이름(`talkloft_ffi`)으로 찾는다. 단위 시험에는 같은 판의 jar 도 둔다 — aar 에는 Android 용 `libjnidispatch` 만 있어 macOS·Linux JVM 에서 JNA 가 뜨지 않는다(아래 「시험」의 실제 ffi 시험).
- **minSdk 26 에서 깨지던 호출(B2 에서 고침):** uniffi 0.33 의 기본 생성물은 객체 핸들을 복제할 때 `java.lang.ref.Reference.reachabilityFence`(API 28)를 불렀고, D8 이 바꾸지 않아 API 26·27 기기에서 `NoSuchMethodError` 가 날 자리였다. D-72 B2 가 `crates/ffi/uniffi.toml` 에 `java_8_compatible = true` 를 두어 생성물이 펜스 대신 `@Volatile` 칸을 뒤집는다. 같은 설정으로 `java.lang.ref.Cleaner`(API 33) 갈래도 빠져 늘 JNA cleaner 를 쓴다. 그래서 이 앱에 lint 예외(`lint.xml`)가 없다 — 바인딩을 다시 만들어 `NewApi` 가 다시 나오면 예외로 덮지 말고 생성 설정을 본다.
- `android = true`(SystemCleaner)는 생성물에 `android.os.Build`·`androidx.annotation` 을 들여 JVM 호스트 시험(D-72 작업 E)에서 돌지 않으므로 쓰지 않는다.

## 비밀 저장 (`SecretStore`)

D-72 「저장소」의 Kotlin 구현이다. 두 조각으로 나눈다 — Keystore 를 쓰는 암호 조각과, JVM 에서 시험하는 파일 조각.

- **`KeystoreSecretCipher`:** Android Keystore 의 AES-256-GCM 키 하나(별칭 `talkloft-secrets`, 사용자 인증 요구 없음, API 28 이상에서 StrongBox 가 있으면 StrongBox, 없으면 TEE. StrongBox 로 만들다 `StrongBoxUnavailableException` 이나 `ProviderException`(StrongBox 가 있다면서 만들기에 실패하는 기기)이 나면 TEE 로 다시 만든다). 감싼 꼴은 `[IV 길이 1바이트][IV][암호문+태그]` 이고 IV 는 Keystore 가 고른다. 풀 때는 키를 새로 만들지 않는다 — 키가 사라졌으면(앱 데이터 지움, 제조사 결함) 「읽지 못함」이 맞다.
- **`FileSecretStore`:** 비밀 하나를 `noBackupFilesDir/talkloft/secrets/<이름의 UTF-8 16진수>.secret` 파일 하나로 둔다. 파일 꼴은 `[판 1바이트 = 1][cipher 결과]` 이고, AAD 로 `talkloft-secret:v1:<이름>` 을 함께 인증한다 — 한 이름의 파일을 다른 이름 자리로 옮기면 풀리지 않는다. 쓰기는 같은 폴더의 임시 파일에 쓰고 원자적으로 이름을 바꾼다.
- 약속은 ffi 콜백 그대로다: 없으면 `null`, 지웠으면 `true`·없었으면 `false`, 실패는 `SecretStoreException.Failed(reason)`. **`reason` 은 단계와 예외 클래스 이름뿐이다**(`decrypt_failed: AEADBadTagException`, `unknown_format`, `mkdir_failed`) — 예외 메시지는 값이나 경로를 담을 수 있어 넣지 않는다. 그 밖의 예외는 콜백 밖으로 나가지 않는다.
- 꺼낸 평문 바이트 배열은 쓴 뒤 0 으로 지운다. Kotlin `String` 은 지울 수 없으므로 그 이상은 약속하지 않는다(데스크톱 키체인과 같은 수준, D-72).

## `HostInfo`·로그

- **`AndroidHostInfo`:** 기기 이름은 사람이 설정에서 정한 이름(`Settings.Global.DEVICE_NAME`)이 먼저, 없으면 `Build.MODEL`, 둘 다 없으면 `Android`. 플랫폼 이름은 `android`. 오류 타입이 없는 콜백이라 예외를 던지지 않는다.
- **`RingLogSink`:** ffi 의 `LogSink`. 한 줄을 메모리 고리 버퍼 `LogRing`(500줄, 가득 차면 가장 오래된 줄을 버림)과 logcat(태그 `talkloft`, 줄 앞에 Rust 대상)에 쓴다. 버퍼에 먼저 넣으므로 logcat 이 실패해도 진단 정보는 그 줄을 갖는다. 실패는 `LogSinkException.Failed` 만 던진다(ffi 는 그 줄을 버린다).
- **`AppLog`:** Kotlin 앱 코드의 로그 출구. 같은 버퍼·logcat 으로 가고 `maxLevel` 보다 자세한 줄을 버린다. 로그 실패를 다시 로그로 내지 않는다.
- 단계는 릴리스 `INFO`, 디버그 빌드 `DEBUG` 다(D-72 는 릴리스 기본만 정했다). 로그 출구는 프로세스에 한 번 걸고(`TalkloftLoader` 가 기억한다), 두 번째의 `log_sink_installed` 는 이미 걸린 것으로 본다.
- **로그에 넣지 않는 것:** `SensitiveText.expose()`·`DictatedText.expose()` 결과, API 키, QR 글자, 설치된 앱 목록(D-75 「로그」).
- **lint 규칙 `TalkloftSensitiveLog`(오류, `:lint-rules`):** `expose()`(`SensitiveText`·`SensitiveTextInterface`·`DictatedText` 의 것) 호출에서 바깥으로 올라가며 ① 로그 호출(`android.util.Log`, `AppLog`, `RingLogSink`, `LogWriter`, `println`), ② 예외 만들기(`Throwable` 을 잇는 클래스의 생성자, `error`·`require`·`check`·`requireNotNull`·`checkNotNull`·`TODO` — `require(x) { … }` 의 지연 메시지 람다 포함), ③ 문자열 만들기(문자열 틀 — 마디 하나짜리 `"${t.expose()}"` 도 —, 문자열 잇기 `+`, `String.plus`, `StringBuilder`·`Appendable` 의 `append`·`appendLine`·`insert`, `String.format`·`"…".format(…)`)를 만나면 막는다. 올라가기는 함수·클래스 경계에서, 람다는 그 람다를 받는 호출이 위 목록이 아니면 멈춘다. **보지 않는 것:** 꺼낸 값을 변수에 담은 뒤 그 변수를 로그·예외·문자열에 넣는 것, 컬렉션 같은 일반 함수 인자를 거쳐 문자열이 되는 것(`listOf(t.expose()).joinToString()`), 함수 값(`(String) -> Unit`, 예: `KeyboardController` 의 `log`)으로 받은 로그 출구. 그 셋은 리뷰가 본다(규칙 시험 `testDocumentedBlindSpotsAreNotFlagged` 가 이 범위를 고정한다). 넣는 자리(`commitText`)는 꺼낸 값을 변수로 받거나 그대로 인자로 넘긴다 — 둘 다 막지 않는다. lint 판은 AGP 판 + 23.0.0(9.5.1 → 32.5.1)이고 AGP 를 올릴 때 `libs.versions.toml` 의 `lint` 를 함께 올린다.
- 진단 정보 내보내기(작업 D)는 `TalkloftApp.logRing.snapshot()` 을 싣는다. 파일 로그는 없다(D-72).

## core 열기

- `TalkloftApp.onCreate` 가 프로세스에 한 번 `TalkloftLoader.open` 을 백그라운드 코루틴에서 부르고 결과를 `CoreState`(`Opening`·`Ready`·`Unavailable(code)`·`Failed(kind, code)`)로 낸다. IME·화면·WorkManager 가 같은 상태를 본다(D-72 「앱 프로세스에 하나」).
- 순서: 로그 출구 걸기 → **네이티브 준비 `prepareNative`**(앱은 `PlatformTls.init(context)`, 아래) → 데이터 폴더 → `openCore`.
- `OpenResult.Unavailable` 의 코드: `no_native_library`(`.so` 가 없어 `LinkageError`), `ffi_mismatch`(생성 바인딩과 `.so` 의 계약 판·체크섬 검사 실패), `platform_tls`(TLS 검증기 초기화가 `RuntimeException` 으로 실패 — `openCore` 를 부르지 않는다). `Failed` 는 `TalkloftException` 의 갈래(`config`·`storage`·`network`·`auth`·`not_ready`·`sync`·`cancelled`·`internal`)와 코드다. `Auth` 의 참조(`keychain:<이름>`)는 코드 자리에 싣지 않는다.
- 데이터 폴더는 `noBackupFilesDir/talkloft/data/` 이고, 없으면 만든다(만들지 못하면 `storage`/`data_dir`).

### TLS 검증기 (`PlatformTls`)

Rust 의 reqwest 는 rustls 와 `rustls-platform-verifier` 로 서버 인증서를 검증하고, 그 검증기는 Android 에서 JVM 의 `Context`·클래스 로더를 거쳐 Kotlin 구성 요소를 부른다(D-72 「확인할 것」, ffi.md 「Android TLS 초기화」).

- **Kotlin 구성 요소:** `org.rustls:rustls-platform-verifier` aar(`CertificateVerifier` 등). Maven Central 에 없고 rustls 저장소의 `maven-archive` 가지에만 있어 `settings.gradle.kts` 에 그 저장소를 그 모듈 하나로 좁혀(`includeModule`) 더했다. 판은 손으로 고정하지 않고 `:core-bridge` 가 `Cargo.lock` 의 `rustls-platform-verifier-android` 판을 읽어 `strictly` 로 건다 — Rust 쪽과 판이 다르면 Rust 가 JNI 로 찾는 클래스·메서드가 어긋난다(crate README 「Gradle Setup」).
- **초기화:** `PlatformTls.init(context)` 가 `System.loadLibrary("talkloft_ffi")` 뒤 JNI 함수 `nativeInit(applicationContext)` 을 한 번 부른다. UniFFI 는 `Context` 를 나르지 못해 이것만 생성 바인딩 밖의 JNI 다. 초기화 없이 `openCore` 를 부르면 Rust 가 `Internal("tls_not_initialized")` 로 거절한다(첫 HTTPS 요청 가운데 검증기 안에서 패닉하는 대신).
- **R8:** 릴리스는 R8 을 끄지만, 켤 때를 위해 `core-bridge/consumer-rules.pro` 가 `org.rustls.platformverifier.**` 와 `PlatformTls` 의 네이티브 메서드를 남긴다 — Rust 가 JNI 로 이름을 찾으므로 R8 이 보지 못한다.
- **믿는 CA:** 검증기는 Android 의 기본 `TrustManager` 를 쓰므로 이 앱의 네트워크 보안 설정을 따른다. 이 앱은 설정을 두지 않으므로(`targetSdk` 24 이상의 기본값) **시스템 CA 만** 믿고, 사용자가 깐 CA 는 믿지 않는다(D-75 사용자 결정 8). 그래서 사설 CA 로 연 셀프 호스팅 서버(동기화·릴레이)는 Android 에서 인증서 오류로 연결되지 않는다 — 안내는 「공인 인증서(Let's Encrypt 등)를 쓰는 주소로 열어 주세요」다. 화면 문구와 오류 코드 연결은 연결 화면을 만드는 D-75 작업 D 가 정한다.

## 키보드 (작업 B)

받아쓰기 전용 키보드(D-75 사용자 결정 1)다. 원본은 D-75 「키보드 모양」·「녹음 흐름」·「입력」·「개인정보」이고, 여기에는 Kotlin 쪽 모양과 구현에서 정한 값을 적는다.

```mermaid
flowchart LR
    svc["TalkloftInputMethodService<br/>뷰 트리 소유자 셋"] --> view["KeyboardScreen (Compose)"]
    svc --> ctl["KeyboardController<br/>상태 기계 · 입력"]
    view --> ctl
    ctl --> cap["AudioCapture<br/>AudioRecordCapture"]
    ctl --> tgt["InputTarget<br/>ConnectionTarget(InputConnection)"]
    ctl --> facade["Talkloft 파사드<br/>startDictation · chooseProfile · needsLeadingSpace · reportInsert · reportPreview"]
    cap -. "PCM (녹음 스레드)" .-> facade
```

| 자리 | 하는 일 |
| --- | --- |
| `TalkloftInputMethodService` | IME 서비스. Activity 밖에서 Compose 를 돌리려고 `LifecycleOwner`·`SavedStateRegistryOwner`·`ViewModelStoreOwner` 를 직접 구현하고, `onCreateInputView` 마다 창의 뿌리 뷰와 `ComposeView` 에 붙인다. 수명은 `onCreate` 에서 `RESUMED`, `onDestroy` 에서 `ON_DESTROY`. `onStartInputView` → 컨트롤러에 칸, `onFinishInputView` → 내려감. 선택 끝(위치만)을 `EditorInfo.initialSelEnd`·`onUpdateSelection` 으로 따라간다. 포그라운드 서비스를 두지 않는다 |
| `KeyboardController` | 상태 기계와 입력. 메인 스레드에서만 돈다. 세션 콜백은 코루틴 범위로 옮겨 온다. 시각(`now`)·마이크·입력 칸·권한을 주입받아 JVM 에서 시험한다 |
| `KeyboardScreen` | 위 줄(프로필 칩 · 「기록하지 않음」), 알림 줄(알림, 「입력하지 못한 받아쓰기」, 또는 대기 화면의 까닭), 마이크 단추(음량 고리)와 상태 · 지난 시간(띠가 열리면 그 자리에 미리보기 띠), 아래 줄(키보드 바꾸기 · 띄어쓰기 · 지우기(길게 누르면 0.4초 뒤 60 ms 마다 반복) · 엔터 · 녹음 중에만 취소). 엔터는 띠가 열린 동안 띠의 「입력」다([D-85](../../adr/d-85-android-enter-inserts-while-strip-open.md)). 높이 260 dp, 키 높이 44 dp. **마이크 모양:** 상태마다 그림과 색 역할이 다르다 — 준비는 마이크(`primary`), 녹음 중은 둥근 네모(`tertiary`, 누르면 멈춤), 처리 중은 점 셋(`secondaryContainer`), 받아쓸 수 없음(비밀번호 칸, 대기 화면의 까닭)은 사선 그은 흐린 마이크(`surfaceVariant`). 그림은 Canvas 로 한 색만 쓴다(이모지는 색을 바꿀 수 없다). 마이크 원은 76 dp 이고 원 전체가 단추다. 음량 고리는 원 **안쪽 가장자리**에 녹음 중 바탕(`tertiary`)과 대비되는 색 역할(`onTertiary`, 기본 밝은 색에서 대비 6.5:1)로 그리고, 소리가 없어도 가장 얇은 고리(3 dp)를 남긴다(가장 두꺼울 때 8 dp). 원 안에 그리므로 알림 줄·상태 글과 겹치지 않고, 가장 두꺼울 때도 안쪽 지름 60 dp 가 가운데 그림(32 dp)보다 양쪽 14 dp 씩 넓다. 고리는 녹음 중에만 있어 흐린 바탕(받아쓸 수 없음)에는 그려지지 않는다. 상태 글은 원 아래 2 dp 에 둔다. **남은 것:** 패널 260 dp 안에서 원 76 dp 는 상태 글 자리를 넉넉히 남기지 않는다 — 알림 줄이 단추 있는 줄이면 마이크 자리가 94 dp 라 상태 글 한 줄(20 dp)이 16 dp 만 남아 아래가 잘리고, 알림이 없을 때도 두 줄로 접히는 대기 안내는 한 줄만 보인다. 색은 테마의 색 역할로만 쓴다. 테마는 앱과 키보드가 함께 쓰는 `TalkloftTheme`(`ui/Theme.kt`, [D-90](../../adr/d-90-logo-accent-color.md))이고 대비는 `ThemeTest` 가 잰다. **접근성:** 마이크와 아래 줄 키는 버튼 역할·이름(기호 대신 「삭제」·「엔터」 등, 띠가 열린 동안 엔터는 「입력」)·클릭 동작을 갖는다. 손가락 동작은 `pointerInput` 그대로(hybrid 판정, 지우기 반복)이고 화면 읽기의 클릭은 따로 잇는다 — 마이크의 클릭은 짧은 탭(`KeyboardController.micClick`, 이름 「받아쓰기 시작」·「받아쓰기 끝내기」), 지우기의 클릭은 한 글자. 비밀번호 칸의 마이크는 꺼진 단추. 마이크의 녹음·처리·받아쓸 수 없음은 상태 설명(「녹음하는 중」·「처리하는 중」·「받아쓸 수 없음」)으로도 준다. 시맨틱과 손가락이 닿는 자리는 보이는 키 전체다(글자 둘레 여백보다 앞에 둔다). 상태 글은 정중한 라이브 영역이고 이름에서 지난 시간을 뺀다(매초 읽히지 않게, 쉬는 때 안내는 라이브 영역 밖). 알림 줄의 알림도 정중한 라이브 영역 |
| `FieldInfo` | `EditorInfo` 의 판정: 비밀번호 칸(`TYPE_CLASS_TEXT` + `PASSWORD`·`VISIBLE_PASSWORD`·`WEB_PASSWORD`, `TYPE_CLASS_NUMBER` + `NUMBER_VARIATION_PASSWORD`), 시크릿 칸(`IME_FLAG_NO_PERSONALIZED_LEARNING`), 엔터 동작(`IME_FLAG_NO_ENTER_ACTION` 이나 동작 `NONE`·`UNSPECIFIED` 면 줄바꿈 키, 아니면 `performEditorAction`), 같은 칸(`packageName` + `fieldId`) |
| `AudioRecordCapture` | 소스 `VOICE_RECOGNITION`, 모노 PCM16, 16 kHz 가 되면 그것 아니면 48·44.1 kHz. 40 ms 덩이를 녹음 스레드에서 `feed` 로 넘기고 버퍼를 다시 쓴다. 파일·로그에 남기지 않는다 |

- **hybrid 기준은 0.5초(경계 포함)**다. D-75 는 「0.4초 넘게(데스크톱 값을 확인해 같게)」라고 적었고, 데스크톱 hybrid 는 0.5초다(hotkeys-profiles.md, `crates/platform` 의 `hybrid_hold_boundary_is_half_a_second`). 핸즈프리 녹음 중의 누름은 끝이다. 세션이 열리기 전에 떼면 열린 뒤 그 누름 시간으로 판정한다.
- **시작할 때 막는 것**(알림 줄 한 줄): 비밀번호 칸(마이크 단추도 끈다), 마이크 권한 없음(「앱 열기」), core 가 아직 없음, `NotReady` 의 `no_stt`(「앱 열기」)·`no_local_stt`·`vad_failed`·`busy`, 처리 중의 누름(`busy`), 마이크를 열지 못함(세션을 취소한다).
- **대기 화면에 보이는 것(받아쓸 수 없는 까닭):** 누르기 전에 알 수 있는 까닭은 칸이 열린 때부터 알림 줄에 보이고 마이크가 흐리다(`KeyboardUi.unready`) — 끝까지 말한 뒤에야 알면 오디오를 보관하지 않으므로 다시 말해야 한다. 까닭은 마이크 권한 없음(「앱 열기」), STT 없음(그 프로필의 `PipelineDisclosure`·`SttDisclosure` 가 둘 다 없음, 「앱 열기」, 프로필이 `local` 이면 `no_local_stt` 문구), 연결 없음(기본 네트워크가 아예 없고 목적지가 이 기기의 서버(루프백)가 아님, 「설정 열기」 → 시스템 네트워크 설정). **이것만으로는 누름을 막지 않는다** — 누르면 시작이 위 목록대로 판정하므로 이 판정이 틀려도 받아쓰기를 잃지 않는다. 연결 없음은 위 막는 목록에 없으므로 경고일 뿐이다(누르면 받아쓴다). 망은 있는데 인터넷이 안 되는 경우(사설망 서버, 캡티브 포털)와 판정할 수 없는 경우(core 없음, 읽기 실패, 연결 상태를 모름)는 까닭을 내지 않는다. 다시 셈하는 때는 칸이 열릴 때(권한을 주고 돌아옴 포함), 받아쓰기가 끝날 때, 기본 네트워크가 바뀔 때(`registerDefaultNetworkCallback`, 권한은 이미 있는 `ACCESS_NETWORK_STATE`)다. 「입력하지 못한 받아쓰기」 줄이 있으면 그 줄이 먼저 보이고 까닭은 흐린 마이크로만 남는다. 연결 없음에서 막는 쪽(회색으로 막고 녹음하지 않기)은 결정 문서 없이는 하지 않는다(D-75 「녹음 흐름」의 막는 목록을 늘리는 일이다).
- **넣기:** 선택이 있으면 커서를 선택 끝으로 접고(`setSelection(end, end)`, 끝은 `getExtractedText` 로 읽고 주지 않는 앱은 서비스가 따라간 선택 끝) → 커서 앞 한 글자(`getTextBeforeCursor(1)`)와 결과로 `needsLeadingSpace` → `commitText(text, 1)` → `pressEnter` 면 엔터 동작 한 번. 선택 끝을 알 수 없어 접지 못하면 넣지 않는다(`commitText` 가 사람이 고른 글을 지운다) — `commitText` 실패와 같이 다룬다. 넣으면 `reportInsert(INSERTED)`, `commitText` 가 거짓이면 `FAILED` 와 알림 「입력 칸에 넣지 못했어요」·「입력」.
- **처리 중 키보드가 내려가거나 연결이 바뀌면** 넣지 않고 `reportInsert(FAILED)`(D-78 결정 6). 결과가 오기 전에 같은 칸·같은 연결로 다시 올라와도 자동으로 넣지 않는다 — 내려간 순간 그 발화에 「내려감」을 표시하고, `FAILED` 는 결과가 온 때 보낸다(기록 행이 처리가 끝나야 생긴다). 그 칸에서는 줄이 바로 보여 「입력」을 누를 수 있다. 같은 칸인지는 `FieldKey`, 같은 연결인지는 `ConnectionTarget` 이 감싼 `InputConnection` 의 동일성으로 본다. 넣지 못한 받아쓰기는 **메모리에만** 든다(내용을 디스크에 쓰지 않는다 — 프로세스가 죽으면 사라지고 기록에만 남는다). 다음에 키보드를 열 때 한 번 보이고, 같은 칸이면 「입력」(→ `INSERTED`, `insert_failed` 가 `inserted` 가 된다), 다른 칸이면 「기록에서 보기」(앱의 기록 화면을 연다)와 「닫기」. 보인 뒤 다시 열면 치운다.
- **프로필 칩:** 녹음 전에 `chooseProfile(packageName, 칩)` 으로 보인다(칩이 아니면 「앱에 맞춤」). 메뉴는 「앱에 맞춰 고르기」와 켜진 프로필. 칩으로 고른 것은 그 입력 칸(`FieldKey`)에서만, 프로세스가 사는 동안만 쓴다.
- **녹음 스레드의 `feed` 예외**는 모두 잡아 로그 한 줄로 끝낸다 — 멈춘 뒤 늦게 온 덩이가 닫힌 세션에 닿으면 uniffi 가 `TalkloftException` 이 아닌 예외를 던지고, 녹음 스레드에서 빠져나가면 앱이 죽는다. `onStartInputView` 에 연결이 없으면 내려간 것으로 본다(앞 칸을 들고 있지 않게).
- **알려진 한계:** 「입력하지 못한 받아쓰기」 줄이 보이는 중에 앱이 `restartInput` 을 하면(`onStartInputView(restarting=true)`) 「한 번 보였다」로 세어 다음에 치운다. `getTextBeforeCursor(1)` 은 UTF-16 한 단위라 커서 앞이 이모지면 짝 없는 대리 문자가 와 공백을 붙이지 않는다(붙이지 않는 쪽으로만 틀린다).
- **미리보기 띠(작업 C, D-75 사용자 결정 3):** 띠를 열지는 Rust 가 정한다 — 결과에 `preview`(ffi `PreviewDraft`)가 실려 오면 연다. `output.mode: preview` 면 연다(데스크톱 `talkloft_core::preview::output_mode` 그대로). 옛 값 `preview_on_change` 는 `preview` 로 읽힌다([D-92](../../adr/d-92-preview-editor-voice-edits.md)). Kotlin 은 `insertMode` 로 판정하지 않는다(iOS 가 같은 판정을 다시 짜지 않게).
    - 띠는 마이크 자리에 문장 조각을 보인다(조각 나누기·원문 맞추기는 core `PreviewDraft`. 데스크톱 패널은 [D-92](../../adr/d-92-preview-editor-voice-edits.md)부터 조각을 쓰지 않는다). 조각을 누르면 정리본 ↔ 원문(사전 치환까지)을 오가고, 되돌린 조각은 바탕색과 「원문」 표시, 정리가 크게 바꾼 조각은 「변경됨」 표시. 원문이 없거나 정리본과 같은 조각은 눌러도 바뀌지 않는다(지우기는 없다). 단추는 「버리기」·「입력」. 띠가 열린 동안 마이크는 받아쓰지 않는다.
    - 「입력」 → 위 「입력」과 같은 길로 띠의 글(`draft.text()`)을 넣고 `reportPreview(INSERTED)`, 넣지 못하면 `FAILED` 와 「입력하지 못한 받아쓰기」. 「버리기」 → `reportPreview(DISCARDED)`(기록은 `cancelled`, 결과 글은 남는다 — 데스크톱 D-52).
    - **띠가 열린 채 키보드가 내려가거나 다른 칸·연결이 오면** 작업 B 와 같은 규칙이다: 자동으로 넣지 않고 `reportPreview(FAILED)`, 띠에서 오간 결과를 「입력하지 못한 받아쓰기」로 든다(같은 칸이면 「입력」 → `reportInsert(INSERTED)`). 같은 칸·같은 연결의 재시작(`restartInput`)은 띠를 그대로 둔다. 처리 중에 내려간 발화는 결과에 띠가 있어도 띠를 열지 않는다(작업 B 의 `FAILED` 길).
    - `reportPreview` 는 띠를 연 뒤 닫기까지(`preview_ms`)와 되돌린 조각 수(`preview_edit_count`)를 쓰고, 되돌린 조각이 있으면 데스크톱과 같은 수정 로그(`preview_edit`)를 남긴다. 알린 뒤 `PreviewDraft` 를 닫는다.
    - 띠의 조각 글은 `PreviewSegment` 안의 `DictatedText` 로 들고 Compose 가 그리는 자리에서만 꺼낸다. `KeyboardUi`(data class)의 `toString` 에 글이 없다.
- **선택 텍스트(작업 C, D-75 사용자 결정 4):** 녹음을 시작할 때 `getSelectedText(0)` 을 한 번 읽어 `DictationRequest.selection` 으로 넘긴다(빈 선택은 넘기지 않는다). 컨트롤러는 들고 있지 않는다 — 요청 객체가 세션 시작까지만 가지고, 실제 파사드가 `SensitiveText` 로 감싸 Rust 에 넘긴 뒤 바로 닫는다. 비밀번호 칸은 받아쓰기부터 막혀 읽지 않는다. 제외 앱(`context.exclude_apps.android_package`)·`context.selected_text`·`context.max_chars`(넘으면 가운데를 줄임)는 Rust 가 본다(데스크톱과 같은 core). 시크릿 칸에서도 맥락으로는 쓰고, 기록하지 않으므로 선택 텍스트 열도 남지 않는다. 명령 방식(D-66)은 없다.

## 화면 (작업 D)

원본은 D-75 「제공자·첫 실행·화면」·「개인정보」이고, 여기에는 Kotlin 쪽 모양과 구현에서 정한 값을 적는다. 모두 Compose 이고 `MainActivity` 하나 안에서 화면을 쌓는다(`ui/App.kt` 의 `Dest`·`Navigator`, 저장 상태에는 화면 키만 남는다 — 기록 ID 밖의 내용은 없다). 화면은 OS 에 묻는 것을 `DeviceProbe`(키보드 켜짐, 권한, 시스템 설정 열기, 런처 앱 목록, 클립보드, 공유 창)로만 부르므로 시험이 가짜를 넣는다.

| 화면 | 담는 것 | 쓰기 |
| --- | --- | --- |
| 첫 실행(`OnboardingScreen`) | 데이터가 가는 곳 → 키보드 켜기 → 마이크 권한 → 처리 방식(릴레이 QR 또는 직접 연결) → 동기화(선택) → 해 보기(`OnboardingStep` 여섯). 위에 진행(「2 / 6」)·「나중에 하기」, 아래 고정 줄(이전 · 건너뛰기 · 다음, 스크롤 밖이라 긴 단계에서도 늘 보인다). 「다음」은 그 단계가 끝났을 때만 간다(`stepDone`: 키보드 켜짐, 마이크 권한, `hasStt`, 동기화 연결). 끝나지 않은 단계는 「건너뛰기」로만 넘어가고(기록은 건너뜀), 끝난 단계에는 「건너뛰기」가 없다. 데이터가 가는 곳·해 보기는 안내만 하므로 늘 「다음」이다(해 보기를 성공에 묶으면 키보드를 건너뛴 사람이 안내를 마칠 길이 없다). 끝났는지는 연 때, 시스템 설정에서 돌아온 때, 단계 안에서 저장·연결한 때 다시 읽는다 | 이동·건너뛰기·나중에 하기는 설정을 쓰지 않는다. 단계 안의 저장 단추만 쓴다 |
| 홈(`HomeScreen`) | 준비 상태(할 일 줄, 누르면 그 화면), 「설정 도우미 다시 실행」, 설정 화면 목록 | — |
| 음성 인식 | 원격 STT 하나(내 서버·Deepgram·ElevenLabs, 주소·모델·키·무보존·용어 싣기), 연결 확인, 전송 표시, 받아쓰기 언어(주 언어·혼용, 안정 팩 먼저·실험 팩에 「실험」, 「다른 기기에도 적용돼요」), 사설 CA 도움말 | 저장 단추. 바뀐 칸만 |
| 정리(LLM) | 「LLM 사용 안 함」·Anthropic·내 서버·OpenAI 호환 하나, 모델·키·시간 제한, 말투 기본값(기본 프로필의 `llm.style`) | 저장 단추 |
| 릴레이 | 연결(QR 또는 연결 링크 붙여넣기) → 같은 화면의 「통합 처리 사용」(기본 켜짐) 확인, 연결한 릴레이·연결 끊기, 연결 확인과 업스트림 상태(화면을 연 때 한 번), 전송 표시, 부작용 두 가지 안내, 「동기화 서버의 릴레이 사용」(동기화에 연결했고 그 릴레이를 쓰고 있지 않을 때) | 연결은 릴레이·토큰만, 처리 방식은 「확인」에서만 |
| 프로필 | 목록, 켜기·끄기, 기본 고르기, 표시(이 기기 STT 없음·통합 처리·릴레이 없음·창 제목). 한 프로필: 대상 앱(설치된 앱에서·패키지 직접·빼기) | 칸마다 |
| 사전 | 용어·치환 더하기·지우기. 지우기는 그 자리의 확인 줄(물음, 빨간 「삭제」·「취소」)을 거친다 — 사전은 동기화되므로 다른 기기에서도 지워진다. 확인 줄의 물음은 정중한 라이브 영역이라 뜰 때 읽히고, 누른 「삭제」는 사라지지 않고 꺼진 채 남는다(화면 읽기 초점이 갈 곳을 잃지 않게. 기록도 같다) | 칸마다 |
| 기록 | 최근 200줄(글·앱·시각·상태), `history.enabled`·`retention_days`. 한 발화: 결과·원문·정리한 글·제공자, 복사·고치기·지우기(되돌릴 수 없으므로 확인 줄을 거친다) | 고치기는 수정 로그 |
| 일반 | 화면 언어(시스템 앱별 언어 화면, 13 아래는 안내 한 줄), 진단 정보 내보내기, 판 정보·라이선스 | — |

- **설정을 쓰는 규칙(D-27·onboarding.md):** 화면은 사람이 누른 저장·켜기·고르기만 쓰고, 지금 값과 같으면 쓰지 않는다. 기본값이 켜짐인 칸(프로필 `enabled`, `history.enabled`, `pipeline.mode` 의 `steps`)을 켜면 값을 쓰지 않고 키를 지운다 — 기본값을 사용자 값으로 굳히지 않게. 제공자는 처음 만들 때 맵 하나(`SettingValue.Map`), 같은 ID·같은 종류가 있으면 바뀐 칸만 쓴다(화면에 없는 `timeout_ms` 등을 지키려고). 화면이 만드는 이름: 원격 STT `remote`·`deepgram`·`elevenlabs`(지금 `stt.remote` 와 종류가 같으면 그 ID), 키 `stt-<id>`, LLM `anthropic-fast`(기본 설정의 것)·`own-llm`·`openai-fast`, 체인은 고른 하나(끝의 `raw` 는 늘 붙는다). 판정은 `ui/ProviderForms.kt` 의 순수 함수라 JVM 에서 본다.
- **키·토큰 칸(`SecretField`):** 가린 칸(`PasswordVisualTransformation`, 비밀번호 키보드 종류, 붙여넣기 가능). 칸이 구성에 있는 동안 창에 `FLAG_SECURE`(여러 칸이 있으면 수를 세어 마지막 칸이 사라질 때 푼다). 값은 `remember` 에만 두고 `rememberSaveable` 에 넣지 않는다. 저장하면 `setApiKey` 로 보안 저장소에만 쓰고 칸을 비운다. 화면은 키 상태(있음·없음·읽지 못함)만 보인다. 릴레이 연결 링크 칸도 토큰을 담으므로 같은 칸이고, QR 미리보기·QR 그림도 `FLAG_SECURE` 를 건다.
- **받아쓴 글:** 기록 화면은 `DictatedText.expose()` 를 그리는 자리(`Text`)와 사람이 누른 복사·고치기에서만 꺼낸다. 고칠 글과 「해 보기」 칸의 글은 `remember` 에만 둔다(저장 상태에 남지 않는다). 복사는 Android 13 이상에서 `EXTRA_IS_SENSITIVE` 를 붙인다.
- **준비 상태(`ui/Readiness.kt`):** 키보드 꺼짐, 마이크 권한 없음, STT 없음(기기 `stt.remote` 가 있는 원격 제공자를 가리키지 않고, 통합 처리 릴레이도 없음), 원격 STT 의 키 없음, 읽지 못한 키, 토큰을 받은 서버가 아닌 주소(키 상태가 「다른 서버」이거나 릴레이 확인이 `token_other_server`, [D-93](../../adr/d-93-bind-relay-token-to-server.md). 「릴레이」 화면으로 가고, 릴레이 확인이 그 까닭이면 「닿지 않음」은 세지 않는다), 읽지 못한 릴레이 토큰(`token_unreadable`, 「릴레이」 화면)과 앱이 쓰는 키 이름(`secret_name_reserved`, [D-94](../../adr/d-94-reserved-secret-names.md)). 제공자 화면의 키 줄은 그 제공자가 어긋났을 때만 「다른 서버」다, 릴레이에 닿지 않음(통합 처리 릴레이를 홈을 연 때 한 번 `checkRelay`). STT 있음 판정은 기기 설정만 본다 — 프로필 `stt.remote` 로만 받아쓰는 설정은 「STT 없음」으로 보인다(남은 것). LLM 키 없음은 세지 않는다(새 Android 기본 체인이 키 없는 `anthropic-fast` 라 늘 할 일이 된다). 동기화 줄(작업 E)은 연결했을 때만 셋이다: 할 일(host `needs_attention` — 해제된 기기, 판이 다름, 키가 없거나 다른 기기가 바꿈, 하루 넘게 실패), 몫 보류(더 새 판·열지 못함·이 기기 검증에 걸림, 키가 바뀐 보류는 할 일로만), 가져온 팩 없음(받은 받아쓰기 언어가 이 기기에 없는 팩을 가리킴, D-76). 셋 다 동기화 화면으로 간다. 동기화 상태는 설정 DB 만 읽으므로 홈을 열 때 서버에 묻지 않는다.
- **첫 실행 단계 기록(`ui/Onboarding.kt`):** 데스크톱 `onboarding.json` 의 Android 꼴을 SharedPreferences(`onboarding`, 백업 끔)에 둔다 — 모드(`FULL`·`MISSING_ONLY`), 마침, 단계별 `DONE`·`SKIPPED`. 상태가 없고 이번에 설정 DB 를 새로 만들었으면 전체, 아니면 빠진 것만(키보드·마이크·처리 방식). 이미 된 키보드·마이크 단계는 목록에서 뺀다(연 때 정한다). 다시 열면 기록 없는 첫 단계부터, 모두 기록됐으면 마지막. 「설정 도우미 다시 실행」은 기록을 비우고 전체로 연다. **동기화 단계(5, 선택)는 작업 E 가 켰다**(`SYNC_STEP_AVAILABLE`): 전체 안내에만 있고, 동기화 화면 몸통(`SyncEditor`)을 그대로 보인다. 연결 흐름을 마치지 않고 다음 단계로 가면(화면 돌리기는 빼고) 기다림을 풀고 곧 한 번 동기화한다(합치기). 「해 보기」는 앱 안 칸에 글이 들어오고 지금 입력기가 이 키보드면 「됐어요」를 보인다.
- **QR(`ui/QrCodec.kt`·`ui/QrScanner.kt`, D-75 사용자 결정 7):** 읽기는 CameraX(`Preview` + `ImageAnalysis` 최신 한 장) → Y 평면 → ZXing `MultiFormatReader`(QR 만, `TRY_HARDER`, 행 간격 반영). 카메라 권한은 QR 부품이 처음 나올 때만 묻고, 없거나 거절되면 안내 한 줄 — 같은 화면의 붙여넣기 칸을 쓴다. 읽은 글은 한 번만 넘기고 로그에 넣지 않는다. 그리기는 ZXing `QRCodeWriter`(오류 정정 M, 테두리 4칸). 동기화 화면(작업 E)이 둘 다 다시 쓴다(연결 QR 읽기, 「새 기기 연결」 QR 그리기). 판: CameraX 1.6.2, ZXing 코어 3.5.3(`libs.versions.toml`).
- **전송 표시:** 음성 인식 화면은 `sttDisclosure(null)`, 릴레이 화면은 `pipelineDisclosure(null, 연결 확인 결과)`. 키보드 위 줄(`KeyboardUi.sendTo`)은 그 입력 칸의 프로필로 `pipelineDisclosure` 가 있으면 릴레이 호스트, 없으면 `sttDisclosure` 의 호스트(클라우드면 「☁︎ 회사」). 릴레이에는 구름을 붙이지 않는다 — 업스트림 회사는 연결 확인 없이 모른다(자세한 것은 릴레이 화면). 판정을 Kotlin 이 다시 하지 않는다.
- **키보드의 실패 문구:** 결과가 `FAILED` 이고 `relayOutcome` 이 `fallback_*` 면 「릴레이에 닿지 않았고 단계별로 다시 했지만 실패했어요」(D-74 작업 F 「남은 것」). 결과에 `relayLimit` 이 있으면 한도 문구가 먼저다(`RELAY_LIMIT`·`RELAY_LIMIT_FAILED`, [모델 릴레이](relay.md) 「한도를 넘었을 때 앱」). 「입력하지 못한 받아쓰기 · 기록에서 보기」는 앱의 기록 화면을 연다(`MainActivity.EXTRA_DEST`).
- **진단 정보 내보내기(`ui/Diagnostics.kt`):** 판·빌드·SDK·기기 모델·core 상태, 데이터 폴더의 파일 이름과 크기, 설정 사본(ffi `diagnostics_settings`, 가림), `LogRing` 의 최근 줄을 글 한 덩이로 만들어 시스템 공유 창(`ACTION_SEND`, `text/plain`)으로 보낸다. 앱이 파일로 남기지 않는다. 받아쓴 내용은 없다.
- **판 정보·라이선스(`AboutScreen`):** 저장소 `THIRD_PARTY_NOTICES.md` 를 빌드가 자산으로 복사해(`noticesAsset<Variant>`, 원본 하나) 그대로 보이고, ONNX Runtime 1.24.2 의 `LICENSE`·`ThirdPartyNotices.txt` 원문(`app/src/main/assets/notices/`, 커밋함 — AAR 에 없어 같은 판 PyPI 배포본에서 꺼냄, sha256 은 `THIRD_PARTY_NOTICES.md` 와 `CodecTest` 가 맞춘다)과 Android 의존(Compose·AndroidX·CameraX·ZXing·JNA·kotlinx.coroutines, Apache-2.0)을 보인다. Cargo 의존의 라이선스 목록은 아직 싣지 않는다. `scripts/gen-licenses.sh` 가 만드는 `notices/cargo-licenses.txt`(Android 두 ABI 포함)를 같은 자산으로 싣는 일이 남았다([배포](distribution.md) 「라이선스 고지」).
- **화면 언어(D-75 「언어」):** Android 13 이상은 일반 화면의 「화면 언어」가 시스템 앱별 언어 화면(`ACTION_APP_LOCALE_SETTINGS`)을 연다. 13 아래는 일반 화면에 고르기(시스템 언어 따르기·한국어·English)를 보이고, 고른 값을 앱 SharedPreferences `app_locale`(백업은 매니페스트가 끈다)에만 둔다 — 시스템 언어로 돌아가면 키를 지운다. `MainActivity`·IME 서비스의 `attachBaseContext` 가 `AppLocale.wrap`(`createConfigurationContext`)으로 적용하고, 고르면 화면을 다시 만든다. AppCompat 은 들이지 않았다. 이 값은 설정 DB 에 쓰지 않으므로(기기 설정 `ui.language` 를 읽지도 쓰지도 않는다) 동기화·진단 사본에도 없다 — `ScreensTest.theAppLanguagePickerNeverTouchesTheSettingsDatabase` 가 고정한다. `attachBaseContext` 는 core 가 열리기 전에 돌므로 core 를 부르지 않는 것이 맞다.

## 동기화 (작업 E)

D-71 의 클라이언트 화면 Android 몫이다. 동기화 자체는 ffi 의 동기화 겉면(ffi.md 「동기화」, host `SyncDriver`)이 하고, 앱은 화면·부르는 때·백그라운드 작업·클립보드를 잇는다.

```mermaid
flowchart LR
    ime["IME 뜸<br/>(onStartInputView)"] -- KEYBOARD --> sched
    act["MainActivity.onResume"] -- SETTINGS_OPENED --> sched
    write["동기화 몫의 쓰기<br/>(SyncNotifyingTalkloft)"] -- 5초 디바운스 · CHANGED --> sched
    work["SyncWorker<br/>(15분 · 네트워크)"] -- PERIODIC --> sched
    sched["SyncScheduler<br/>(앱 범위 코루틴)"] --> on["ffi sync_on(trigger)<br/>묻을지 판정 · 겹침 막기"]
    sched -- 연결 상태 --> bg["WorkManagerBackgroundSync<br/>두기 · 지우기"]
```

- **화면(`ui/SyncScreen.kt`, 홈 목록의 「동기화」):** 데스크톱 `Sync.tsx` 와 같은 흐름이다. 연결 전: 「서버에 연결」(QR 읽기 `QrScanner`, 또는 초대 링크·연결 코드 붙여넣기 — 가린 칸 `SecretField`), 「모든 기기를 잃었을 때 복구」(D-79). 붙은 뒤 연결 흐름: ② 몫(기록 몫은 꺼져 있음) → ③ 복구 암호문구(초대로 붙은 첫 기기만, 건너뛸 수 있음) → ④ 첫 동기화(서버가 비었으면 고를 것 없이 합치기, 아니면 합치기·바꾸기와 몫마다의 수, `languageHideAtRisk` 경고). 그 뒤: 상태(서버·마지막 동기화·올리지 못한 변경·보류·다른 기기에 진 변경·키 교체 중·마지막 오류), 「지금 동기화」, 몫과 보류 사유(진단 줄, 없는 언어 팩 `id`), 기기 목록(누를 때만)·해제·「해제 뒤 키 교체」 권고, 「새 기기 연결」(QR `QrImage` + 복사, 10분), 복구 암호문구 바꾸기, 동기화 키 바꾸기(암호문구 없이 바꾸려면 따로 고르고 한 번 더 묻는다), 연결 끊기(한 번 더 묻는다). 끊기와 연결 흐름의 릴레이 쓰기는 화면보다 오래 사는 `SyncTasks` 에서 돌아, 화면이 다시 만들어져도(회전) 끝까지 가고 결과 알림이 남는다. 키가 없거나 다른 기기가 키를 바꿨으면 「동기화 키 복구」. 문구는 데스크톱 `sync.ts` 와 같은 뜻이고 오류는 `Sync { code }` 로 고른다(`ui/SyncLogic.kt`). 화면 끝에 「동기화는 백업이 아니다」, 「Android 의 백그라운드 제한으로 다른 기기의 변경이 15분보다 늦게 올 수 있다」(D-72), 사설 CA 안내를 둔다.
- **동기화 서버의 릴레이([D-91](../../adr/d-91-unified-server-admin-console.md) 「앱의 연결」):** 연결 흐름 ②와 「릴레이」 화면의 「동기화 서버의 릴레이 사용」만 서버에 묻는다(`syncRelayOffer`, 규칙 11). 둘 다 전송 표시를 보이고 「다음」이나 「사용」을 눌러야 잇는다(규칙 6). 연결 흐름의 처음 값은 쓰는 릴레이가 없으면 켜짐이다. 묻지 못하거나 잇지 못해도 동기화 연결은 남고 다음 단계로 간다. 설정이 바뀐 뒤의 실패는 화면을 다시 읽고 까닭과 지운 키를 알린다(링크 연결도 같다). 동기화를 끊을 때는 함께 끊기는 릴레이와 키를 잃을 제공자를 읽기 전까지 「연결 해제」를 잠그고, 릴레이를 못 끊으면 「동기화만 연결 해제」를 둔다. 문구와 판정은 데스크톱([모델 릴레이와 통합 처리](relay.md) 「데스크톱 화면」)과 같은 뜻이다.
- **흐름을 떠날 때:** 연결 흐름을 마치지 않고 뒤로 가면(위 단추·시스템 뒤로) `syncLeaveFlow` 로 기다림을 풀고 곧 한 번 동기화한다(`PERIODIC` — 간격 없이) — 데스크톱 `sync_leave_flow` 와 같다(기본: 합치기). 동기화 화면을 다시 열었을 때 아직 기다리는 중이면 흐름을 ②부터 다시 보인다(③은 건너뛴다 — 복구 암호문구는 나중에 「변경」으로 정한다).
- **기록 몫(D-71 작업 D):** 처음에 꺼져 있다. 몫 줄 아래에 늘 대가 문장(「켜면 받아쓴 글 전체가 연결된 모든 기기에 모여요…」)을 보이고, 켜려면 스위치 뒤 「켜기」를 한 번 더 누른다.
- **비밀:** 연결 코드·초대 링크·복구 초대·암호문구는 화면 상태(`remember`)에만 두고 저장 상태(`rememberSaveable`)·로그에 넣지 않는다(`SyncScreensTest` 가 `SaveableStateRegistry.performSave()` 를 들여다본다). 칸과 QR 이 있는 동안 `FLAG_SECURE`. 파사드는 `CharSequence` 로 받아 `RealTalkloft` 가 바로 `SensitiveText` 로 감싸고 넘긴 뒤 핸들을 닫는다. 연결 코드는 `SyncLinkCode(code: DictatedText)` 로 와서 lint `TalkloftSensitiveLog` 가 `expose()` 의 로그·문자열을 막는다. 꺼내는 자리는 QR 그리기와 「복사」뿐이다.
- **연결 코드 복사(`sync/LinkCodeClipboard.kt`):** 데스크톱 `sync_copy_link_code` 와 같은 규칙이다. 라벨 `talkloft-sync-link` 와 민감 표시(13 이상 `EXTRA_IS_SENSITIVE`)로 올리고 올린 시각(`ClipDescription.timestamp`)을 표로 기억한다. 60초 뒤 클립보드가 아직 그 표면 지우고(`clearPrimaryClip`, 28 아래는 빈 클립), 다른 것이 올라왔으면 건드리지 않는다. Android 10 이상은 앞에 있지 않은 앱이 클립보드를 읽지 못한다 — 그때는 지우지 않고 기다렸다가 `MainActivity.onResume` 에서 다시 본다(남의 클립을 지우지 않는 쪽).
- **부르는 때(`sync/SyncScheduler.kt`, 앱 프로세스에 하나 — `TalkloftApp.sync`):** IME 가 뜰 때(`onStartInputView`, 같은 칸의 다시 시작은 빼고), 설정 화면을 열 때(`MainActivity.onResume` — 앱 전환·권한 창·QR 에서 돌아올 때마다 앞에 오므로 IME 와 같이 마지막으로 물은 지 1분이 지났을 때만), 동기화 몫이 바뀐 5초 뒤(마지막 변경에서 5초, 앱 프로세스가 살아 있을 때만), WorkManager. 모두 앱 범위 코루틴에서 돌아 받아쓰기·화면은 기다리지 않는다. 서버에 물을지는 ffi `sync_on` 이 정한다(연결 안 함·흐름 기다림·겹침·변경 뒤 올릴 것 없음·IME 1분 간격이면 묻지 않음). 실패는 `sync <때> failed: <code>` 한 줄만 로그에 남긴다.
- **변경 알림(`sync/SyncNotifyingTalkloft.kt`):** `TalkloftApp` 이 연 파사드를 감싸 화면·IME 가 받는 것이다. 성공한 쓰기 가운데 동기화되는 몫(사전 용어·치환·받아쓰기 언어, 프로필, 그리고 기록 몫이 켜졌을 때의 기록 — 받아쓰기 결과 알림·고치기·지우기)만 `changed()` 를 부른다. 기기 설정·API 키는 알리지 않는다.
- **WorkManager(`sync/SyncWorker.kt`, D-72 사용자 결정 4):** 연결돼 있으면 고유 주기 작업 하나(`talkloft-sync`, 15분, 조건 「네트워크 연결됨」, `KEEP` — 앱을 열 때마다 주기를 다시 세지 않는다), 아니면 지운다. 맞추는 때는 core 를 연 뒤, 동기화 화면에서 연결·끊은 뒤, 그리고 `sync_on` 을 부를 때마다(다른 데서 끊긴 연결이면 지운다). 작업은 core 가 열리기를 30초까지 기다렸다가 `PERIODIC` 으로 부르고 늘 성공으로 끝난다 — 다음 주기가 다시 한다. WorkManager 판은 2.12.0(compileSdk 35 이상, `libs.versions.toml`).

## 매니페스트

| 항목 | 값 | 출처 |
| --- | --- | --- |
| 권한 | `RECORD_AUDIO`, `INTERNET`, `ACCESS_NETWORK_STATE`, `CAMERA`, `VIBRATE`, 그리고 WorkManager 가 더하는 `WAKE_LOCK`·`RECEIVE_BOOT_COMPLETED` | D-75 「개인정보」, 뒤의 둘은 [D-81](../../adr/d-81-android-workmanager-permissions.md)(재부팅 뒤 15분 주기 유지). `POST_NOTIFICATIONS`·포그라운드 서비스 권한은 없다 — WorkManager 가 더하는 `FOREGROUND_SERVICE` 는 `tools:node="remove"` 로 뺀다(D-81) |
| 기능 | `android.hardware.camera`·`.autofocus` 는 `required="false"` | 카메라가 없는 기기도 URI 붙여넣기로 연결한다(D-75 사용자 결정 7). `CAMERA` 권한이 카메라를 필수 기능으로 만들지 않게 한다 |
| `<queries>` | `ACTION_MAIN` + `CATEGORY_LAUNCHER` | 프로필 대상 앱 고르기. `QUERY_ALL_PACKAGES` 를 쓰지 않는다(D-75 「프로필」) |
| 백업 | `allowBackup="false"`, `fullBackupContent="false"`, `dataExtractionRules` 가 클라우드 백업·기기 대 기기 전송 둘 다에서 모든 영역을 뺀다 | D-75 「백업」. `allowBackup=false` 만으로는 Android 12 이상의 기기 대 기기 전송이 남는다 |
| 런처 | `MainActivity`(`exported`) | IME 의 설정 화면도 겸한다(`res/xml/method.xml` 의 `android:settingsActivity`) |
| 입력기 | `ime.TalkloftInputMethodService`(`exported`, `android:permission="android.permission.BIND_INPUT_METHOD"`, `android.view.InputMethod` 인텐트, `android.view.im` 메타데이터 `@xml/method`) | 시스템만 묶을 수 있다. 언어 하위 유형을 두지 않는다 — 받아쓰기 언어는 설정이 정한다(D-76) |
| 화면 언어 | `androidResources.generateLocaleConfig`, `res/resources.properties` 의 `unqualifiedResLocale=en` | 앱별 언어(Android 13 이상) 목록을 `values-*` 에서 만든다 |

- **합친 매니페스트가 기준이다.** 의존 라이브러리가 권한을 더할 수 있다. AndroidX core 는 앱 자신의 서명 권한 `dev.talkloft.android.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION` 을 더한다(다른 앱에 주는 권한이 아니라 동적 리시버 보호용). WorkManager(작업 E)는 `WAKE_LOCK`·`RECEIVE_BOOT_COMPLETED`·`FOREGROUND_SERVICE` 를 더한다. 앞의 둘은 남긴다 — 작업 실행 중의 깨움과, 기기를 다시 켠 뒤 주기 작업을 다시 거는 데 쓴다(사람에게 묻는 권한이 아니다). `FOREGROUND_SERVICE` 는 뺀다 — 이 앱은 포그라운드 작업(`setForeground`)을 쓰지 않는다. 이 판단은 [D-81](../../adr/d-81-android-workmanager-permissions.md) 이 D-75 「권한 목록」을 보완해 정했다. `ManifestTest` 가 이 목록을 고정한다.
- **평문 `http`:** 매니페스트의 `usesCleartextTraffic`·네트워크 보안 설정이 정하지 않는다. Rust reqwest 는 Android 의 `cleartextTrafficPermitted` 를 거치지 않으므로, 평문을 허락하는 규칙은 Rust 설정 검증(D-55·D-71·D-74 의 주소 규칙)이다. 사람이 매니페스트를 고쳐도 바뀌지 않는다. 신뢰하는 CA 는 시스템 CA 뿐이다(D-75 사용자 결정 8, 위 「TLS 검증기」).

## 문자열 자원

- `values/strings.xml` 이 영어(시스템 언어가 한·영 둘 다 아닐 때 보이는 기본 자원), `values-ko/strings.xml` 이 한국어다. 한국어가 원문이고 말투는 데스크톱 UI 와 같은 「~해요」체다. 키를 더하면 두 파일을 함께 고친다.
- 빠진 번역은 lint `MissingTranslation` 을 오류로 올려 막는다(D-70 의 `tsc` 자리). 번역하지 않는 문자열(`app_name`)은 `translatable="false"` 다.
- 오류 문구는 `TalkloftException`·`OpenResult` 의 코드로 고른다. Rust 에서 문장을 받지 않는다(D-70 「백엔드는 문장 대신 구조를 넘긴다」).
- 기기 설정 `ui.language` 는 Android 에서 읽지도 쓰지도 않는다(D-75 「언어」). 13 아래의 앱 언어 고르기는 앱 SharedPreferences 에 둔다(아래 「화면」의 「화면 언어」).
- Compose 안에서는 `stringResource` 로 읽는다(`LocalContext.current.getString` 은 lint 오류 — 구성이 바뀌어도 다시 그리지 않는다).

## 시험

CI 는 에뮬레이터를 돌리지 않는다(D-72·D-75). 모두 JVM 이다.

| 모듈 | 시험 | 보는 것 |
| --- | --- | --- |
| `:core-bridge` | `FileSecretStoreTest` (소프트웨어 AES-GCM 으로) | 없음·왕복(한국어·이모지·빈 글)·덮어쓰기·지우기, 파일에 평문이 없음, 이름이 폴더를 벗어나지 않음, 다른 이름 자리로 옮긴 파일이 풀리지 않음, 망가진 파일·모르는 판·암호화 실패의 사유에 값이 없음 |
| `:core-bridge` | `LogTest` | 고리 버퍼 순서·500줄, 버퍼와 logcat 에 함께 씀, 쓰기 실패가 `LogSinkException.Failed` 만 됨, `AppLog` 단계 거름 |
| `:core-bridge` | `FakeContractTest` | 파사드 계약의 시나리오 표(위 「자리」의 `FakeTalkloft` 계약, 시나리오마다 Rust 출처). `Talkloft` 만 받고 처음 데이터(기본 프로필 ID, 기본 사전)에 기대지 않는다 — `RealFfiTest` 가 같은 표를 실제 파사드에 돌린다 |
| `:core-bridge` | `RealFfiTest` (호스트 ffi 가 있을 때만) | 생성 바인딩 → JNA → 호스트용 `libtalkloft_ffi`: 시나리오 표 전부를 실제 파사드에, 한국어·이모지·결합 문자·긴 글(약 0.5 MB)의 왕복, `SensitiveText`(왕복, 빈 글, `charLen` 은 유니코드 스칼라 값 수, `toString` 에 내용 없음), 오류 갈래(`Config`·`Storage`(`settings_corrupt`)·`Auth`), 저장소 실패가 「읽지 못함」, API 키 값이 로그·읽기에 없음, 로그 출구가 예외를 던져도 호출이 깨지지 않음, 코루틴 취소가 Rust 를 기다리지 않고 돌아옴, 닫은 객체, 라이브러리 판 = 워크스페이스 판 |
| `:core-bridge` | `KeystoreFrameTest` | 감싼 꼴 `[IV 길이][IV][암호문+태그]` 쓰기·읽기, IV 길이 12..16 만, 태그(16바이트)보다 짧은 본문 거절 — 키를 건드리기 전의 검사 |
| `:core-bridge` | `BridgeTest` | 데이터 폴더 자리, 기기 이름 고르기, `.so` 없는 열기가 예외 없이 `no_native_library`, 오류 갈래·코드, 가짜 파사드(키 값이 읽기에 없음, `failNext`) |
| `:app` | `ManifestTest` (Robolectric) | 합친 매니페스트의 권한 목록이 위 표와 같음, 백업 끔, 추출 규칙이 두 절에서 모든 영역을 뺌, 런처 화면 |
| `:app` | `StringsTest` (Robolectric) | 한국어 기기는 `values-ko`, 다른 언어는 영어, 코드 → 문구 |
| `:app` | `LogicTest` (JVM) | 준비 상태(순서, 없는 원격·통합 처리 릴레이, 키 상태), 첫 실행 단계(전체·빠진 것만, 된 단계 빼기, 기록 없는 첫 단계, 마침, 「다음」은 끝난 단계에서만 — `stepDone`), 음성 인식·정리 칸 → 쓰기(새 제공자는 맵 하나, 바뀐 칸만, 비운 칸은 지움, 클라우드 키 필수, 무보존은 ElevenLabs 만, 체인·시간 제한), 패키지 이름 꼴, 거절 코드·연결 확인 코드 → 문구 |
| `:app` | `AppLocaleTest` (Robolectric) | 13 아래 고른 언어가 시스템 언어보다 앞섬(`createConfigurationContext`), 시스템 언어 따르기·13 이상은 문맥을 그대로 둠, 시스템으로 돌아가면 키를 지움 |
| `:app` | `CodecTest` (JVM) | QR 그리기 → 읽기 왕복(행 간격이 폭보다 긴 평면 포함), 잡음은 못 읽음, 진단 정보 덩이, ONNX Runtime 고지 원문의 sha256 = `THIRD_PARTY_NOTICES.md` 의 값 |
| `:app` | `ScreensTest` (Robolectric Compose, 가짜 파사드·`DeviceProbe`) | 키 칸이 있는 동안 `FLAG_SECURE`·저장 뒤 빈 칸·키는 보안 저장소에만, 릴레이 연결 뒤 「확인」에서만 `pipeline.mode` 를 씀(끄고 확인하면 안 씀), 거절 코드 → 문구, 첫 실행 이동·건너뛰기·나중에 하기가 기록만 남기고 설정을 쓰지 않음, 마지막 단계의 마침, 「다음」은 끝난 단계에서만(시스템 설정에서 돌아오거나 처리 방식을 저장하거나 마이크 권한을 허락받거나 동기화를 연결하면 그 자리에서 열림. 권한 창은 가짜 `ActivityResultRegistry` 가 답한다)·아래 고정 줄이 긴 단계에서도 보임, 기록 복사·고치기·지우기(확인 줄의 「취소」는 그대로, 빨간 「삭제」만 지움), 사전 용어·치환 지우기의 확인(두 화면 모두 물음이 정중한 라이브 영역이고 누른 지우기 단추는 꺼진 채 남음), 홈 준비 상태 → 그 화면, 프로필 대상 앱(꼴 거절·직접·목록에서·빼기), 라이선스 화면, 진단 정보 공유 |
| `:app` | `ManifestTest` 의 입력기 줄 | 입력기 서비스가 하나이고 `BIND_INPUT_METHOD` 로 지켜지며, `method.xml` 의 설정 화면이 `MainActivity` |
| `:app` | `FieldInfoTest` (JVM) | 비밀번호 칸 입력 종류 비트 조합 표, 시크릿 칸, 엔터 동작, 같은 칸 |
| `:app` | `KeyboardControllerTest` (JVM, 가짜 파사드·입력 칸·마이크, 시각 주입) | D-75 「녹음 흐름」 그림의 화살표: 시작에서 막는 것 전부, hybrid(0.5초 경계, 열리기 전에 뗌), PCM·음량, 취소·내려감(녹음 중·시작 중), 처리 중 내려감 → `FAILED` → 같은 칸 「입력」 → `INSERTED`, 다른 칸·한 번만, 연결이 바뀜, `commitText` 실패, 띄어쓰기, `press_enter`(동작·줄바꿈·넣지 못하면 안 보냄), 빈 결과·STT 실패 알림, 시크릿 칸, 프로필 칩. 대기 화면의 까닭: STT 없음·`local` 프로필·마이크 권한(권한을 준 뒤 칸이 다시 열리면 풀림)이 녹음 전부터 있음, 통합 처리 릴레이만 있어도 까닭 없음, 연결 없음은 경고만이고 누르면 받아쓰며 녹음 중에는 들지 않고 네트워크가 돌아오면 풀림, 연결을 모르거나 이 기기의 서버면 경고 없음, 까닭을 알아도 시작이 판정함. 미리보기 띠(작업 C): 띠가 열리고 넣지 않음, 열린 동안 마이크 무시, 조각 오가기 → 「입력」 → `INSERTED`·`preview_ms`·되돌린 수, 「버리기」 → `cancelled`, 띠가 열린 채 내려감·다른 칸 → `FAILED` → 「입력」, 처리 중 내려간 결과는 띠를 열지 않음, 내려간 동안의 네트워크 변경은 코어를 읽지 않고 다음에 열릴 때 셈, 띠의 「입력」 실패, 띠가 열린 동안 ↵ 는 「입력」과 같은 글·`press_enter` 한 번이고 편집기 동작을 보내지 않음(D-85). 화면 읽기의 마이크 클릭(`micClick`)은 짧은 탭. 선택 텍스트: 시작에 한 번 읽어 요청에, 넣기 전에 접기(접기 → `commitText` 순서), 접지 못하면 넣지 않음, 비밀번호 칸은 읽지 않음 |
| `:app` | `KeyboardScreenTest` (Robolectric Compose, 실제 컨트롤러에 가짜 파사드·입력 칸·마이크) | 아래 줄 키가 이름 있는 버튼이고 시맨틱 클릭이 그 키의 동작, 마이크는 버튼·클릭 = 짧은 탭(동작 이름이 시작 ↔ 끝내기)·녹음 중 취소 단추, 비밀번호 칸의 마이크는 클릭 없는 꺼진 단추·알림은 라이브 영역, 상태 글은 정중한 라이브 영역이고 지난 시간이 없음(쉬는 때 안내는 라이브 영역 아님), 손가락: 마이크 탭은 핸즈프리·0.6초 누르기는 떼면 끝, 지우기를 누르고 있으면 반복, 띠가 열린 동안 ↵ 의 이름 「입력」과 그 클릭이 넣음, 넓은 키(띄어쓰기·키보드 바꾸기)의 글자 둘레 여백에 닿아도 눌리고 시맨틱 경계가 키 높이 44 dp·옆 키와 틈 6 dp, 마이크 모양(`MicLookKey`)과 상태 설명이 준비·녹음·처리에서 다름, 까닭이 있으면 흐린 마이크·까닭 줄·「앱 열기」 또는 「설정 열기」(마이크는 누를 수 있음), 「입력하지 못한 받아쓰기」 줄이 있으면 까닭보다 그 줄이 먼저, 원 76 dp 가 알림 줄·상태 글과 겹치지 않음(ko·en. 1.3배 글꼴은 재서 남기기만 한다), 녹음 중 고리가 원 안쪽 가장자리에 바탕과 다른 색으로 그려지고 원 바로 바깥은 패널 바탕 그대로임(`GraphicsMode.NATIVE` 로 Compose 뷰를 비트맵에 그려 픽셀을 본다. `captureToImage` 는 Robolectric 에서 그리기 완료를 기다리다 멈춘다) |
| `:core-bridge` | `FakeContractTest` 의 동기화 시나리오와 `fakeSyncFollowsTheConnectFlowAndTheTriggerRules` | 연결 전에는 어느 때도 서버에 묻지 않고 `not_connected`, 틀린 입력 꼴의 코드(가짜·실제 둘 다), 가짜의 연결 흐름과 부르는 때 판정 |
| `:app` | `SyncSchedulerTest` (JVM, 시각 주입) | 바뀐 것이 몰리면 마지막 변경 5초 뒤 한 번, 동기화 몫의 성공한 쓰기만 알림(기기 설정·API 키·실패한 쓰기는 아님), 부른 뒤 연결 상태로 주기 작업을 맞춤(끊기면 지움), 실패는 코드 한 줄, 흐름 기다림 동안 어느 때도 묻지 않음 |
| `:app` | `LinkCodeClipboardTest` (JVM·Robolectric) | 60초 뒤 아직 그 코드면 지움, 다른 것을 복사했으면 그대로, 뒤에서는 기다렸다가 앞에 올 때 지움, Android 클립의 라벨·민감 표시 |
| `:app` | `SyncWorkerTest` (Robolectric, `work-testing`) | 연결이면 고유 주기 작업 하나(15분, 네트워크 연결됨, 두 번 불러도 하나), 끊으면 취소, core 가 없어도 작업은 성공 |
| `:app` | `SyncLogicTest` (JVM) | 입력 꼴, 첫 기기만 ③, 암호문구 길이(NFC), 키 문제, 보류 문구(기록 몫·없는 팩·진단 줄), 첫 동기화 줄, 홈의 동기화 줄 셋 |
| `:app` | `SyncScreensTest` (Robolectric Compose, 가짜 파사드) | 초대로 ①~④(기록 몫 꺼짐·대가 문장·짧은 암호문구 안내), 연결 코드는 ③ 없이 합치기·바꾸기와 수, 흐름을 떠나면 기다림을 풀고 한 번 부름, 거절 코드 → 문구, 기록 몫은 한 번 더 눌러야 켜짐, 보류 사유·없는 팩, 연결 코드 QR·복사·`FLAG_SECURE`, 연결 코드·암호문구가 저장 상태에 없음, 연결 끊기 두 번 묻기 |
| `:lint-rules` | `SensitiveLogDetectorTest` (lint-tests) | 로그 호출·문자열 틀·잇기 안의 `expose()` 는 오류, 변수로 받아 넣기·`charLen()`·다른 클래스의 `expose()` 는 통과 |

- `KeystoreSecretCipher` 의 암호화·키 만들기는 JVM 에서 돌지 않는다(Robolectric 에 `AndroidKeyStore` 가 없다). 감싼 꼴 파싱만 `KeystoreFrameTest` 가 보고, 나머지는 기기 확인 몫이다(아래).
- Robolectric 의 SDK 36 환경은 JDK 내부(`jdk.internal.access`)를 만지므로 단위 시험 JVM 에 `--add-exports=java.base/jdk.internal.access=ALL-UNNAMED` 를 준다(`app/build.gradle.kts`).
- **시험은 네트워크를 쓰지 않는다.** Robolectric 의 Android 환경(SDK 34·36, 합쳐 약 360 MB)은 Gradle 이 의존으로 받아 sha256 을 확인하고 `app/build/robolectricSdks` 에 모은다(`robolectricSdks` 작업). 시험 JVM 은 `robolectric.dependency.dir` 로 그 폴더만 본다. 그냥 두면 Robolectric 이 시험 도중 `~/.m2` 로 재시도 없이 받는데, CI 의 Gradle 캐시는 그 자리를 담지 않아 실행마다 다시 받다가 떨어졌다. Robolectric 을 올리거나 시험에 새 SDK 를 쓰면 `libs.versions.toml` 의 `robolectric-sdk*` 와 `app/build.gradle.kts` 의 sha256 을 함께 고친다. 맞지 않으면 시험이 `Path is not a file: …` 로 필요한 이름을 알려 준다. 받기의 재시도는 `gradle.properties` 가 6번으로 늘린다.
- **실제 ffi 시험(`RealFfiTest`, D-72 사용자 결정 5)은 `-Ptalkloft.hostFfiDir=<폴더>` 를 줄 때만 돈다.** 그 속성이 있으면 단위 시험 JVM 에 `jna.library.path` 와 「반드시 돈다」 표시(`talkloft.hostFfi=required`)가 들어가 라이브러리를 읽지 못하면 실패하고, 없으면 그 시험 12개는 건너뛴다(Ignored). 폴더는 저장소 루트 기준이다:

  ```sh
  cargo build -p talkloft-ffi --lib           # target/debug/libtalkloft_ffi.dylib(.so)
  cd apps/android && ./gradlew :core-bridge:testDebugUnitTest -Ptalkloft.hostFfiDir=target/debug
  ```

  CI 는 `ffi-bindings` 잡(macOS)이 바인딩을 다시 만든 뒤 같은 명령을 돈다(workspace.md 「테스트와 CI」). 로그 출구는 프로세스에 한 번만 걸리므로 이 모듈에서 `TalkloftLoader.open` 을 부르는 시험은 모두 `RealFfiTest.TestLog` 를 넘긴다. `BridgeTest` 의 「`.so` 없는 열기」는 호스트 ffi 가 있으면 건너뛴다.
- **가짜와 실제가 갈리기 쉬운 자리:** ① 처음 데이터 — 실제 새 core 는 기본 프로필 셋(`ai_coding`·`messenger`(기본)·`document`)과 기본 사전(용어 4·치환 4)으로 시작하고 가짜는 그렇지 않다. 시나리오는 처음 상태에 기대지 않는다. ② `apiKeys()` — 실제는 **설정이 참조하는 키만** 상태(있음·없음)와 쓰는 제공자 ID(`anthropic-fast`·`openai-fast`)와 함께 돌려주고, 참조되지 않은 이름에 넣은 키는 보이지 않는다. 가짜도 같게 한다(`FakeTalkloft(referencedKeys = …)`, 기본값은 Android 기본 설정의 LLM 제공자).

CI 의 `android` 잡(Ubuntu)은 위 「빌드」의 순서로 Rust 를 Android 대상으로 빌드한 뒤 `./gradlew -Ptalkloft.rust=true assembleDebug testDebugUnitTest lintDebug` 를 돌린다(여기서 `RealFfiTest` 는 건너뛴다). JDK·`cargo-ndk` 는 `mise.toml`, Android SDK 는 GitHub 이미지의 것, NDK 는 `libs.versions.toml` 의 판을 `sdkmanager` 로 받는다.

## 릴리스 확인

판을 올릴 때마다 사람이 실제 기기(arm64, 가능하면 제조사가 다른 둘 — 예: Pixel·Samsung)로 돈다. 말소리가 필요하므로 음성 트랙이다(D-53). 데스크톱 실제 앱·실제 데이터 폴더와는 부딪히지 않는다. 기기 고유의 차이는 CI 가 막지 못한다(D-72 「대가」). 목록의 원본은 D-75 「시험과 확인」이고, 결과는 판단 기록과 `eval/reports/` 에 남긴다.

- [ ] 첫 실행 흐름 전부: 키보드 켜기, 마이크 권한, 릴레이 QR, 직접 연결, 동기화 QR, 해 보기.
- [ ] **배포 전에 할 것(작업 D 리뷰):** ① Cargo 의존의 라이선스 목록이 앱에 없다 — `notices/cargo-licenses.txt`(`scripts/gen-licenses.sh` 가 만든다)를 「판 정보·라이선스」에 같은 자산으로 싣기 전에는 APK 를 배포하지 않는다. ② `SttProviderView`·`LlmProviderView` 의 `baseUrl` 은 평범한 `String` 이라 레코드 `toString` 에 주소가 그대로 찍힌다(userinfo·쿼리에 키를 넣은 주소면 키도). `check-ffi-sensitive` 의 낱말에 걸리지 않는 자리다 — 지금 그 레코드를 로그에 넣는 코드는 없지만, 넣지 않는 것을 리뷰가 본다.
- [ ] 화면(작업 D): 시스템 입력기 설정에서 돌아오면 「켜져 있어요」로 바뀌는지, 마이크 권한 「다시 묻지 않음」 뒤 앱 정보 단추, 키 칸이 있는 화면이 최근 앱 미리보기·화면 녹화에 검게 나오는지(`FLAG_SECURE`), 키를 저장한 뒤 칸이 비고 「키: 있음」, QR 화면의 카메라 권한 요청·거절 뒤 붙여넣기, 데스크톱·릴레이 화면의 QR 을 실제로 읽는지(작은 화면, 모아레), 「통합 처리 사용」 확인 뒤 키보드 위 줄이 릴레이 호스트로 바뀌는지, 설치된 앱 목록(런처 앱만), 기록 복사 뒤 클립보드 미리보기에 글이 보이지 않는지(13 이상), 진단 정보 공유 창, 앱별 언어 화면(13 이상)과 한국어·영어 전환, 「판 정보·라이선스」에서 ONNX Runtime 고지가 열리는지(큰 글이 느린지), 앱 아이콘.
- [ ] 여러 앱(카카오톡, Slack, Chrome 주소창과 본문, Gmail, 메모 앱)에서 받아쓰기·넣기, 프로필 자동 선택, 칩으로 바꾸기, `press_enter`.
- [ ] 비밀번호 칸(앱 로그인, 웹 로그인)에서 마이크가 꺼지는지, Chrome 시크릿 탭에서 기록에 남지 않는지.
- [ ] 키보드가 떠 있는 동안 포그라운드 서비스 없이 녹음이 되는지, 녹음 중 화면 끄기·앱 바꾸기의 취소, 처리 중 키보드 내려감 → 다음에 「입력」.
- [ ] 키보드의 「입력하지 못한 받아쓰기」 줄이 보이는 중에 앱이 `restartInput` 을 하는 경우(채팅 앱의 보내기 뒤 등) 줄이 바로 사라지는지, 그래도 받아들일 만한지.
- [ ] **릴리스 노트에 적을 것(D-75 작업 B):** ① 이미 쓰던 데스크톱 설정의 프로필에는 `match.android_package` 가 생기지 않는다(기본 YAML 은 새 설정 DB 의 처음 값일 뿐, D-27). 그래서 동기화로 그 프로필을 받은 Android 는 앱 매칭 없이 `default` 프로필을 쓴다 — 데스크톱에서 가져오기나 Android 프로필 화면(작업 D)으로 패키지를 더해야 한다. ② 이 판의 데스크톱을 새로 설치하면 기본 프로필에 `android_package` 가 저장되므로, 이 키를 모르는 옛 판 기기가 동기화로 받으면 모르는 키로 그 몫을 보류한다(D-71 「이 판이 모르는 값」). 모든 기기를 함께 올리라고 적는다.
- [ ] 키보드(작업 B): 시스템 입력기 목록에 「talkloft 받아쓰기」가 보이고 켜지는지, Compose 입력 뷰가 그려지는지(뷰 트리 소유자), 키보드를 여러 번 내렸다 올려도(`onCreateInputView` 반복) 그려지는지, 높이·창 인셋, hybrid 0.5초 손맛, 음량 고리, 지우기 반복, 「키보드 바꾸기」(API 28 이상은 앞 키보드, 아래는 고르기 창), 엔터의 보내기·검색 동작, 「앱 열기」, Silero 모델이 풀려 `vad_failed` 가 나지 않는지, 16 kHz 를 주지 않는 기기.
- [ ] 미리보기 띠(작업 C): `output.mode: preview` 프로필에서 띠가 마이크 자리에 뜨는지, 긴 결과의 띠 스크롤, 조각 누르기의 정리본 ↔ 원문, 「입력」·「버리기」, 띠가 열린 채 앱 바꾸기·키보드 내리기 → 다음에 「입력」, 띠가 열린 채 채팅 앱이 `restartInput` 을 하는 경우.
- [ ] 대기 화면의 까닭과 마이크 모양: ① 비행기 모드(와이파이도 끔)로 키보드를 열면 처음부터 마이크가 흐리고 「인터넷에 연결되지 않았어요」와 「설정 열기」가 보이는지, 「설정 열기」가 시스템 네트워크 설정을 여는지, 그 상태로 눌러도 녹음이 시작되는지(경고일 뿐), 비행기 모드를 끄면 키보드를 열어 둔 채 경고가 사라지는지. ② 처리 방식(릴레이·음성 인식)을 설정하지 않은 상태로 키보드를 열면 처음부터 흐린 마이크와 「음성 인식 서버를 먼저 설정해 주세요」·「앱 열기」가 보이는지. ③ 마이크 권한을 끈 채 열면 「마이크 권한이 필요해요」·「앱 열기」, 앱에서 권한을 준 뒤 키보드로 돌아오면 풀리는지. ④ 녹음 중 음량 고리가 원 **안쪽 가장자리**에 원 바탕과 다른 색(흰색 계열)으로 또렷이 보이고 말소리에 따라 두께가 바뀌는지, 조용할 때도 얇은 고리가 남는지, 가장 두꺼울 때도 가운데 그림(둥근 네모)을 가리지 않는지. 알림 줄(받아쓸 수 없는 까닭·「입력하지 못한 받아쓰기」·오류)이 떠 있을 때 원 아래 상태 글(「듣는 중 · 0:04」 등)이 잘리지 않고 읽히는지(큰 글꼴 포함. 시험 화면에서는 20 dp 중 16 dp 만 남아 아래가 잘린다), 알림이 없을 때 대기 안내가 두 줄로 접히면 둘째 줄이 보이는지. ⑤ 마이크 모양이 대기(마이크)·녹음(둥근 네모)·처리(점 셋)·받아쓸 수 없음(사선 그은 흐린 마이크)에서 다른지. 키보드는 지금 밝은 색만 쓴다(`MaterialTheme` 에 `colorScheme` 를 주지 않는다).
- [ ] 첫 실행의 「다음」과 지우기 확인: 키보드를 켜지 않고 키보드 단계에 오면 「다음」이 꺼져 있고 「건너뛰기」만 갈 수 있는지, 시스템 입력기 설정에서 켜고 돌아오면 「다음」이 켜지고 「건너뛰기」가 사라지는지(마이크 권한·처리 방식도 같게). 처리 방식 「직접 연결」을 펼친 긴 화면에서도 이전 · 건너뛰기 · 다음 줄이 화면 아래에 고정돼 보이는지(시스템 내비 막대와 겹치지 않는지). 기록 한 발화의 「삭제」와 사전 용어·치환 「삭제」가 확인 줄(빨간 「삭제」·「취소」)을 거치는지, 「취소」면 그대로 남는지. TalkBack 을 켜고 두 「삭제」를 두 번 탭했을 때 확인 물음이 읽히고, 초점이 사라지지 않고(누른 단추는 「사용 안함」으로 남는다) 다음 쓸기로 확인 줄의 「삭제」·「취소」에 닿는지. 첫 실행 마이크 단계에서 「권한 요청」으로 허락하면 그 자리에서 「다음」이 켜지는지, 동기화 단계에서 연결하면 「다음」이 켜지는지, 릴레이의 「통합 처리」를 바꾸거나 「연결 해제」를 하면 처리 방식 단계의 「다음」·「건너뛰기」가 그에 맞게 바뀌는지.
- [ ] 띠가 열린 동안 ↵(D-85): 카카오톡·Slack 에서 `output.mode: preview` 프로필로 받아쓴 뒤 띠가 열린 채 ↵ → 받아쓴 글이 칸에 들어가고 전송되지 않는지, 다시 ↵ → 전송되는지. `press_enter` 프로필은 첫 ↵ 에서 넣고 한 번만 전송되는지. 띠가 열린 동안 ⌫ 를 띠의 글 지우기로 알고 누르게 되는지(그렇다면 D-85 「⌫·␣ 의 경우」의 막는 안을 다시 연다).
- [ ] 키보드 접근성(TalkBack): 입력기 창에서 TalkBack 은 키를 「두 번 탭」이 아니라 「손가락을 떼면 입력」으로 누를 수 있으므로(설정·판에 따라 다름) 아래를 두 방식 모두로 본다. 마이크 단추를 눌러 받아쓰기를 시작하고 다시 눌러 끝내는지(읽는 이름 「받아쓰기」, 동작 「받아쓰기 시작」·「받아쓰기 끝내기」), 키보드 바꾸기·띄어쓰기·지우기·엔터가 기호가 아닌 이름으로 읽히고 두 번 탭으로 눌리는지, 녹음 상태(「준비하는 중」·「듣는 중」·「받아쓰는 중」)가 바뀔 때 한 번 읽히고 지난 시간은 매초 읽히지 않는지, 알림(넣지 못함 등)이 나타날 때 읽히는지, 비밀번호 칸에서 마이크가 「사용 안함」으로 읽히는지. 띠가 열린 동안 띠의 「입력」 단추와 ↵ 가 둘 다 「입력」으로 읽히는 것이 헷갈리는지(헷갈리면 ↵ 의 이름을 새 결정으로 다시 정한다. 지금 이름은 D-85 「결정」 3). 손가락으로는 띄어쓰기·키보드 바꾸기의 글자 양옆 가장자리까지 눌리는지. 키 높이는 44 dp 로 Android 접근성 권장 48 dp 보다 낮다(D-75 와이어프레임 몫, 패널 260 dp) — 누르기 어렵다는 말이 나오면 D-75 「키보드 모양」을 다시 연다.
- [ ] 선택 텍스트(작업 C): 여러 앱(메모, Gmail 본문, Chrome 본문)에서 글을 고르고 받아쓰면 선택이 지워지지 않고 그 뒤에 들어가는지(선택 표시는 풀린다), 기록의 「맥락으로 받아쓰기」, `getExtractedText` 를 주지 않는 앱에서도 선택 끝으로 접히는지, 접지 못한 경우 「입력 칸에 넣지 못했어요」, 비밀번호 관리자 앱(제외 앱)의 선택이 맥락에 들지 않는지.
- [ ] 통합 서버의 릴레이: 동기화 연결 흐름과 「릴레이」 화면의 단추로 잇고 받아쓰기가 그 릴레이를 거치는지, 동기화를 끊으면 릴레이가 함께 없어지는지.
- [ ] 집 밖 휴대폰 망에서 원격·클라우드·릴레이의 꼬리 지연, 릴레이에 닿지 않을 때 단계별 폴백.
- [ ] WorkManager 15분 주기가 실제로 얼마나 밀리는지.
- [ ] 동기화(작업 E): 데스크톱 「새 기기 연결」 QR 을 Android 로 읽어 붙고 첫 동기화(합치기·바꾸기)로 프로필·사전이 오는지, Android 의 「새 기기 연결」 QR 을 다른 기기로 읽는지, 연결 코드 복사 뒤 클립보드 미리보기에 글이 보이지 않는지(13 이상)와 1분 뒤 지워지는지(앱을 앞에 둔 채, 뒤로 보냈다 돌아온 뒤), 키보드를 띄울 때·사전을 고친 5초 뒤 다른 기기에 오는지, 기기 재부팅 뒤에도 주기 작업이 남는지, 해제된 기기의 홈 할 일, 다른 기기가 키를 바꾼 뒤 「동기화 키 복구」, 기록 몫을 켰을 때 다른 기기의 받아쓰기가 기록 화면에 오는지, 저사양 기기에서 복구 암호문구(Argon2id 64 MiB)가 걸리는 시간.
- [ ] D-72 작업 F 의 기기 평가(데스크톱 두 번 실행의 폭 안).
- [ ] Keystore 비밀: API 키를 넣고 앱을 끈 뒤 다시 열어 「있음」, 앱 데이터를 지운 뒤 「없음」, StrongBox 기기와 아닌 기기 각각 하나(`KeystoreSecretCipher` 는 감싼 꼴 파싱 밖에 JVM 시험이 없다).
- [ ] API 26·27 기기(또는 에뮬레이터 이미지, 사람이)에서 core 열기와 설정 읽기·쓰기 — 위 「ffi 바인딩」의 `reachabilityFence` 가 고쳐졌는지.
- [ ] TLS 검증기: 공인 인증서 서버(원격 STT·LLM·동기화)에 HTTPS 로 닿는지, 자체 서명·사설 CA 서버는 인증서 오류로 거절되는지, 사용자 CA 를 깐 기기에서도 거절되는지(위 「TLS 검증기」). core 상태가 `platform_tls` 로 떨어지지 않는지.
- [ ] 설정의 「백업」·기기 대 기기 전송(새 휴대폰으로 옮기기)에 talkloft 데이터가 따라가지 않는지.
- [ ] 릴리스 APK 서명·설치·같은 키로 업데이트(데이터가 남는지).
- [ ] **ONNX Runtime 고지:** APK 에 `libonnxruntime.so` 가 실리므로, microsoft/onnxruntime 태그 `v1.24.2`(판이 바뀌면 그 판)의 `LICENSE`(MIT)와 `ThirdPartyNotices.txt`(배포본에 정적으로 들어간 protobuf 등의 고지)를 앱 안 「정보」 화면에 넣는다. **AAR 에는 고지 파일이 없다**(원문을 얻는 자리는 저장소의 `THIRD_PARTY_NOTICES.md` 「ONNX Runtime」). **이 고지를 앱에 넣기 전에는 APK 를 배포하지 않는다** — 협업자 밖의 첫 사람(내부 테스터 포함)에게 건네는 것도 배포다. 작업 D 가 「판 정보·라이선스」 화면에 넣었다(위 「화면」) — 판을 올릴 때마다 사람이 기기에서 그 화면이 열리는지 보고, ONNX Runtime 판이 바뀌면 자산 두 파일·`THIRD_PARTY_NOTICES.md` 의 sha256·화면 문구의 판을 함께 바꾼다.

## 다음 작업이 더할 자리

| 작업 | 더하는 것 |
| --- | --- |
| D-72 C 후속 | 세션 겉면을 `RealFfiTest` 에(취소가 진행 중 HTTP 를 끊는지, `SessionListener` 가 던진 예외) — 파사드에 세션이 있고(D-75 작업 B), 원격 STT 제공자는 `SettingValue.Map` 으로 만들 수 있다(D-75 작업 D). |
| D-75 D 후속 | 프로필 `stt.remote` 만 있는 설정의 「STT 없음」 판정, Cargo 의존 라이선스 목록(`notices/cargo-licenses.txt`)을 앱에 싣기. 준비 상태의 동기화 줄은 작업 E 가 넣었다 |
| D-75 E 후속 | 동기화 상태가 바뀐 것을 열린 화면에 알리기(데스크톱 `SyncChanged` 의 자리 — 지금 동기화 화면은 누른 뒤에만, 홈은 앞에 올 때 다시 읽는다), 팩 가져오기가 생기면 「없는 팩」 줄에서 그 화면으로 |
