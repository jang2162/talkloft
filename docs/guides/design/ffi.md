# Android FFI (`talkloft-ffi`, D-72)

- 상태: 확정 (2026-11-26). 작업 B 구현(`crates/ffi`: `TalkloftCore` 의 설정 읽기·쓰기·API 키, 콜백, `SensitiveText`, `TalkloftError`, 생성 Kotlin, [판단 기록](../../superpowers/reports/2026-11-26-ffi-b.md)). Android 기본 설정 연결(후속 B2, [판단 기록](../../superpowers/reports/2026-11-26-ffi-b2.md))은 됐다. Android 빌드·TLS 검증기 초기화·JVM 시험(작업 E, [판단 기록](../../superpowers/reports/2026-11-26-android-build-e.md))도 됐다. 받아쓰기 세션(작업 C)·동기화 겉면(작업 D)은 아직이다.
- 관련 결정: [D-72](../../adr/d-72-android-ffi-boundary.md)(이 문서의 결정), [D-73](../../adr/d-73-cloud-stt-and-shared-routing.md)(`SttDisclosure`), [D-75](../../adr/d-75-android-ime-app.md)(Android 앱, 세션의 `record_history`), [D-70](../../adr/d-70-desktop-ui-languages.md)(문장 대신 `code`), [D-27](../../adr/d-27-settings-store.md)(쓰기 경로), [로그](logging.md), [설정](config.md), [저장소와 크레이트 구조](workspace.md)

Android IME(Kotlin)가 Rust 의 받아쓰기 파이프라인과 설정을 쓰는 유일한 길이다. 이 문서는 겉면(무엇이 FFI 를 건너는가), 그 겉면이 지키는 약속(내용·키가 Kotlin 로그로 새지 않음, 오류는 코드로), 바인딩을 만들고 낡음을 잡는 방법을 정한다. 무엇을 왜 그렇게 나눴는지는 D-72 가 정하고, 이 문서는 그 아래의 모양을 적는다.

## 자리

```mermaid
flowchart LR
    subgraph kotlin["Kotlin (Android 앱, D-75)"]
        app["IME · 설정 화면"]
        impl["SecretStore(Keystore) · HostInfo · LogSink(logcat) 구현"]
    end
    subgraph ffi["talkloft-ffi (crates/ffi)"]
        open["open_core()"]
        coreobj["TalkloftCore<br/>설정 읽기·쓰기 · API 키"]
        st["SensitiveText"]
        err["TalkloftError(code)"]
        logl["install_log_sink()"]
    end
    host["talkloft-host<br/>Host · 쓰기 경로 · Assembly · Secrets"]
    app --> open --> coreobj --> host
    impl -. 콜백 .-> coreobj
    impl -. 콜백 .-> logl
```

- 크레이트는 `crates/ffi/`(`talkloft-ffi`), `crate-type = ["cdylib", "staticlib", "lib"]` 다. Android 에는 `libtalkloft_ffi.so` 하나가 나간다.
- 의존은 host·config·store·core 와 UniFFI·tokio·tracing 이다. runtime·engine·platform·mcp·eval, keyring·cpal·Tauri·`tracing-appender`·gethostname 은 들이지 않는다(`scripts/check-forbidden-deps.sh` 의 `FFI_FORBIDDEN`). audio(`default-features = false`)는 세션을 만드는 작업 C 가 더한다.
- 공개 겉면에는 JNI·Android 타입이 없다. 이름은 플랫폼 중립이다(같은 크레이트로 Swift 바인딩을 만드는 길을 막지 않는다). 예외는 Android 로 빌드할 때만 있는 JNI 진입점 하나(아래 「Android TLS 초기화」)이고, UniFFI 겉면이 아니라 생성 바인딩에 나타나지 않는다.

## 겉면

UniFFI proc-macro 방식이다(`#[uniffi::export]`, `#[derive(uniffi::Record)]`, `uniffi::setup_scaffolding!()`). UDL 은 없다.

| 겉면 | Kotlin | 하는 일 |
| --- | --- | --- |
| `open_core(data_dir, secret_store, host_info)` | `suspend fun openCore(...)` | 데이터 폴더(`noBackupFilesDir/talkloft/data/`, D-72 「저장소」)를 열어 host 를 연다. 기록 DB·이 기기 ID·설정 DB(없으면 만들어 처음 값을 넣음). 설정 DB 를 읽지 못하면 `Storage { code: "settings_<까닭>" }` 이고 스스로 초기화하지 않는다 |
| `TalkloftCore.startup()` | 동기 | 열 때의 알림: 처음 만들었는가, 경고 키 경로, 키를 얻지 못한 제공자 |
| `TalkloftCore.device_id()` | 동기 | 이 기기 ID(ULID) |
| `profiles()`·`dictionary()`·`device_settings()` | 동기 | 설정 DB 에 저장된 값으로 만든 화면용 레코드(아래 「읽기」). 설정 DB 읽기 하나라 짧다 |
| `api_keys()` | `suspend` | LLM 제공자와 `stt.remote` 가 참조하는 키의 상태(있음·없음·읽지 못함). `SecretStore` 를 읽으므로(Keystore 복호화) 비동기다 |
| `set_setting(key_path, value)`·`remove_setting(key_path)` | `suspend` | 기기 설정 칸 하나 |
| `add_term`·`remove_term`·`put_replacement`·`remove_replacement` | `suspend` | 사전 |
| `add_profile(id, name?)`·`remove_profile`·`set_profile_key`·`remove_profile_key`·`set_default_profile` | `suspend` | 프로필 |
| `set_api_key(name, value)`·`delete_api_key(name)` | `suspend` | `keychain:<name>` 의 값을 `SecretStore` 에 쓰거나 지우고 구성을 다시 만든다. 넣기는 `SettingsWriteResult`, 지우기는 `ApiKeyDeleted { deleted, write }`(원래 없었으면 `deleted` 가 거짓, `write` 는 다시 만든 구성)를 돌려준다 |
| `SensitiveText` | 객체 | FFI 너머의 내용(아래) |
| `install_log_sink(sink, max_level)` | 동기 | 프로세스의 Rust 로그 출구(아래 「로그」) |
| `ffi_version()` | 동기 | 크레이트 판 |

콜백(Kotlin 이 구현한다):

| 콜백 | 메서드 | 약속 |
| --- | --- | --- |
| `SecretStore` | `get(name): String?`, `set(name, value)`, `delete(name): Boolean`. 실패는 `SecretStoreException.Failed(reason)` | runtime 의 `SecretStore` 와 같다. 없으면 `null`. `reason` 은 OS 사유이고 값을 넣지 않는다. Rust 는 받은 값을 바로 `SecretString` 으로 감싼다 |
| `HostInfo` | `deviceName()`, `platformName()` | 기기 이름은 이 기기를 처음 등록할 때 `device` 행의 이름이다(동기화 기기 목록). 플랫폼 이름은 로그에만 쓴다 |
| `LogSink` | `log(level, target, message)`. 실패는 `LogSinkException.Failed` | 받는 문장은 이미 가려진 것이다. 구현이 예외를 던지면 Rust 는 그 줄을 버린다(아래 「로그」) |

콜백에서 Kotlin 이 예외를 던지면 UniFFI 는 그 메서드의 반환이 `Result` 일 때만 `Err` 로 옮기고, 반환이 없으면 Rust 쪽에서 패닉한다(`Callback interface failure`, uniffi_core 0.33 `handle_callback_unexpected_error`). 그래서 `SecretStore`·`LogSink` 는 오류 타입을 둔다. `HostInfo` 는 열 때 한 번 부르는 값 읽기라 오류 타입이 없다 — 구현은 예외를 던지지 않는다(던지면 `openCore` 가 실패한다).

`SessionListener`(세션 진행)는 작업 C 가 더한다.

### 스레드와 비동기

- `TalkloftCore` 하나가 tokio 다중 스레드 런타임 하나를 든다(스레드 이름 `talkloft-ffi`). 설정 DB 쓰기·`SecretStore` 호출처럼 블로킹인 일은 그 런타임의 `spawn_blocking` 에서 돌고, `suspend` 메서드는 그 작업이 끝나기를 기다린다. Kotlin 은 어떤 메서드도 메인 스레드에서 블로킹으로 기다리지 않는다 — 동기 메서드는 설정 DB 읽기 하나짜리만 둔다.
- 비동기 내보내기는 `#[uniffi::export(async_runtime = "tokio")]` 다. 작업 C·D 의 네트워크(reqwest)도 같은 런타임 위에서 돈다.
- `TalkloftCore` 가 버려질 때 런타임은 기다리지 않고 끈다(`shutdown_background`). Kotlin 이 마지막 참조를 어느 스레드에서 놓든 패닉하지 않게 하려는 것이다. 진행 중이던 블로킹 작업(설정 쓰기)은 끝까지 돈다 — 쓰기 경로는 트랜잭션이라 중간에 끊겨도 반쯤 쓴 값이 남지 않는다.

### 읽기

레코드는 내용이 아닌 것만 싣는다. 사전 용어·치환은 사용자 파일이라 가리지 않는다(config.md 와 같은 기준).

| 레코드 | 칸 |
| --- | --- |
| `ProfileView` | `id`, `name`(없으면 `id`), `enabled`, `style`(말투), `isDefault` |
| `DictionaryView` | `terms`, `replacements`(`pattern`·`to`·`regex`·`particles`) |
| `DeviceSettingsView` | `sttMode`(`local`·`remote_first`·`remote_only`), `sttRemote`, `sttLanguage`, `llmChain`, `uiLanguage` |
| `ApiKeyView` | `name`, `source`(`KEYCHAIN`·`ENV`), `providers`, `state`(`PRESENT`·`MISSING`·`UNREADABLE`) |

- 프로필 지시문(`llm.instructions`, 프롬프트 사용자 층)은 내용이라 읽기에 싣지 않는다. D-75 첫 판의 프로필 화면은 지시문을 고치지 않는다.
- 키 상태 「읽지 못함」의 OS 사유는 Rust 로그에만 남긴다(`warn`). `env:` 참조는 Android 에서 늘 「없음」이다.
- 전송 표시 `SttDisclosure`(D-73)는 D-73 작업 E 가 이 읽기 옆에 레코드로 더한다. 이 작업은 자리만 비워 둔다.

### 쓰기

- 모든 쓰기는 host 의 쓰기 경로 하나(`Host::write_settings(Edit::Screen(..))`: 쓰기 잠금 → 다시 읽기 → 얹기 → 전체 검증 → 커밋 → 실행 중 구성 교체)를 지난다. 데스크톱 설정 화면의 한 칸과 같은 길이라 변경 기록을 남기지 않는다(config.md 「쓰기 경로」).
- 결과 `SettingsWriteResult` 는 `applied`(실행 중 구성을 바꿨는가), `assemblyCode`(못 바꿨으면 그 까닭 코드), 경고 키 경로, 키 문제 제공자다. `applied` 가 거짓이어도 값은 이미 커밋됐다.
- 칸 값은 `SettingValue`(`Null`·`Bool`·`Integer`·`Number`·`Text`·`TextList`)다. 키 경로는 점 경로(`stt.language`, 프로필은 본문 기준 `llm.style`)다.
- **ffi 가 거절하는 칸**(아무것도 쓰지 않고 `Config { code, keyPath }`). 그 칸 자신과 그 아래뿐 아니라 **조상**도 거절한다 — `history` 를 통째로 지우거나 `logging` 을 `Null` 로 쓰면 그 아래의 데스크톱 전용 칸까지 바뀌기 때문이다. 빈 경로(파일 최상위)는 ffi 가 보지 않고 쓰기 경로가 `not_a_key` 로 거절한다.

    | 칸 | `code` | 까닭 |
    | --- | --- | --- |
    | 기기 `hotkeys` 아래 전부 | `desktop_only` | Android 에는 전역 단축키가 없다(D-72 「저장소」) |
    | 기기 `logging.content_debug_until` | `desktop_only` | 내용 디버그 모드는 Android 첫 판에서 켜지지 않는다(D-72 「로그」) |
    | 기기 `history.keep_recent_audio`·`history.keep_audio` | `desktop_only` | 보관 오디오·디버그 WAV 는 Android 첫 판에 없다 |
    | 프로필 `hotkey`·`output` 아래 | `desktop_only` | 전용 단축키·출력 방식은 데스크톱 전용 키다 |
    | 프로필 `llm.instructions`(조상 `llm` 포함) | `content_field` | 지시문은 내용이다. `SettingValue.Text` 는 `data class` 라 `toString` 이 값을 찍는다. 고치는 겉면이 필요해지면 `SensitiveText` 로 받는 메서드를 따로 둔다 |

  읽기만 하지 않는 키(단축키 등)도 스키마에는 남는다. 동기화로 받은 프로필의 전용 단축키는 Android 가 검증하지 않는다(D-72, `Platform::Android` 의 검증 — 아래 「플랫폼과 Android 기본 설정」).

### 오류

`TalkloftError` 하나다. 갈래와 기계용 `code` 만 싣고 문장은 싣지 않는다 — 화면 문구는 Kotlin 이 코드로 고르고(D-70 「백엔드는 문장 대신 구조를 넘긴다」), Rust 오류 문장은 Rust 로그(`warn`, 대상 `talkloft_ffi::error`)에만 남긴다. 받아쓴 내용·선택 텍스트·API 키는 어느 갈래에도 없다. Kotlin 예외의 `message` 는 UniFFI 가 필드로 만든다(`code=…, keyPath=…`).

| 갈래 | `code` (작업 B 가 내는 것) |
| --- | --- |
| `Config { code, keyPath }` | `invalid`(바꾼 뒤 전체 검증 실패, `keyPath` 는 첫 오류 칸), `not_a_key`·`not_a_map`·`not_a_list`, `no_profile`·`profile_exists`, `no_replacement`·`replacement_exists`, `rejected`, `unknown_change`, `desktop_only`, `content_field`, `empty_key`·`empty_key_name`, 구성 오류 `unknown_llm_provider`·`llm_provider`·`unknown_remote_stt`·`remote_stt` |
| `Storage { code }` | `settings_corrupt`·`settings_too_new`·`settings_upgrade_failed`·`settings_invalid`·`settings_too_old`(열 때 설정 DB 를 읽지 못함), `settings_unreadable`·`settings_db`(쓰기 때), `data_dir`, `history_db`, `device_id` |
| `Auth { reference }` | `reference` 는 `keychain:<이름>`·`env:<이름>`. 저장소가 실패했거나 키가 없다 |
| `Network { kind }`·`NotReady { reason }`·`Sync { code }`·`Cancelled` | 작업 C·D 가 채운다 |
| `Internal { code }` | `panic`(잡힌 패닉 — 그 `TalkloftCore` 는 다시 연다), `cancelled_task`, `runtime`, `no_settings_db`, `log_sink_installed`, `tls_not_initialized`(Android 에서 아래 TLS 초기화 없이 `open_core`) |

- 설정 검증 진단의 한국어 문장(config 크레이트)은 넘기지 않는다. 데스크톱 화면처럼 문장을 보일 자리가 생기면 그때 `code` 를 더한다(D-70 의 범위와 같은 생각).
- 패닉은 UniFFI 가 잡아 Kotlin 예외로 바꾼다. ffi 산출물은 `panic = "unwind"` 를 유지한다(워크스페이스 프로필에 `panic = "abort"` 를 두지 않는다).

## `SensitiveText`

D-72 의 핵심 약속이다: **받아쓴 내용이 Kotlin 쪽에서도 `toString`·로그로 새지 않는다.**

- UniFFI 레코드는 Kotlin `data class` 가 되고 그 `toString()` 은 모든 필드를 찍는다. 그래서 내용(받아쓴 글, 선택 텍스트 맥락, 사람이 고친 글, 읽은 QR 글자)은 레코드의 `String` 필드로 건너지 않고 객체 `SensitiveText` 로 건넌다. Kotlin 에서는 핸들이라 `toString()` 이 `dev.talkloft.ffi.SensitiveText@…` 이다.
- 메서드: `expose(): String`(꺼내는 유일한 길), `charLen(): UInt`(유니코드 스칼라 값 수, 로그에 남겨도 됨), `isEmpty()`. 생성자 `SensitiveText(value)` 는 Kotlin 이 내용을 Rust 로 넘길 때 쓴다. Rust 는 받자마자 core 의 `Sensitive<String>` 으로 옮긴다.
- Rust 쪽 `Debug` 는 core `Sensitive` 와 같은 `<redacted len=N>` 이다. Rust 의 `Display`·`Debug` 를 UniFFI 로 내보내지 않는다(`#[uniffi::export(Debug)]` 금지) — 내보내면 Kotlin `toString` 이 내용을 찍는다. 검사 스크립트가 막는다.
- Kotlin 은 입력하는 자리(`commitText`)와 화면에 보이는 자리에서만 `expose()` 를 부른다. 그 값을 로그·예외 메시지·분석 이벤트에 넣지 않는 것은 앱 코드의 몫이다(D-75 리뷰).
- 내용이 아닌 것(프로필 이름, 사전 용어, 앱 패키지 이름, 상태 코드)은 평범한 `String` 이다.
- **API 키**는 `SecretStore` 콜백과 `set_api_key` 의 인자로만 `String` 으로 건넌다. 레코드 필드에 싣지 않으므로 `toString` 으로 새지 않는다. Rust 는 받자마자 `SecretString` 으로 감싸고, 키 상태는 값을 싣지 않는다.

## 로그

- `install_log_sink(sink, max_level)` 이 프로세스 전역 `tracing` 구독자를 건다. 한 프로세스에 한 번이다 — 두 번째는 `Internal { code: "log_sink_installed" }`. `max_level` 보다 자세한 줄은 버린다. 릴리스 기본은 `INFO` 다(D-72).
- `LogSink.log` 가 실패하면(Kotlin 예외) 그 줄을 버린다. 로그 실패를 다시 로그로 내면 같은 출구로 돌아오므로 내지 않는다. 로그는 설정 쓰기·tokio 작업 가운데서도 나가므로 출구의 실패가 그 일을 죽이지 않게 한다.
- 한 줄은 `message` 뒤에 나머지 필드를 `이름=값` 으로 붙인 것이다. 값은 그 타입의 `Debug` 그대로라 `Sensitive` 는 이미 `<redacted len=N>` 이다. 대상(`target`)은 Rust 모듈 경로(`talkloft_host::assembly` 등)다.
- 데스크톱의 내용 디버그 모드(logging.md)는 이 출구에 없다 — `logging.content_debug_until` 을 읽지 않고, 그 키는 쓰기에서 거절한다. 파일 로그도 없다(파일 appender 는 runtime 몫이다).

## 플랫폼과 Android 기본 설정

- **ffi 는 host 를 늘 `Platform::Android` 로 연다**(`HOST_PLATFORM`). 빌드 대상과 상관없다 — 데스크톱에서 돌리는 `cargo test -p talkloft-ffi` 도 Android 기본 설정과 Android 검증을 본다.
- 새 설정 DB 의 처음 값은 `crates/config/defaults/config.android.yaml` 이다(`defaults::default_text(_, Platform::Android)`). 칸마다 출처를 주석으로 단다. STT 방식 원격뿐(`remote_only`)·전역 단축키 없음·이 기기 모델 제공자 칸 없음은 Android 의 앱 내장 기본값(`Config::for_platform(Platform::Android)`)과 같아 저장하지 않으므로, 기기 설정에는 LLM 칸만 저장된다. 프로필·사전은 데스크톱과 같은 기본 파일이다(프로필은 동기화된다).
- Android 검증(`talkloft-config` `validate`, [설정](config.md) 「config.yaml」)은 이 기기 STT 모델(`stt.default`·프로필 `stt.provider`)과 전역·프로필 전용 단축키(표기·입력 키·겹침)를 보지 않고, 원격 방식에 원격 ID 가 없어도 오류로 보지 않는다. 원격이 없는 첫 실행은 받아쓰기를 시작할 때 「STT 가 없음」으로 막는다(D-75). 프로필의 `stt.mode: local` 도 검증이 아니라 시작할 때 `no_local_stt` 로 막는다(D-73).
- 프로필 앱 매칭과 선택 텍스트 제외 앱은 Android 에서 아직 아무것도 맞추지 않는다 — Android 의 키(`match.android_package`·`context.exclude_apps.android_package`)는 D-75 작업 B 가 더한다. 그 전에는 전용 단축키와 `default` 로만 프로필을 고른다.
- 아직 스키마에 없는 Android 기본값(`pipeline.mode: steps`(D-74), `context.exclude_apps.android_package`(D-75))은 그 키를 더하는 작업이 이 파일에 함께 더한다.

## Android TLS 초기화

reqwest 0.13 의 `rustls` 기능은 서버 인증서 검증에 `rustls-platform-verifier`(워크스페이스 판 0.7.1, reqwest 가 끌어오는 것과 같은 판)를 쓴다. 이 검증기는 Android 에서 JVM 의 `Context`·클래스 로더를 거쳐 Kotlin 구성 요소(`org.rustls.platformverifier.CertificateVerifier`, aar)를 부르므로, 첫 TLS 연결 전에 초기화해야 한다 — 안 하면 검증기 안에서 패닉한다(D-72 「확인할 것」).

- `crates/ffi/src/android.rs`(`#[cfg(target_os = "android")]`)가 JNI 함수 `Java_dev_talkloft_android_bridge_PlatformTls_nativeInit(env, class, context)` 를 내보낸다. 몸은 `rustls_platform_verifier::android::init_with_env` 하나이고, JNI 오류·패닉은 jni 0.22 의 `ThrowRuntimeExAndDefault` 로 Kotlin `RuntimeException` 이 된다(패닉이 JNI 경계를 넘지 않는다). 두 번째 호출부터는 검증기가 처음 값을 그대로 쓴다.
- UniFFI 는 `jobject` 를 나르지 못하므로 이것만 UniFFI 겉면 밖이다. 짝인 Kotlin 은 `apps/android` 의 `dev.talkloft.android.bridge.PlatformTls`(android.md 「TLS 검증기」) — 그 클래스의 패키지·이름을 바꾸면 Rust 함수 이름도 바꾼다.
- **`open_core` 는 Android 에서 초기화가 안 됐으면 `Internal { code: "tls_not_initialized" }` 로 거절한다.** 네트워크 요청 가운데 패닉하는 대신 열 때 막는다. 호스트 빌드(macOS·Linux 시험)에는 이 검사가 없다.
- Android 전용 의존(`jni` 0.22·`rustls-platform-verifier`)은 `[target.'cfg(target_os = "android")'.dependencies]` 에 둔다. 이 코드는 호스트 clippy 가 보지 못하므로 CI `android` 잡이 `cargo ndk -t arm64-v8a clippy -p talkloft-ffi` 를 따로 돈다.
- 믿는 CA 는 Android 의 기본 `TrustManager` 가 정한다 — 앱의 네트워크 보안 설정을 따르고, 이 앱은 시스템 CA 만 믿는다(사설 CA 안내는 android.md 「TLS 검증기」).

## 바인딩 생성

- 생성기는 워크스페이스 안 실행 파일 `uniffi-bindgen`(`crates/ffi/src/bin/`)이다. 런타임과 같은 판의 `uniffi` 로 만들어야 체크섬이 맞는다. 판은 워크스페이스 `[workspace.dependencies]` 의 `uniffi = "=0.33.0"` 하나로 고정한다.
- 생성기는 `bindgen` 기능 뒤에 있다(`required-features`). uniffi 의 `cli`·`cargo-metadata` 기능(clap·cargo_metadata 등)이 Android 라이브러리 빌드에 끼지 않게 하려는 것이다. 그래서 워크스페이스의 uniffi 는 `default-features = false` 이고 ffi 는 `macro-scaffolding`·`tokio` 만 켠다. `cargo-metadata` 는 라이브러리 방식 생성이 `uniffi.toml`(패키지 이름)을 찾는 데 쓰므로 `bindgen` 이 켠다. 기본 빌드에 남는 `camino` 는 proc-macro(`uniffi_macros`)의 빌드 때 의존이라 `.so` 에 링크되지 않는다. 그래서 D-72 가 적은 `cargo run -p talkloft-ffi --bin uniffi-bindgen` 에 `--features bindgen` 이 붙는다.
- 다시 만드는 명령은 `scripts/gen-ffi-bindings.sh` 하나다: 호스트용 `cdylib` 를 빌드하고 라이브러리 방식(`generate --library`)으로 `crates/ffi/bindings/kotlin/` 를 지우고 다시 만든다. 패키지는 `crates/ffi/uniffi.toml` 의 `dev.talkloft.ffi` 다. 같은 파일의 `java_8_compatible = true` 는 생성 Kotlin 이 `java.lang.ref.Reference.reachabilityFence`(API 28)를 부르지 않게 한다 — Android minSdk 26 에서 lint `NewApi` 오류이고 API 26·27 기기에서 `NoSuchMethodError` 다. 대신 volatile 필드(`reachabilityFenceWorkaround`)를 바꾸고, Cleaner 는 늘 JNA 쪽이다. `android = true` 는 JVM 호스트 시험을 깨므로 쓰지 않는다. `--no-format` 으로 ktlint 가 깔린 머신과 아닌 머신의 결과를 같게 한다.
- 생성 Kotlin 은 커밋한다. Rust 의 문서 주석도 생성 파일에 들어가므로 주석만 고쳐도 다시 만들어 함께 커밋한다(`bindings.ts` 와 같은 규칙). Android 앱(D-75)은 이 폴더를 Gradle 소스로 가져다 쓴다.
- uniffi 판을 올릴 때: 워크스페이스 판을 바꾸고, 바인딩을 다시 만들고, 생성 Kotlin 의 꼴이 바뀌었으면 검사 스크립트가 여전히 필드를 읽는지(아래 구분력 확인) 본다.

## 검사

CI 의 `ffi-bindings` 잡(macOS)이 다음을 돈다.

1. `scripts/gen-ffi-bindings.sh` 뒤 `git diff --exit-code -- crates/ffi/bindings/kotlin` 과 추적하지 않는 파일 없음 — 커밋한 바인딩이 낡았으면 실패한다.
2. `scripts/check-ffi-sensitive.sh` — 생성 Kotlin 에서 내용이 평범한 `String` 으로 새는 자리를 막는다.
3. 그 바인딩으로 호스트 라이브러리를 부르는 JVM 시험(아래 「시험」의 `RealFfiTest`).

`check-ffi-sensitive.sh` 가 **막는 것**:

- 레코드·열거 갈래(Kotlin `data class`)와 오류 갈래(`class X(...) : …Exception()`)의 필드 가운데 **글자를 담는 타입**이고 이름의 낱말이 내용을 뜻하는 목록 낱말 — `text`·`transcript`·`prompt`·`selection`·`raw`·`final`(D-72) — **로 시작하는** 것. 둘 다 Kotlin 이 필드를 그대로 찍는 자리다(`toString()`, 예외 `message`).
    - 글자를 담는 타입: 타입 어디든 `kotlin.String`·`kotlin.ByteArray` 를 품는 것 — nullable, 중첩 `List`(`List<List<String>>`), `Map` 의 키·값, 그리고 그것을 가리키는 UniFFI 사용자 타입(`typealias Transcript = kotlin.String`, 같은 파일에서 찾는다). `textLen: UInt` 처럼 품지 않는 필드는 보지 않는다.
    - 이름은 camelCase 낱말로 나눠 본다: `finalText` → `final`·`text`, `rawPrompt` → `raw`·`prompt`. 낱말이 목록 낱말로 **시작하면** 걸리므로 복수형(`selections`)·파생형(`transcription`, `prompted`, `texture` 같은 우연한 겹침도)이 걸린다. 겹침으로 걸리면 이름을 바꾼다.
- `SensitiveText` 클래스가 `toString`·`equals`·`hashCode` 를 덮어쓰는 것. Rust 의 `Display`·`Debug`·`Eq`·`Hash` 를 UniFFI 로 내보내면 생긴다. `toString` 은 내용을 찍고, `equals`·`hashCode` 는 찍지는 않지만 내용 비교·해시를 Kotlin 에 연다(예: 같은 글인지 맞혀 보기, 해시를 로그에 남기기).

**보지 않는 것** — 이름으로 고른 목록이라 리뷰를 대신하지 않는다(금지 의존 검사와 같은 한계):

- 목록 낱말로 시작하지 않는 이름의 내용 필드(`body`, `content`, `note`, `value`, `selectedText` 의 `selected` 등). 그래서 내용을 담을 수 있는 `SettingValue.Text` 로 내용 칸(`llm.instructions`)을 받지 않도록 ffi 가 거절한다.
- 이름은 무해한데 **타입이 내용인** 필드(내용을 담은 레코드를 `entry` 같은 이름으로 싣는 것), 그리고 다른 파일에 정의된 사용자 타입. 레코드 타입 자체가 무엇을 뜻하는지는 리뷰가 본다.
- 함수 인자·반환값의 `String`(Kotlin 이 그 값을 로그에 넣는지는 앱 코드 몫).
- Kotlin 앱 코드가 `expose()` 한 값을 로그·예외에 넣는 것(D-75 리뷰).
- 일반 `class`(오류 갈래가 아닌 것)의 필드 — UniFFI 가 내는 공개 일반 클래스는 객체 핸들뿐이라 필드가 없다.
- 검사는 생성 Kotlin 의 꼴(`data class X (` 다음 줄마다 ``var `이름`: 타입``)에 기댄다. uniffi 판을 올려 꼴이 바뀌면 아래 실증으로 다시 본다.

검사를 고치거나 uniffi 판을 올린 뒤에는 생성물 사본에 걸려야 할 필드(`transcription: String`, `texts: List<List<String>>`, `rawText: ByteArray`, `finalText: Transcript`)와 `SensitiveText` 의 `equals` 를 넣어 실패하는지 본다(판단 기록의 구분력 표).

목록을 고치려면 스크립트의 `WORDS` 와 이 절을 함께 고친다. 내용 낱말과 겹치는 이름을 내용이 아닌 `String` 필드에 쓰고 싶으면 예외 목록을 두지 않고 이름을 바꾼다.

## 시험

- `cargo test -p talkloft-ffi`: ffi 를 Rust 라이브러리로 부른다. 임시 데이터 폴더와 가짜 콜백(`SecretStore`·`HostInfo`·`LogSink`)을 쓰고 키체인·네트워크·실제 데이터 폴더를 건드리지 않는다. 여는 것(폴더·기기 ID·기기 이름), 읽기, 쓰기 경로와 실행 중 구성 교체, 거절 코드, API 키 넣기·지우기·상태(저장소 실패는 「읽지 못함」), 값이 상태·오류에 나가지 않음, `SensitiveText` 의 `Debug`, 로그 출구가 내용을 가림, 처음 값이 Android 기본 설정(원격뿐·단축키 없음·이 기기 모델 칸 없음)임, Android 기본 YAML 이 Android 규칙으로는 통과하고 데스크톱 규칙으로는 세 자리에서만 걸림(`android_defaults_pass_only_under_android_rules`)을 본다.
- Kotlin/JVM(D-72 사용자 결정 5): `apps/android` 의 `:core-bridge` 단위 시험 `RealFfiTest` 가 생성 바인딩과 JNA 로 호스트용 `libtalkloft_ffi.dylib`/`.so` 를 불러 한국어·이모지·결합 문자·긴 글의 왕복, 빈 글, 오류 갈래(`Config`·`Storage`·`Auth`), 코루틴 취소, 콜백(`SecretStore`·`LogSink`)이 던진 Kotlin 예외, 닫은 객체, `SensitiveText`, 파사드 시나리오 표를 본다(목록은 android.md 「시험」). CI 는 `ffi-bindings` 잡이 바인딩을 다시 만든 그 라이브러리로 돈다: `./gradlew :core-bridge:testDebugUnitTest -Ptalkloft.hostFfiDir=target/debug`. 바인딩과 라이브러리의 체크섬이 어긋나도 여기서 실패한다.
- 세션(작업 C)이 생기면 같은 시험에 세션 겉면(진행 중 HTTP 를 끊는 취소, `SessionListener` 콜백 예외)을 더한다.

## 다음 작업이 더할 자리

| 작업 | 더하는 것 |
| --- | --- |
| C | audio 를 더한 뒤 Android 빌드가 그대로 도는지(`scripts/build-android-ffi.sh`, ONNX Runtime `.so` 를 크기 표에), `RealFfiTest` 에 세션 겉면, `DictationSession`(`start` 의 선택 칸 `record_history`, D-75), `SessionListener`, `report_insert`, audio 의존, `NotReady`·`Network`·`Cancelled` 갈래 채우기, 원격·클라우드 STT 가 하나도 없을 때와 그 프로필의 방식이 local 일 때 start 를 NotReady { reason }(no_stt·no_local_stt)로 막기(D-75 「시작할 때 막는 것」, B2 가 설정 검증에서 뺀 자리) |
| D | 동기화 겉면, `Sync` 갈래 |
| D-73 E | 읽기 옆의 `SttDisclosure` 레코드 |
