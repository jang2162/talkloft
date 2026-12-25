# Android FFI (`talkloft-ffi`, D-72)

- 상태: 확정. 이 문서의 겉면은 모두 구현돼 있다(`crates/ffi`, 생성 Kotlin, Android 빌드).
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
        coreobj["TalkloftCore<br/>설정 읽기·쓰기 · API 키 · report_insert · report_preview"]
        sess["DictationSession<br/>feed · finish · cancel"]
        draft["PreviewDraft<br/>segments · toggle · text"]
        st["SensitiveText"]
        err["TalkloftError(code)"]
        logl["install_log_sink()"]
    end
    host["talkloft-host<br/>Host · 쓰기 경로 · Assembly · Secrets · 원격 STT 체인"]
    audio["talkloft-audio<br/>(capture 끔)<br/>StreamResampler · ChunkSegmenter"]
    app --> open --> coreobj --> host
    coreobj -- start_dictation --> sess
    sess -- 결과의 preview --> draft
    sess --> audio
    sess --> host
    impl -. 콜백 .-> coreobj
    impl -. 콜백 .-> logl
    impl -. SessionListener .-> sess
```

- 크레이트는 `crates/ffi/`(`talkloft-ffi`), `crate-type = ["cdylib", "staticlib", "lib"]` 다. Android 에는 `libtalkloft_ffi.so` 하나가 나간다.
- 의존은 host·config·store·core·audio(`default-features = false`: 녹음 `capture` 없이 조각 나누기·리샘플링·VAD 만) 와 UniFFI·tokio·tracing 이다. runtime·engine·platform·mcp·eval, keyring·cpal·Tauri·`tracing-appender`·gethostname 은 들이지 않는다(`scripts/check-forbidden-deps.sh` 의 `FFI_FORBIDDEN`). eval 은 시험(dev-dependency)에서만 매니페스트를 읽으려고 쓴다 — 검사는 normal·build 의존만 본다.
- audio 가 Silero VAD(vad-rs → `ort`)를 들이므로 Android 산출물에는 ONNX Runtime(`libonnxruntime.so`)이 함께 나간다(아래 「ONNX Runtime」).
- 공개 겉면에는 JNI·Android 타입이 없다. 이름은 플랫폼 중립이다(같은 크레이트로 Swift 바인딩을 만드는 길을 막지 않는다). 예외는 Android 로 빌드할 때만 있는 JNI 진입점 하나(아래 「Android TLS 초기화」)이고, UniFFI 겉면이 아니라 생성 바인딩에 나타나지 않는다.

## 겉면

UniFFI proc-macro 방식이다(`#[uniffi::export]`, `#[derive(uniffi::Record)]`, `uniffi::setup_scaffolding!()`). UDL 은 없다.

| 겉면 | Kotlin | 하는 일 |
| --- | --- | --- |
| `open_core(data_dir, secret_store, host_info)` | `suspend fun openCore(...)` | 데이터 폴더(`noBackupFilesDir/talkloft/data/`, D-72 「저장소」)를 열어 host 를 연다. 기록 DB·이 기기 ID·설정 DB(없으면 만들어 처음 값을 넣음). 설정 DB 를 읽지 못하면 `Storage { code: "settings_<까닭>" }` 이고 스스로 초기화하지 않는다 |
| `TalkloftCore.startup()` | 동기 | 열 때의 알림: 처음 만들었는가, 경고 키 경로, 키를 얻지 못한 제공자 |
| `TalkloftCore.device_id()` | 동기 | 이 기기 ID(ULID) |
| `profiles()`·`dictionary()`·`device_settings()` | 동기 | 설정 DB 에 저장된 값으로 만든 화면용 레코드(아래 「읽기」). 설정 DB 읽기 하나라 짧다 |
| `api_keys()` | `suspend` | LLM 제공자와 `stt.remote` 가 참조하는 키의 상태(있음·없음·읽지 못함·다른 서버·앱이 쓰는 이름·릴레이 토큰 읽지 못함). 「다른 서버」는 릴레이 토큰을 받은 서버가 아닌 주소를 쓰는 것이고 `otherServerProviders` 가 그 제공자다([D-93](../../adr/d-93-bind-relay-token-to-server.md)). `SecretStore` 를 읽으므로(Keystore 복호화) 비동기다 |
| `set_setting(key_path, value)`·`remove_setting(key_path)` | `suspend` | 기기 설정 칸 하나 |
| `add_term`·`remove_term`·`put_replacement`·`remove_replacement` | `suspend` | 사전 |
| `add_profile(id, name?)`·`remove_profile`·`set_profile_key`·`remove_profile_key`·`set_default_profile` | `suspend` | 프로필 |
| `set_vad_model(path?)` | 동기 | Silero VAD 모델 파일 경로(아래 「받아쓰기 세션」) |
| `start_dictation(request, listener)` | `suspend` | 받아쓰기 하나를 시작해 `DictationSession` 을 돌려준다 |
| `report_insert(utterance_id, result)` | `suspend` | `commitText` 결과를 기록에 알린다 |
| `report_preview(utterance_id, draft, result, preview_ms)` | `suspend` | 미리보기 띠를 닫은 결과(`INSERTED`·`FAILED`·`DISCARDED`)를 기록에 알린다(아래 「미리보기 띠」) |
| `pipeline_settings()` | 동기 | 기기 설정 `pipeline`(처리 방식, 쓸 릴레이, 연결한 릴레이 목록. 토큰 없음, 아래 「릴레이」) |
| `connect_relay(relay_id, uri: SensitiveText)`·`disconnect_relay(relay_id)` | `suspend` | 연결 URI 로 릴레이 연결(토큰은 `SecretStore` 에만), 끊기(아래 「릴레이」) |
| `check_relay(relay_id)` | `suspend` | 연결 확인 `/v1/info` 한 번(누를 때만, 규칙 11) |
| `pipeline_disclosure(profile_id, check?)` | 동기 | 통합 처리 전송 표시(host `PipelineDisclosure`) |
| `stt_disclosure(profile_id?)` | 동기 | STT 전송 표시(host `SttDisclosure`, 아래 「읽기」) |
| `check_stt(remote?)` | `suspend` | 원격 STT 연결 확인 한 번(누를 때만, 규칙 11). 결과 `SttCheckView { code, status? }`(아래 「설정 화면」) |
| `language_settings()`·`set_dictation_language(primary, mixed)` | 동기·`suspend` | 받아쓰기 언어(사전 몫 `language`, D-76)와 고를 수 있는 팩 |
| `history(limit)`·`history_detail(id)`·`delete_history(id)`·`save_correction(id, text)` | `suspend` | 기록 화면(D-72 「기록」, 아래 「설정 화면」) |
| `diagnostics_settings()` | `suspend` | 진단 정보의 설정 사본(가림) |
| `sync_status()`·`sync_connect(input)`·`sync_connect_recovery(link, passphrase)`·`sync_leave_flow()`·`sync_preview_first()`·`sync_first(mode)`·`sync_now()`·`sync_on(trigger)`·`sync_set_scope(scope, enabled)`·`sync_set_recovery(passphrase)`·`sync_link_code()`·`sync_devices()`·`sync_revoke(device_id)`·`sync_rotate_key(passphrase?)`·`sync_recover_key(passphrase)`·`sync_relay_offer()`·`sync_use_relay(relay_id)`·`sync_shared_relays()`·`sync_relay_in_use()`·`sync_disconnect(force)` | 상태·흐름 기다림 풀기는 동기, 나머지 `suspend` | 동기화(host `SyncDriver`, 아래 「동기화」). 동기화 키가 든 글자와 복구 암호문구는 `SensitiveText` |
| `set_api_key(name, value)`·`delete_api_key(name)` | `suspend` | `keychain:<name>` 의 값을 `SecretStore` 에 쓰거나 지우고 구성을 다시 만든다. 넣기는 `SettingsWriteResult`, 지우기는 `ApiKeyDeleted { deleted, write }`(원래 없었으면 `deleted` 가 거짓, `write` 는 다시 만든 구성)를 돌려준다 |
| `SensitiveText` | 객체 | FFI 너머의 내용(아래) |
| `PreviewDraft` | 객체 | 미리보기 띠의 조각과 조각별 원문 되돌리기. 받아쓰기 결과가 싣고, 생성자 `PreviewDraft(output, input)` 은 세션 밖(계약 표)에서 쓴다 |
| `install_log_sink(sink, max_level)` | 동기 | 프로세스의 Rust 로그 출구(아래 「로그」) |
| `ffi_version()` | 동기 | 크레이트 판 |

콜백(Kotlin 이 구현한다):

| 콜백 | 메서드 | 약속 |
| --- | --- | --- |
| `SecretStore` | `get(name): String?`, `set(name, value)`, `delete(name): Boolean`. 실패는 `SecretStoreException.Failed(reason)` | runtime 의 `SecretStore` 와 같다. 없으면 `null`. `reason` 은 OS 사유이고 값을 넣지 않는다. Rust 는 받은 값을 바로 `SecretString` 으로 감싼다 |
| `HostInfo` | `deviceName()`, `platformName()` | 기기 이름은 이 기기를 처음 등록할 때 `device` 행의 이름이다(동기화 기기 목록). 플랫폼 이름은 로그에만 쓴다 |
| `LogSink` | `log(level, target, message)`. 실패는 `LogSinkException.Failed` | 받는 문장은 이미 가려진 것이다. 구현이 예외를 던지면 Rust 는 그 줄을 버린다(아래 「로그」) |

콜백에서 Kotlin 이 예외를 던지면 UniFFI 는 그 메서드의 반환이 `Result` 일 때만 `Err` 로 옮기고, 반환이 없으면 Rust 쪽에서 패닉한다(`Callback interface failure`, uniffi_core 0.33 `handle_callback_unexpected_error`). 그래서 `SecretStore`·`LogSink` 는 오류 타입을 둔다. `HostInfo` 는 열 때 한 번 부르는 값 읽기라 오류 타입이 없다 — 구현은 예외를 던지지 않는다(던지면 `openCore` 가 실패한다).

| `SessionListener` | `onState(state)`, `onChunkTranscribed(transcribed)`, `onLevel(level)`. 실패는 `SessionListenerException.Failed` | 세션 진행(아래 「받아쓰기 세션」). 내용을 싣지 않는다. 실패는 버린다 — 받아쓰기는 멈추지 않는다 |

`SessionListener` 도 `LogSink` 와 같은 까닭으로 오류 타입을 둔다: 진행 알림은 tokio 작업 가운데(조각 전사, 정리)서 나가므로 반환 없는 콜백의 Kotlin 예외가 Rust 패닉이 되면 그 발화의 처리가 죽는다.

### 받아쓰기 세션

```mermaid
sequenceDiagram
    participant K as Kotlin (IME)
    participant C as TalkloftCore
    participant S as DictationSession
    participant H as host · core · audio
    participant N as 원격 STT·LLM
    K->>C: startDictation(DictationStart, listener)
    C->>H: 프로필 고르기 · remote_stt_chain · ChunkSegmenter
    C-->>K: DictationSession (또는 NotReady)
    S-->>K: onState(LISTENING)
    loop 녹음하는 동안
        K->>S: feed(pcm16le, sampleRate)
        S->>H: StreamResampler(16 kHz) → ChunkSegmenter
        S-->>K: onLevel
        H->>N: 조각마다 전사
        S-->>K: onChunkTranscribed(n)
    end
    K->>S: finish()
    S-->>K: onState(TRANSCRIBING) · onState(CLEANING)
    H->>N: 정리(체인, 칸마다 출력 검사)
    H->>H: 기록(insert_unconfirmed)
    S-->>K: DictationOutcome
    K->>K: commitText(outcome.text.expose())
    K->>C: reportInsert(id, INSERTED)
```

- **시작(`start_dictation`):** `DictationStart` 의 칸은 모두 선택이다 — `appPackage`(`EditorInfo.packageName`, 기록의 `app_id`), `profileId`(키보드의 프로필 칩, D-75), `selection`(`SensitiveText`, 맥락 방식), `recordHistory`(기본 참, 시크릿 칸이면 거짓, D-75). 프로필은 `profileId` → 앱 매칭(`match.android_package`, 대소문자를 가림, `window_title` 이 있는 프로필은 맞지 않음) → `default` 순서로 고른다(`ProfileMatcher`, `Platform::Android`, D-75 작업 B).
- **프로필 고르기(`choose_profile(appPackage, profileId)`):** 녹음 전에 키보드의 프로필 칩이 보일 프로필이다. `start_dictation` 과 같은 매처라 둘이 갈리지 않는다. 결과 `ProfileChoiceView { profileId, source }` 의 `source` 는 `CHIP`·`APP_MATCH`·`DEFAULT`, 아무것도 아니면 `null`(기본 설정으로 받아쓴다).
- **띄어쓰기 판정(`needs_leading_space(beforeCursor, text)`, 자유 함수):** 커서 앞 글자(`getTextBeforeCursor(1)`, 읽지 못했으면 `null`)와 넣을 글(`SensitiveText`)로 앞에 공백 하나를 붙일지. 규칙은 host `dictation::needs_leading_space` 다(D-75 「입력」): 앞 글자가 유니코드 글자·숫자이고 글이 공백·문장부호(ASCII, U+2000–U+206F, U+3000–U+303F, 전각 문장부호)로 시작하지 않으면 참, 앞 글자를 읽지 못했거나 비었으면 거짓. 붙인 공백은 입력에만 쓰고 기록에 넣지 않는다.
- **시작할 때 막는 것**(녹음을 시작하지 않고 `NotReady { reason }`):

    | `reason` | 언제 |
    | --- | --- |
    | `no_stt` | 원격·클라우드 STT 도, 이 발화를 통합 처리로 보낼 릴레이도 없다: 원격 ID(프로필 `stt.remote`, 없으면 기기 `stt.remote`)가 없거나 그 제공자를 만들 수 없고, 통합 처리가 아니다(`Assembly::integrated_relay` 가 없음). Android 첫 실행이 이것이다 — 검증은 원격 방식에 원격 ID 가 없어도 통과시킨다(B2). 릴레이를 게이트웨이(D-74, `openai_compatible` 제공자 = 릴레이 `/v1`)로 쓰면 보통 원격 STT 라 막지 않는다. 통합 처리(프로필 `pipeline.mode`, 없으면 기기 값이 `integrated` 이고 `pipeline.relay` 가 있음)면 릴레이만 있어도 시작한다(D-74 작업 F, D-75 「원격·클라우드·릴레이 어느 것도」) — 그때 원격 STT 는 폴백이고, 없으면 릴레이에 닿지 않은 발화는 `FAILED`(`sttFailure: fallback_no_provider`, `relayOutcome: fallback_<분류>`)다. `no_local_stt` 도 같다: 통합 처리면 막지 않는다 |
    | `no_local_stt` | 이 발화의 STT 방식(프로필 `stt.mode`, 없으면 기기 `stt.mode`)이 `local` 이다(D-73). `remote_first` 는 원격만으로 받아쓴다 |
    | `vad_failed` | 조각 나누기를 준비하지 못했다: `vad.backend: silero` 인데 `set_vad_model` 을 부르지 않았거나 그 파일을 열지 못했다 |
    | `busy` | 앞 받아쓰기가 아직 녹음·처리 중이다. 한 코어에 받아쓰기는 하나다(D-75 「받아쓰기를 이미 처리하는 중」). 녹음 중에 취소한 받아쓰기는 바로 놓는다 — 남은 일은 `cancelled` 기록뿐이라, 취소하고 곧 다시 누른 사람을 막지 않는다 |

- **통합 처리(D-74, relay.md 「녹음 세션」):** 시작할 때 host `Assembly::integrated_pipeline(profile, 선택 텍스트 맥락, { app_id, 시작 시각 })` 이 있으면 `RecordingSession::start_integrated` 로 연다 — 조각 나누기(VAD)는 기기 그대로이고 조각은 릴레이로 간다. 폴백 체인은 위 원격 STT 체인(없으면 빈 체인)이다. 릴레이 클라이언트를 만들지 못하면(`RelayError`) `warn` 한 줄을 남기고 단계별로 시작한다. 선택 텍스트 맥락은 위 「선택 텍스트」 규칙을 지난 것만 묶음에 싣는다. 기기의 준비 운전(D-54)은 깨우지 않는다 — 릴레이가 세션을 열 때 한다. 릴레이가 처리한 발화는 기기에서 다시 정리하지 않고(`CLEANING` 없음), 기록 전에 `Trace::set_integrated_prompt(&device_cleaner(묶음, prompt_source))` 를 불러 기록의 `prompt_version_id` 를 기기가 같은 묶음으로 조립한 판으로 채운다(릴레이 판과 다르면 core 가 `warn`). 폴백한 발화는 단계별과 같이 기기에서 정리한다. 진행 알림: `onChunkTranscribed` 는 조각 답의 `transcribed` 가 늘 때와 `finish` 결과의 조각 수로, `WARMING` 은 릴레이의 `warming`(세션 열기 답·조각 답)이 켜질 때 오고 꺼지면 그때의 `LISTENING`·`TRANSCRIBING` 으로 되돌린다(결과를 낸 뒤에는 오지 않는다).
  원격 STT 체인은 host 의 `RemoteSttSource`(D-73 작업 E, 세션은 `Assembly::remote_stt_chain` 으로 부른다)다. 경로 이름(`remote>local`)을 거치지 않고 방식과 원격 ID 로 바로 고른다 — Android 설정에는 `stt.default` 가 가리키는 이 기기 제공자가 없어 그 이름이 풀리지 않는다. 칸은 원격 하나이고 이 기기로 폴백하지 않는다.
- **VAD 모델:** Silero 모델(`silero_vad_v4.onnx`, models.md 의 같은 파일·sha256)은 앱이 APK 자산에서 앱 전용 폴더로 풀고 `set_vad_model(path)` 로 한 번 알린다. 세션을 시작할 때마다 그 파일로 조각 나누기를 만든다. 경로를 `open_core` 인자로 받지 않은 것은 B 의 겉면(`openCore(dataDir, secretStore, hostInfo)`)을 그대로 두려는 것이다.
- **`feed(pcm16le, sampleRate)`:** `AudioRecord` 의 PCM16 리틀 엔디언 모노를 `ByteArray` 로 넣는다(`List<Short>` 는 샘플마다 상자에 담겨 느리다). 비율은 첫 `feed` 의 값으로 고정되고, 16 kHz 가 아니면 `talkloft-audio` 의 `StreamResampler`(녹음기와 같은 Handy `FrameResampler`)가 바꾼다. 16 kHz 입력은 손대지 않는다 — 조각 나누기에 바로 넣은 것과 경계가 같아야 한다. 조각 나누기(VAD)를 그 호출 안에서 하므로 녹음 스레드에서 부르고 메인 스레드에서 부르지 않는다. 오디오는 메모리에만 있다(규칙 4). 거절은 `Internal { code }`: `pcm_odd_bytes`, `sample_rate`(8~192 kHz 밖), `sample_rate_changed`. `finish`·`cancel` 뒤에 온 PCM 은 버린다.
- **`finish()`:** 녹음 끝 → 남은 조각 전사 → 사전 치환 → 정리(프로필 체인, 칸마다 출력 검사, 끝의 `raw`) → 기록. 데스크톱 녹음 세션과 같은 core 경로이고, 정리 체인 맨 앞 자체 서버의 준비 운전(D-54)과 그 기다림(D-60)도 같다. 결과 `DictationOutcome`:

    | 칸 | 뜻 |
    | --- | --- |
    | `utteranceId` | 발화 ID(ULID) |
    | `status` | `INSERT`(넣을 글이 있음)·`EMPTY`(무음)·`FAILED`(STT 실패)·`CANCELLED` |
    | `text` | `SensitiveText?`. `INSERT` 일 때만 |
    | `profileId`·`sttProvider`·`llmProvider` | 고른 프로필, 마지막으로 성공한 조각의 STT 제공자, 정리한 LLM 제공자(`raw` 로 끝났으면 없음) |
    | `insertMode`·`pressEnter` | 그 프로필의 `output.mode`(`AUTO`·`PREVIEW`)와 `output.press_enter`. 프로필이 없으면 `AUTO`·거짓. Android 는 출력 설정 가운데 이 둘만 읽는다(D-75 「입력」) |
    | `llmSkippedReason`·`sttFailure` | storage.md 의 `llm_skipped_reason` 값, STT 실패의 같은 꼴 코드(`fallback_unavailable` 등, 녹음 전에 오디오가 끊겼으면 `audio_failed`) |
    | `recorded` | 기록 DB 에 남겼는가 |
    | `relayOutcome` | 통합 처리로 시작한 발화의 결과(`stt_params_json.pipeline.outcome` 과 같은 값): `ok`·`fallback_<분류>`·`cancelled`. 단계별 발화는 없다 |
    | `relayLimit` | 릴레이 계정의 이번 달 한도에 닿았고 지금 알릴 것이면 `{ limit: audio·tokens, resetsAtMs }`. 글이 들어간 발화에는 한도가 풀릴 때까지 한 번만 있다 |
    | `preview` | `PreviewDraft?`. 있으면 바로 넣지 않고 미리보기 띠를 연다. `INSERT` 이고 `insertMode` 가 `PREVIEW` 일 때다(데스크톱 `talkloft_core::preview::output_mode` 그대로). 정리가 폴백한 것은 띠를 열지 않는다 |

  STT·LLM 의 실패는 오류가 아니라 결과(`FAILED`·`llmSkippedReason`)로 온다 — 그 발화도 기록되고 ID 가 있기 때문이다. 그래서 `Network { kind }` 갈래는 세션이 쓰지 않는다(동기화·연결 확인이 쓴다). 두 번째 `finish` 는 `Internal { code: "session_finished" }`, 녹음 중에 취소한 세션의 `finish` 는 `Cancelled` 다.
- **`cancel()`:** 녹음 중이면 남은 PCM 을 조각으로 내지 않고 버리고, 데스크톱처럼 `cancelled` 로 기록한다(`recordHistory` 가 참일 때). `finish` 가 처리 중이면 core 의 `CancelToken` 을 켜 진행 중인 STT·LLM 요청을 끊고, 그 `finish` 가 `CANCELLED` 결과를 낸다. Kotlin 코루틴을 취소해도 Rust 처리는 코어의 런타임에서 끝까지 돌고 기록한다 — 멈추려면 `cancel()` 을 부른다(D-72 「비동기」).
- **진행(`SessionListener`):** `onState` 는 `LISTENING`(시작 뒤) → `TRANSCRIBING`(`finish` 뒤) → `CLEANING`(정리할 때만), 준비 운전을 기다리면 그 사이 `WARMING`(D-74 의 `warming`). `onChunkTranscribed(n)` 은 이 세션에서 전사된 조각 수, `onLevel(level)` 은 `feed` 한 번의 RMS(0.0~1.0)이고 `feed` 를 부른 스레드에서 온다.
- **입력과 기록:** 결과의 입력(`commitText`)은 Kotlin 이 한다. 넣을 글이 있는 발화는 처리가 끝난 때 `insert_unconfirmed` 로 기록된다 — 키보드가 내려가 입력하지 못해도 기록에 남는다(D-75). `report_insert(id, INSERTED)` 면 `inserted` 로 바꾸고, `FAILED` 면 `insert_failed`(통계의 실패, 기록 화면의 「주의 필요」)로 바꾼다. 「입력하지 못한 받아쓰기 · 넣기」로 나중에 넣으면 같은 `report_insert(id, INSERTED)` 를 부르고 `insert_failed` 도 `inserted` 가 된다([D-78](../../adr/d-78-insert-failed-status.md)). `failed` 는 storage.md 에서 「입력할 글이 없음」(`final_text` NULL)이라 쓰지 않는다. 바꾼 행이 있었으면 `true` 다 — 같은 알림이 두 번 오면 두 번째는 `false`(`insert_failed` 에 다시 `FAILED`, `inserted` 에 오는 알림). 바꾸는 것은 store 의 `update_utterance_status(id, from, to)` 이고 지금 상태가 `from` 인 행만 바꾼다(`INSERTED` 는 `insert_unconfirmed` 다음 `insert_failed` 순서로 본다). `latency_ms` 는 결과를 낸 때까지다(Kotlin 이 받자마자 넣거나 띠를 연다 — 데스크톱 미리보기의 `latency_ms` 도 패널이 뜰 때까지다). 기록의 입력 방식(`output_mode`)은 결과에 띠가 있으면 `preview`, 아니면 `auto` 다.
- **미리보기 띠(D-75 사용자 결정 3):** `PreviewDraft` 는 core `PreviewDraft` 를 감싼다 — 조각 나누기와 원문(LLM 입력, 사전 치환 뒤) 맞추기, 조각 표시, 수정 로그를 core 가 한다. 데스크톱 패널은 글 전체 에디터라 이것을 쓰지 않는다([D-92](../../adr/d-92-preview-editor-voice-edits.md)). 겉면은 띠가 쓰는 것만이다: `segments()`(`PreviewSegment { text, original, reverted, revertible, marked }`, 글은 `SensitiveText`), `toggle(index)`(정리본 ↔ 원문, 원문이 비었거나 정리본과 같은 조각은 `false` — core 의 「원문이 빈 조각을 되돌리면 지우기」는 띠에 지우기가 없어 쓰지 않는다), `text()`, `edit_count()`. 글자 고치기·지우기·전체 편집·다시 정리·다시 말하기는 내보내지 않는다. 띠를 닫으면 `report_insert` 대신 `report_preview(id, draft, result, preview_ms)` 를 부른다: 처리 끝의 `insert_unconfirmed` 만 바꾸고(`INSERTED` → `inserted`, `FAILED` → `insert_failed`, `DISCARDED` → `cancelled` — 데스크톱 D-52 처럼 결과 글은 남는다), 같은 문장에서 `preview_ms`(띠를 연 뒤 닫기까지)·`preview_edit_count`(되돌린 조각 수)를 쓴다(store `update_utterance_preview`). 바꿨고 결과가 처음 띄운 것과 다르면 수정 로그(`source = preview_edit`, `edit_ops_json` 은 조각별 조작)를 남긴다 — 버린 때도 남긴다(데스크톱과 같다). 바꾼 행이 없으면(`recordHistory: false`, 이미 알린 발화) `false` 이고 수정 로그도 없다. `FAILED` 뒤 「입력하지 못한 받아쓰기 · 넣기」는 `report_insert(INSERTED)`(`insert_failed` → `inserted`)다.
- **`recordHistory: false`**(시크릿 칸): 기록 DB 에 아무 행도 쓰지 않는다(발화·프롬프트 버전). 통계에도 없다. `report_insert` 는 `false` 다.
- **선택 텍스트:** 맥락 방식(D-20)만이다. 데스크톱 `read_policy` 와 같은 규칙 — 프로필(없으면 기본값)의 `context.selected_text` 가 거짓이면 쓰지 않고, `context.max_chars` 를 넘으면 가운데를 줄인다. 제외 앱은 전역·프로필의 `context.exclude_apps.android_package` 를 `appPackage` 로 본다(대소문자를 가림, D-75 작업 B). 제외 앱이면 선택 텍스트만 쓰지 않고 받아쓰기는 한다. 기록의 출처는 `accessibility`(직접 읽음), 편집 가능은 참이다(IME 의 입력 칸). STT 용어 목록 앞에 선택 텍스트의 용어를 붙이는 것도 데스크톱과 같다.
- 세션 하나는 그것을 연 `TalkloftCore` 의 tokio 런타임에서 돈다. 세션을 끝내지 않고 버리면 녹음을 취소하고 기록하지 않는다(core `RecordingSession` 의 `Drop`).
- **Kotlin 은 세션을 `use {}`·`close()` 로 닫는다.** UniFFI 객체는 닫거나 GC 가 거둘 때 Rust 쪽이 버려진다. `finish`·`cancel` 없이 닫지 않고 버리면 다음 `start_dictation` 이 GC 전까지 `busy` 다. `finish`·`cancel` 뒤에는 `busy` 가 이미 놓였으므로 닫는 것은 자원 정리다.

### ONNX Runtime

Silero VAD 는 `ort` 2.0.0-rc.12 를 거쳐 ONNX Runtime 1.24.2 를 쓴다. 작업 C 의 첫 확인 결과(판단 기록 「ONNX Runtime 첫 확인」):

- `ort` 가 미리 빌드해 내려받는 바이너리(pyke)는 `aarch64-linux-android` 만 있다(정적 `libonnxruntime.a`, `c++_shared` 링크). `x86_64-linux-android`(에뮬레이터)는 없어 그 대상의 빌드는 `ort-sys` 빌드 스크립트에서 실패한다.
- 그래서 두 ABI 모두 ONNX Runtime 공식 배포본(Maven Central `com.microsoft.onnxruntime:onnxruntime-android:1.24.2` AAR)의 `jni/<ABI>/libonnxruntime.so` 에 동적으로 링크한다. `scripts/fetch-onnxruntime-android.sh` 가 판·sha256 을 고정해 받고 ABI 마다 꺼낸다. 빌드는 ABI 마다 `ORT_LIB_LOCATION=<그 ABI 폴더> ORT_PREFER_DYNAMIC_LINK=1 cargo ndk -t <ABI> build -p talkloft-ffi --release` 다(`ORT_LIB_LOCATION` 은 대상 하나에 하나). 앱은 그 `.so` 를 `jniLibs/<ABI>/` 에 `libtalkloft_ffi.so` 와 함께 넣는다.
- 판은 `ort` 가 기대하는 ONNX Runtime 판(`ort-sys` 의 `dist.txt`)과 같아야 한다. `vad-rs`·`ort` 를 올리면 판·sha256 도 바꾼다. 판과 AAR sha256 은 `scripts/onnxruntime-android.env` 한 곳에 있고, `fetch-onnxruntime-android.sh`·`build-android-ffi.sh` 가 source 하고 `core-bridge/build.gradle.kts` 가 `ORT_VERSION=` 줄을 읽는다 — 그 파일만 고친다. 덮어쓰기 자리(`ORT_ANDROID_DIR`, `-Ptalkloft.onnxruntimeDir`)로 준 폴더는 sha256 을 보지 않는다(android.md 「빌드」).
- 고지: ONNX Runtime 은 MIT 이고 배포본에 protobuf 등이 정적으로 들어 있다. 고지 원문은 microsoft/onnxruntime 태그 `v1.24.2` 의 `LICENSE` 와 `ThirdPartyNotices.txt` 다. AAR 에는 고지 파일이 없다. 저장소 `THIRD_PARTY_NOTICES.md` 「ONNX Runtime」에 적었고, 앱 안 고지 전에는 APK 를 배포하지 않는다(android.md 「릴리스 확인」).
- 연결: `scripts/build-android-ffi.sh`(CI `android` 잡)와 Gradle `-Ptalkloft.rust=true` 작업이 이 스크립트로 받아 ABI 마다 빌드하고 `.so` 를 함께 싣는다(android.md 「빌드」). NDK r28c 로 두 ABI 의 릴리스 링크와 디버그 APK(`lib/<abi>/libonnxruntime.so` 포함)를 확인했다(작업 C 판단 기록 「main(E) 위로 다시 옮김」). 기기에서 ONNX Runtime 을 실제로 여는 것은 작업 F 가 본다. 열지 못하면 `vad.backend: earshot` 으로 내려간다(D-72 사용자 결정 2) — 그 길은 이미 있다: Earshot 은 모델이 필요 없고 같은 `feed` 경로로 돈다(시험이 Earshot 으로 돈다). 그때도 `vad-rs` 가 `ort` 를 늘 들이므로 빌드에는 ONNX Runtime 이 있어야 한다 — ONNX Runtime 없이 빌드하려면 audio 의 Silero 를 기능 뒤로 옮겨야 한다(지금은 하지 않는다).

### 스레드와 비동기

- `TalkloftCore` 하나가 tokio 다중 스레드 런타임 하나를 든다(스레드 이름 `talkloft-ffi`). 설정 DB 쓰기·`SecretStore` 호출처럼 블로킹인 일은 그 런타임의 `spawn_blocking` 에서 돌고, `suspend` 메서드는 그 작업이 끝나기를 기다린다. Kotlin 은 어떤 메서드도 메인 스레드에서 블로킹으로 기다리지 않는다 — 동기 메서드는 설정 DB 읽기 하나짜리만 둔다.
- 비동기 내보내기는 `#[uniffi::export(async_runtime = "tokio")]` 다. UniFFI 는 그 퓨처를 제 런타임에서 poll 하므로, core 가 작업을 띄우는 일(녹음 세션의 펌프·전사기, 처리)은 코어의 런타임에 들어가(`Handle::enter`·`spawn`) 한다. 받아쓰기의 네트워크(reqwest)도 그 런타임 위에서 돈다.
- `TalkloftCore` 가 버려질 때 런타임은 기다리지 않고 끈다(`shutdown_background`). Kotlin 이 마지막 참조를 어느 스레드에서 놓든 패닉하지 않게 하려는 것이다. 진행 중이던 블로킹 작업(설정 쓰기)은 끝까지 돈다 — 쓰기 경로는 트랜잭션이라 중간에 끊겨도 반쯤 쓴 값이 남지 않는다.

### 읽기

레코드는 내용이 아닌 것만 싣는다. 사전 용어·치환은 사용자 파일이라 가리지 않는다(config.md 와 같은 기준).

| 레코드 | 칸 |
| --- | --- |
| `ProfileView` | `id`, `name`(없으면 `id`), `enabled`, `style`(말투), `isDefault`, `androidPackages`(`match.android_package`), `hasWindowTitle`, `localStt`(그 프로필의 STT 방식이 `local` — Android 에서 `no_local_stt`), `integrated`(처리 방식이 `integrated`), `integratedWithoutRelay`(통합 처리인데 이 기기에 그 릴레이가 없어 단계별) |
| `DictionaryView` | `terms`, `replacements`(`pattern`·`to`·`regex`·`particles`) |
| `DeviceSettingsView` | `sttMode`(`local`·`remote_first`·`remote_only`), `sttRemote`, `sttLanguage`, `llmChain`, `uiLanguage`, `llmTimeoutMs`, `sttProviders`(원격 종류만: `SttProviderView { id, kind, baseUrl, model, keyName, vocabulary, zeroRetention }`), `llmProviders`(`LlmProviderView { id, kind, baseUrl, model, keyName, timeoutMs }`), `historyEnabled`, `historyRetentionDays` — 키 값은 없고 `keychain:` 참조의 이름(`keyName`)만 |
| `ApiKeyView` | `name`, `source`(`KEYCHAIN`·`ENV`), `providers`, `state`(`PRESENT`·`MISSING`·`UNREADABLE`) |
| `SttDisclosureView`(`sttDisclosure(profileId)`) | `provider`, `destination`(`ThisDevice`·`OwnServer`·`Cloud { vendor }`), `host`, `audio`, `vocabulary`, `selectionTerms`, `context`, `retention`(`NOT_STORED`·`VENDOR_POLICY`·`UNKNOWN`) |

- 프로필 지시문(`llm.instructions`, 프롬프트 사용자 층)은 내용이라 읽기에 싣지 않는다. D-75 첫 판의 프로필 화면은 지시문을 고치지 않는다.
- 키 상태 「읽지 못함」의 OS 사유는 Rust 로그에만 남긴다(`warn`). `env:` 참조는 Android 에서 늘 「없음」이다.
- 키 상태를 고르는 규칙(LLM 제공자와 원격을 쓰는 경로가 가리키는 원격 STT 제공자, 참조별로 모음)은 host 의 `api_key_status` 하나이고 데스크톱 설정 창과 같다(D-73 작업 E). ffi 는 그 결과를 `ApiKeyView` 로 옮기기만 한다.
- 전송 표시 `sttDisclosure(profileId)`(D-73)는 host 의 `SttDisclosure` 를 그대로 옮긴 것이다 — 판정(내 서버·클라우드, 보존)을 Kotlin 이 다시 하지 않는다(D-75 「네트워크 표시」). 그 프로필(없으면 기기 설정)의 방식이 원격을 쓰지 않거나 원격이 없으면 없다. 없는 프로필은 `Config { code: "no_profile" }`. 보안 저장소는 읽지 않는다.
- 릴레이 레코드(아래 「릴레이」): `PipelineSettingsView { mode, relay, relays: [RelayView { id, baseUrl }] }`, `RelayCheckView { relay, relayVersion, protocol, bundleSchema, readsBundle, upstreams }`, `RelayUpstreamView { id, role(STT·LLM), destination(OwnServer·Cloud { vendor }), host, retention, status(UP·DOWN·UNCHECKED) }`, `PipelineDisclosureView { relay, relayHost, sends { audio, dictionary, styleAndInstructions, selectedText }, upstreams?, cloudVendors }`. 토큰·URI 는 어느 레코드에도 없다.
- 원격 연결 확인의 요청은 host 의 `SttCheckRequest` 가 만든다(데스크톱과 같은 요청, D-73). ffi 는 `check_stt` 로 낸다(아래 「설정 화면」).

### 쓰기

- 모든 쓰기는 host 의 쓰기 경로 하나(`Host::write_settings(Edit::Screen(..))`: 쓰기 잠금 → 다시 읽기 → 얹기 → 전체 검증 → 커밋 → 실행 중 구성 교체)를 지난다. 데스크톱 설정 화면의 한 칸과 같은 길이라 변경 기록을 남기지 않는다(config.md 「쓰기 경로」).
- 결과 `SettingsWriteResult` 는 `applied`(실행 중 구성을 바꿨는가), `assemblyCode`(못 바꿨으면 그 까닭 코드), 경고 키 경로, 키 문제 제공자다. `applied` 가 거짓이어도 값은 이미 커밋됐다.
- 칸 값은 `SettingValue`(`Null`·`Bool`·`Integer`·`Number`·`Text`·`TextList`·`Map { entries: [SettingEntry { key, value }] }`)다. `Map` 은 제공자 정의(`stt.providers.<id>`·`llm.providers.<id>`)처럼 한 번에 써야 검증을 지나는 칸이다 — 칸마다 쓰면 첫 쓰기가 「`base_url` 이 없다」로 거절된다. 값은 재귀(맵 안의 맵)를 받지만 화면은 평평한 맵만 쓴다. 평문 키는 맵 안에서도 검증이 거절한다. 키 경로는 점 경로(`stt.language`, 프로필은 본문 기준 `llm.style`)다.
- **ffi 가 거절하는 칸**(아무것도 쓰지 않고 `Config { code, keyPath }`). 그 칸 자신과 그 아래뿐 아니라 **조상**도 거절한다 — `history` 를 통째로 지우거나 `logging` 을 `Null` 로 쓰면 그 아래의 데스크톱 전용 칸까지 바뀌기 때문이다. 빈 경로(파일 최상위)는 ffi 가 보지 않고 쓰기 경로가 `not_a_key` 로 거절한다.

    | 칸 | `code` | 까닭 |
    | --- | --- | --- |
    | 기기 `hotkeys` 아래 전부 | `desktop_only` | Android 에는 전역 단축키가 없다(D-72 「저장소」) |
    | 기기 `logging.content_debug_until` | `desktop_only` | 내용 디버그 모드는 Android 첫 판에서 켜지지 않는다(D-72 「로그」) |
    | 기기 `history.keep_recent_audio`·`history.keep_audio` | `desktop_only` | 보관 오디오·디버그 WAV 는 Android 첫 판에 없다 |
    | 프로필 `hotkey`·`output` 아래 | `desktop_only` | 전용 단축키·출력 방식은 데스크톱 전용 키다 |
    | 프로필 `llm.instructions`(조상 `llm` 포함) | `content_field` | 지시문은 내용이다. `SettingValue.Text` 는 `data class` 라 `toString` 이 값을 찍는다. 고치는 겉면이 필요해지면 `SensitiveText` 로 받는 메서드를 따로 둔다 |

  읽기만 하지 않는 키(단축키 등)도 스키마에는 남는다. 동기화로 받은 프로필의 전용 단축키는 Android 가 검증하지 않는다(D-72, `Platform::Android` 의 검증 — 아래 「플랫폼과 Android 기본 설정」).

### 설정 화면 (D-75 작업 D)

- **`check_stt(remote?)`:** `remote`(없으면 기기 `stt.remote`)의 제공자 키만 읽어 host `SttCheckRequest::resolving(..).send()` — 데스크톱 설정 화면과 같은 1초 무음 요청이다. `SttCheckView.code` 는 host `stt_check_code`(`connected`·`auth_failed`·`not_found`·`server_error`·`connect_failed`·`timed_out`·`malformed_response`·`missing_key`·`invalid_address`)이거나 토큰을 받은 서버가 아니라 보내지 않은 `token_other_server`(D-93)·`token_unreadable`·`secret_name_reserved`([D-94](../../adr/d-94-reserved-secret-names.md))이고, 확인할 원격 제공자가 없으면 `not_configured` 다. `status` 는 HTTP 상태(있을 때). 로그에는 분류와 상태만 남는다.
- **받아쓰기 언어:** `language_settings()` 는 `LanguageSettingsView { primary, mixed, packs: [LanguagePackView { id, nameKo, nameEn, native, imported, experimental, mixedOptions }] }`(사전 몫, 프로필의 덮어쓰기는 보지 않는다). 팩은 데스크톱 「받아쓰기 언어」와 같이 안정 팩 먼저, 그 안에서 `id` 순이다. `set_dictation_language(primary, mixed)` 는 쓰기 하나(`Change::Batch[주 언어, 혼용]`)라 중간 상태가 검증에 걸리지 않는다. 내장 기본값과 같은 값(주 언어 `ko`, 혼용 `[en]`)은 값 대신 키를 지운다(language-packs.md 「설정 화면」, 데스크톱 `set_primary`·`mixed_change` 와 같은 규칙). 이 기기에 없는 팩은 아무것도 쓰지 않고 `Config { invalid, "language.primary" }`.
- **기록:** `history(limit)`(새것부터, 500줄까지)·`history_detail(id)` 의 글(`text`·`rawText`·`replacedText`·`finalText`·`correctedText`)은 `SensitiveText` 다. 보일 결과는 데스크톱 기록 화면과 같은 순서(가장 최근 수정 → `final_text` → `replaced_text`). `delete_history` 는 톰스톤, `save_correction(id, text)` 은 수정 로그(`history_edit`)에 더한다 — 보이는 결과와 같으면 쓰지 않고 `false`, 빈 글 `Config { empty_text }`, 없는 발화 `Config { no_utterance }`, ULID 가 아니면 `Internal { utterance_id }`, 기록 DB 실패는 `Storage { history_db }`. 데스크톱 `history.rs` 의 같은 규칙을 ffi 에 옮겨 적었다(그 모듈은 앱 크레이트라 ffi 가 쓰지 못한다) — 규칙을 바꾸면 두 곳을 함께 고친다.
- **진단 정보의 설정 사본:** `diagnostics_settings()` 는 설정 DB 의 모든 몫을 데스크톱 진단과 같은 두 단계로 가린 파일들이다: `export(redact: true)`(키 자리의 평문, URL userinfo·쿼리, 파일 경로) 뒤 `talkloft_config::sanitize::sanitize_config`(키 이름 규칙으로 다시 가리고, 평문 비밀이 남거나 YAML 로 읽히지 않으면 그 파일을 `# withheld: …` 한 줄로 바꿈). 이 함수는 리뷰 반영에서 runtime 에서 config 로 옮겨 데스크톱과 같이 쓴다. 프롬프트 사용자 층이 들 수 있어 글은 `SensitiveText` 다. 판·로그 줄은 Kotlin 이 붙인다.

### 오류

`TalkloftError` 하나다. 갈래와 기계용 `code` 만 싣고 문장은 싣지 않는다 — 화면 문구는 Kotlin 이 코드로 고르고(D-70 「백엔드는 문장 대신 구조를 넘긴다」), Rust 오류 문장은 Rust 로그(`warn`, 대상 `talkloft_ffi::error`)에만 남긴다. 받아쓴 내용·선택 텍스트·API 키는 어느 갈래에도 없다. Kotlin 예외의 `message` 는 UniFFI 가 필드로 만든다(`code=…, keyPath=…`).

| 갈래 | `code` (작업 B 가 내는 것) |
| --- | --- |
| `Config { code, keyPath }` | `invalid`(바꾼 뒤 전체 검증 실패, `keyPath` 는 첫 오류 칸), `not_a_key`·`not_a_map`·`not_a_list`, `no_profile`·`profile_exists`, `no_replacement`·`replacement_exists`, `rejected`, `unknown_change`, `desktop_only`, `content_field`, `empty_key`·`empty_key_name`, 구성 오류 `unknown_llm_provider`·`llm_provider`·`unknown_remote_stt`·`remote_stt`, 릴레이 `relay_uri_*`·`relay_id`·`unknown_relay`·`token_other_server`(「릴레이」), 키 이름·토큰 `secret_name_reserved`·`token_unreadable` |
| `RelayKeyRequired { providers }` | 릴레이 토큰을 필수 키로 쓰는 다른 주소의 제공자 ID. 아무것도 바꾸지 않았다 |
| `RelayUnfinished { code, reason?, provider?, keysRemoved, replacedOther }` | `relay_not_applied`(설정은 저장했지만 앱이 적용하지 못함, `reason` 은 구성 오류 코드 `unknown_llm_provider`·`llm_provider`·`unknown_remote_stt`·`remote_stt`, `provider` 는 그 제공자 ID — 문장은 Rust 로그에만 남긴다)·`relay_token_not_stored`(설정은 적용했지만 토큰을 저장하지 못함). 둘 다 설정이 이미 바뀐 뒤다 |
| `Storage { code }` | `history_db`(`report_insert` 가 기록 DB 에 쓰지 못함), `settings_corrupt`·`settings_too_new`·`settings_upgrade_failed`·`settings_invalid`·`settings_too_old`(열 때 설정 DB 를 읽지 못함), `settings_unreadable`·`settings_db`(쓰기 때), `data_dir`, `history_db`, `device_id` |
| `Auth { reference }` | `reference` 는 `keychain:<이름>`·`env:<이름>`. 저장소가 실패했거나 키가 없다 |
| `NotReady { reason }` | `no_stt`·`no_local_stt`·`vad_failed`·`busy`(「받아쓰기 세션」) |
| `Cancelled` | 녹음 중에 취소한 세션의 `finish` |
| `Network { kind }`·`Sync { code }` | `Network` 는 릴레이 연결 확인이 쓴다(「릴레이」). 동기화는 `Sync { code }` 하나이고 `code` 는 host `SyncProblem::kind`(「동기화」). 받아쓰기의 STT·LLM 실패는 오류가 아니라 결과다 |
| `Internal { code }` | `panic`(잡힌 패닉 — 그 `TalkloftCore` 는 다시 연다), `cancelled_task`, `runtime`, `no_settings_db`, `log_sink_installed`, `tls_not_initialized`(Android 에서 아래 TLS 초기화 없이 `open_core`), 세션의 `pcm_odd_bytes`·`sample_rate`·`sample_rate_changed`·`session_finished`, `report_insert` 의 `utterance_id` |

- 설정 검증 진단의 한국어 문장(config 크레이트)은 넘기지 않는다. 데스크톱 화면처럼 문장을 보일 자리가 생기면 그때 `code` 를 더한다(D-70 의 범위와 같은 생각).
- 패닉은 UniFFI 가 잡아 Kotlin 예외로 바꾼다. ffi 산출물은 `panic = "unwind"` 를 유지한다(워크스페이스 프로필에 `panic = "abort"` 를 두지 않는다).

### 릴레이

D-74 「기기 쪽 설정과 화면」의 Android 몫이다(`crates/ffi/src/relay.rs`). 판정은 host(`talkloft_host::relay`)와 config(`relay_url_problem`)의 것이고 데스크톱 화면과 같다.

- **연결(`connect_relay(relay_id, uri)`):** QR 로 읽은 `talkloft-relay:<판>:<토큰>:<주소>` 를 받는다. 흐름은 host `relay::connect` 이고 데스크톱 「릴레이」 화면과 같다([모델 릴레이와 통합 처리](relay.md) 「연결과 끊기」). 순서: ID 꼴(config `relay_id_problem`: 영문 소문자·숫자·`-`·`_`, 1~32자 — 설정 키 경로와 보안 저장소 이름에 그대로 들어간다. 설정 검증은 같은 규칙을 경고로 낸다) → URI 읽기(relay-proto `ConnectUri::parse`) → 주소를 설정 검증과 같은 함수(`relay_url_problem`: `http` 는 루프백·사설망 IP·Tailscale 만)로 → 토큰을 `SecretStore` 의 `relay-<id>` 에 → 쓰기 경로로 한 번에(`Change::Batch`) `pipeline.relays.<id>`(`base_url`, `token: keychain:relay-<id>`)와 `pipeline.relay: <id>`. 앞의 셋에서 막히면 아무것도 쓰지 않는다(토큰도 넣지 않는다). 같은 ID 로 다시 연결하면 `base_url`·`token` 칸만 바꿔 그 릴레이의 다른 칸(`timeout_ms` 등)은 그대로다. 설정이 한 쓰기라 실패하면 아무 칸도 남지 않는다. 토큰을 지우고 넣는 순서와 다른 주소 제공자의 키를 지우는 규칙은 [모델 릴레이와 통합 처리](relay.md) 「연결과 끊기」를 따른다. 결과는 `RelayUseView { written, keysRemoved, replacedOther }` 이고 `keysRemoved` 는 `api_key` 를 지운 제공자의 키 경로다. **`pipeline.mode` 는 바꾸지 않는다** — 같은 화면의 「통합 처리 사용」을 사람이 확인하면 Kotlin 이 `set_setting("pipeline.mode", "integrated")` 를 부른다(규칙 6, D-75). URI 는 `SensitiveText` 로 받아 받자마자 `SecretString` 으로 감싸고 로그·오류에 싣지 않는다.
- **끊기(`disconnect_relay(relay_id)`):** host `relay::disconnect`. 설정에 있는 릴레이면 ID 꼴을 보지 않는다 — 꼴 규칙 전에 가져오기로 들어온 대문자·점 ID 도 끊을 수 있다(키 경로를 점 경로로 다시 읽지 않고 칸으로 만든다). 한 쓰기에서, 이 릴레이가 `pipeline.relay` 면 `pipeline.mode` 를 `steps` 로(통합 처리였으면) 쓰고 `pipeline.relay` 를 지우고, `pipeline.relays.<id>` 를 지운다. 그 뒤 토큰을 지운다. 결과는 `ApiKeyDeleted`(`deleted` 는 토큰이 있었는가).
- **연결 확인(`check_relay(relay_id)`):** host `relay::check` — 그 릴레이 토큰만 읽고 `/v1/info` 를 한 번(10초). 블로킹 스레드에서 돈다(보안 저장소 읽기).
- **전송 표시(`pipeline_disclosure(profile_id, check?)`):** host `Assembly::pipeline_disclosure`. 통합 처리가 아니면 `null`. `check` 에 그 화면을 연 때의 `check_relay` 결과를 넘기면 업스트림 목록과 `cloudVendors` 를 채운다 — 화면은 연 때 한 번 묻는다(규칙 11). 보안 저장소·네트워크를 쓰지 않는다.

- **부작용 두 가지(D-75 화면이 알려야 한다):** ① 연결은 `pipeline.relay` 를 쓰므로, 동기화로 온 `integrated` 프로필은 **릴레이를 연결하는 즉시** 그 릴레이로 간다 — 기기 `pipeline.mode` 가 `steps` 여도 그렇다(`integrated_relay` 는 프로필 방식이 기기 방식을 덮는다). 연결 화면은 「통합 처리 사용」 확인과 별개로 「이 기기의 통합 처리 프로필 N개가 바로 릴레이를 쓴다」를 보인다. ② 두 번째 릴레이를 연결하면 `pipeline.relay` 가 새 릴레이로 바뀌어 **쓰이는 릴레이가 바뀐다**(앞 릴레이 설정·토큰은 남는다). 화면은 이미 릴레이가 있을 때 「쓰는 릴레이를 바꾼다」를 알리고, 바꾸지 않으려면 앞 것을 그대로 두는 길을 보인다.

| 거절 | 갈래 |
| --- | --- |
| URI 꼴 | `Config { relay_uri_scheme \| relay_uri_version \| relay_uri_newer \| relay_uri_token \| relay_uri_address }`(`relay_uri_address` 는 `http(s)` 가 아니거나 호스트가 없거나 userinfo 가 있음) |
| ID 꼴 | `Config { relay_id, "pipeline.relays" }` |
| 주소 규칙 | `Config { invalid, "pipeline.relays.<id>.base_url" }` — 쓰기 경로의 전체 검증이 같은 칸에서 내는 것과 같다 |
| 다른 주소의 필수 키 | `RelayKeyRequired { providers }` — 아무것도 바꾸지 않았다. 그 제공자의 키를 바꾼다 |
| 저장 뒤 적용 실패 | `RelayUnfinished { relay_not_applied }` — 설정 오류를 고치고 다시 연결한다 |
| 토큰 저장 실패 | `RelayUnfinished { relay_token_not_stored }` — 다시 연결한다 |
| 연결 확인 | 모르는 릴레이 `Config { unknown_relay, "pipeline.relays" }`, 토큰을 받은 서버가 아님 `Config { token_other_server, "pipeline.relays.<id>.base_url" }`, 토큰이나 기록을 읽지 못함 `Config { token_unreadable, … }`, 예약 이름 `Config { secret_name_reserved, … }`, 토큰이 없음 `Auth { keychain:relay-<id> }`, 그 밖 `Network { kind }`(`RelayCheckError::code`: `invalid_address`·`unauthorized`·`connect`·`timeout`·`status`·`protocol`·`malformed`) |

### 동기화 (D-72 작업 D, D-75 작업 E)

`crates/ffi/src/sync.rs`. 동기화 자체(받은 값 검증·보류·변경 기록 `sync`, 키·토큰 읽기, 연결·기기 관리, 키 교체·복구)는 host 의 `SyncDriver`(`Host::sync`)가 하고 — 데스크톱 설정 창 「동기화」와 같은 진입점이다 — ffi 는 그것을 화면 레코드로 옮기고 Android 가 부르는 때의 판정을 둔다. 판정 규칙(서버 주소, 보류, 첫 동기화)은 Kotlin 이 다시 하지 않는다.

```mermaid
sequenceDiagram
    participant K as Kotlin (화면·IME·SyncWorker)
    participant F as TalkloftCore (sync.rs)
    participant D as host SyncDriver
    participant S as 동기화 서버
    K->>F: syncConnect(SensitiveText)
    F->>D: connect_code / connect_invite
    D->>S: 연결(키·토큰은 SecretStore 에)
    F-->>K: SyncStatusView(firstPending)
    K->>F: syncSetScope · syncSetRecovery · syncPreviewFirst
    K->>F: syncFirst(MERGE|REPLACE)
    F->>D: first_sync → poll_settings
    Note over K,F: 그 뒤 IME·설정 화면·변경 5초 뒤·15분 주기
    K->>F: syncOn(trigger)
    F-->>K: null(묻지 않음) 또는 SyncRunView
```

- **레코드:** `SyncStatusView { connection?, lastSyncedAtMs?, pending, scopes: [SyncScopeView { scope, enabled, held? }], lastError?: SyncErrorView { problem, sinceMs }, overwritten, running, needsAttention, keyVersion?, needsKey, rotating, firstPending }`. 연결하지 않았으면 `connection` 이 없고 몫 목록이 비어 있다(host `status` 가 연결 전에는 몫을 싣지 않는다). 보류 `SyncHoldView` 는 `NewerSchema { found, supported }`·`KeyVersion { found, have }`·`Unreadable`·`Rejected { messages, missingLanguagePacks }`(진단 줄과 이 기기에 없는 언어 팩 `id`, 값은 없음). 그 밖에 `SyncRunView`(이번에 바꾼·진·보류한 몫과 그 뒤 상태), `FirstSyncView`(서버 행 수, 두 방식의 몫마다 수, `languageHideAtRisk`), `SyncDevicesView`, `SyncRotateView`, `SyncUnlockView { fresh }`. `needsKey`·`rotating` 은 이 프로세스에서 아직 키를 보지 않았으면 거짓이다(데스크톱 `view_of` 와 같다).
- **비밀:** 연결 입력(초대 링크·연결 코드)·복구 초대·복구 암호문구는 `SensitiveText` 로 받아 바로 `SecretString` 으로 감싼다(앞뒤 공백을 뗀다). 연결 코드는 `SyncLinkCodeView { linkCode: SensitiveText, expiresAtMs }` 로 건넌다. 어느 레코드·오류·로그에도 키·토큰·코드·암호문구가 없다 — 오류는 `Sync { code }` 하나이고 로그는 `kind` 만 남긴다(문장에 서버 주소가 들 수 있다).
- **런타임:** 연결·동기화·기기 목록처럼 서버에 묻는 일은 이 코어의 tokio 런타임에 띄운다(reqwest·`SecretStore` 콜백이 그 위에서 돈다). 받은 값으로 설정이 바뀌었으면(`changed_settings`) 바로 `Host::poll_settings` 를 불러 실행 중 구성을 바꾼다 — 동기화는 설정 DB 에 따로 연 연결로 쓰고 Android 에는 데스크톱의 2초 감시가 없다.
- **부르는 때(`sync_on(trigger)`, D-72 「동기화를 Android 에서 돌리는 때」):** 타이머는 Kotlin 이 갖고 판정은 여기 있다(`should_run`). `KEYBOARD`(IME 가 뜰 때)와 `SETTINGS_OPENED`(설정 화면이 앞에 올 때)는 마지막으로 물은 지 1분이 지났을 때만, `CHANGED`(올릴 것이 있을 때만), `PERIODIC`(WorkManager, 그리고 연결 흐름을 떠난 뒤의 한 번 — 간격 없음). 연결하지 않았거나, 연결 흐름 ④를 기다리거나(`firstPending`), 다른 동기화가 도는 중이면(`sync_on` 끼리는 원자 깃발, 「지금 동기화」 등은 host 의 `running`) 서버에 묻지 않고 `null` 이다 — 겹쳐 돌지 않는다. 「지금 동기화」(`sync_now`)는 판정 없이 돈다(돌던 것이 있으면 host 잠금에서 기다린다).
- **연결 흐름의 기다림(`firstPending`):** 데스크톱 `sync_first_pending` 과 같다. 연결(`sync_connect`, 복구 초대, 키가 아예 없던 기기의 `sync_recover_key`)이 켜고, `sync_first`·`sync_now`·`sync_disconnect`(끊었을 때)·`sync_leave_flow` 가 끈다. 설정 DB 에 두지 않으므로 프로세스가 죽으면 잊는다 — 그 뒤의 첫 주기가 합치기로 돈다(데스크톱 앱을 다시 켤 때와 같다).

- **동기화 서버의 릴레이([D-91](../../adr/d-91-unified-server-admin-console.md) 「앱의 연결」):**
  - `sync_relay_offer()` 는 기기 토큰으로 `/v1/info` 를 한 번 묻는다. 쓸 릴레이가 없으면 `null`, 있으면 `SyncRelayOfferView { disclosure, preselected, alreadyUsed }` 다. 설정을 쓰지 않는다. Kotlin 은 연결 흐름과 사람이 누른 때에만 부른다(규칙 11).
  - `sync_use_relay(relay_id)` 는 동기화 서버 주소와 기기 토큰으로 `connect_relay` 와 같은 일을 한다. `relay_id` 는 쓰는 릴레이, 없으면 `home` 이다. 있던 릴레이의 주소 origin 이 다르거나 이 기기 토큰이 아닌 토큰이 있었으면 `replacedOther` 가 참이다. 실패해도 동기화 연결은 남는다.
  - `sync_shared_relays()` 는 `SyncSharedRelays { relays, keylessProviders }` 다. 이 기기의 동기화 토큰을 쓰는 릴레이 ID 와, 동기화를 끊으면 키를 잃는 제공자다.
  - `sync_relay_in_use()` 는 이 서버의 릴레이를 지금 쓰는 중인지다(host `sync_relay_in_use`). 네트워크를 쓰지 않는다.
  - `sync_disconnect(force)` 는 그 릴레이를 먼저 끊는다(동기화를 끊고 나면 견줄 토큰이 없다). 결과 `SyncDisconnectView` 는 `Disconnected { revoked, keyless_providers }`, `RelayBlocked { cause: secret | settings, keyless_providers }`(릴레이를 못 끊어 동기화를 둠. `force` 면 이어 가고 릴레이 토큰이 남을 수 있다), `SyncFailed { code, relays, keyless_providers }`(릴레이는 끊었는데 동기화를 못 끊음)다. `keyless_providers` 는 끊은 릴레이의 토큰이나 설정에 없는 릴레이의 사본을 키로 쓰다가 키를 잃은 제공자다(사본을 지우면 구성을 다시 만든다, [D-93](../../adr/d-93-bind-relay-token-to-server.md)). 두 단계는 코어 런타임의 한 작업이라 부른 코루틴이 취소돼도 끝까지 돈다.

| 거절 | 갈래 |
| --- | --- |
| 연결 전 | `Sync { not_connected }`(서버에 아무것도 보내지 않는다) |
| 입력 꼴 | `Sync { bad_invite \| bad_link_code \| bad_recovery_link \| insecure_http \| bad_server_url }` |
| 서버 | `Sync { unreachable \| unauthorized \| invalid_code \| protocol \| server \| stale_key \| key_conflict \| no_recovery_key \| recovery_stale }` |
| 키·복구 | `Sync { wrong_passphrase \| recovery \| missing_secret \| secret \| rotation_in_progress }`, 그 밖 `already_connected`·`store`·`history_unavailable` |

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
- 프로필 앱 매칭은 `match.android_package` 만, 선택 텍스트 제외 앱은 `context.exclude_apps.android_package` 만 본다(D-75 작업 B). 데스크톱 목록은 Android 에서 맞추지 않는다. Android 앱 내장 기본값의 제외 목록은 비밀번호 관리자 패키지이고 데스크톱 두 목록은 비어 있다(`GlobalContextConfig::for_platform`). `config.android.yaml` 도 같은 값을 적는다.
- 아직 스키마에 없는 Android 기본값(`pipeline.mode: steps`(D-74))은 그 키를 더하는 작업이 이 파일에 함께 더한다.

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

- 레코드·열거 갈래(Kotlin `data class`)와 오류 갈래(`class X(...) : …Exception()`)의 필드 가운데 **글자를 담는 타입**이고 이름의 낱말이 내용을 뜻하는 목록 낱말 — `text`·`transcript`·`prompt`·`selection`·`raw`·`final`(D-72)·`original`(미리보기 조각의 원문, D-75 작업 C), 그리고 비밀을 뜻하는 `token`·`secret`·`uri`·`password`·`credential`(D-74 작업 F, 릴레이 토큰과 연결 URI)·`passphrase`·`link`·`invite`(D-75 작업 E, 동기화 키가 든 연결 코드·초대 링크와 복구 암호문구) — **로 시작하는** 것. `key` 는 넣지 않는다 — `keyPath`·`keyProblemProviders` 가 내용이 아닌 `String` 이라 늘 걸린다(API 키 값은 레코드에 싣지 않고 함수 인자로만 받는다). 둘 다 Kotlin 이 필드를 그대로 찍는 자리다(`toString()`, 예외 `message`).
    - 글자를 담는 타입: 타입 어디든 `kotlin.String`·`kotlin.ByteArray` 를 품는 것 — nullable, 중첩 `List`(`List<List<String>>`), `Map` 의 키·값, 그리고 그것을 가리키는 UniFFI 사용자 타입(`typealias Transcript = kotlin.String`, 같은 파일에서 찾는다). `textLen: UInt` 처럼 품지 않는 필드는 보지 않는다.
    - 이름은 camelCase 낱말로 나눠 본다: `finalText` → `final`·`text`, `rawPrompt` → `raw`·`prompt`. 낱말이 목록 낱말로 **시작하면** 걸리므로 복수형(`selections`)·파생형(`transcription`, `prompted`, `texture` 같은 우연한 겹침도)이 걸린다. 겹침으로 걸리면 이름을 바꾼다.
- 함수·생성자의 **인자**(바인딩의 `fun`·`constructor`, 콜백 인터페이스 메서드 포함) 가운데 위와 같은 규칙(글자를 담는 타입 + 목록 낱말로 시작하는 이름)에 걸리는 것. 앱이 내용·비밀을 평범한 `String` 으로 들고 와 넘기는 자리다. 예: `connect_relay` 의 `uri` 는 `SensitiveText` 다(Android 파사드는 동기화 입구처럼 `CharSequence` 로 받아 감싼다).
- `SensitiveText` 클래스가 `toString`·`equals`·`hashCode` 를 덮어쓰는 것. Rust 의 `Display`·`Debug`·`Eq`·`Hash` 를 UniFFI 로 내보내면 생긴다. `toString` 은 내용을 찍고, `equals`·`hashCode` 는 찍지는 않지만 내용 비교·해시를 Kotlin 에 연다(예: 같은 글인지 맞혀 보기, 해시를 로그에 남기기).

**보지 않는 것** — 이름으로 고른 목록이라 리뷰를 대신하지 않는다(금지 의존 검사와 같은 한계):

- 목록 낱말로 시작하지 않는 이름의 내용 필드(`body`, `content`, `note`, `value`, `selectedText` 의 `selected` 등). 그래서 내용을 담을 수 있는 `SettingValue.Text` 로 내용 칸(`llm.instructions`)을 받지 않도록 ffi 가 거절한다.
- 이름은 무해한데 **타입이 내용인** 필드(내용을 담은 레코드를 `entry` 같은 이름으로 싣는 것), 그리고 다른 파일에 정의된 사용자 타입. 레코드 타입 자체가 무엇을 뜻하는지는 리뷰가 본다.
- 함수 **반환값**의 `String`(Kotlin 이 그 값을 로그에 넣는지는 앱 코드 몫), 그리고 목록 낱말로 시작하지 않는 이름의 인자. 예: API 키 넣기 `set_api_key(name, value: String)` 의 `value` 는 키 값이지만 걸리지 않는다(`key` 를 목록에 넣지 않는 까닭은 위). 동기화 비밀의 입구(`sync_connect(input)` 등)도 `input` 은 목록 밖이라, 그 인자를 `String` 으로 되돌려도 걸리는 것은 `link`·`passphrase` 이름의 인자뿐이다 — 이름이 목록 밖인 인자는 리뷰가 본다.
- Kotlin 앱 코드가 `expose()` 한 값을 로그·예외에 넣는 것(D-75 리뷰).
- 일반 `class`(오류 갈래가 아닌 것)의 필드 — UniFFI 가 내는 공개 일반 클래스는 객체 핸들뿐이라 필드가 없다.
- 검사는 생성 Kotlin 의 꼴(`data class X (` 다음 줄마다 ``var `이름`: 타입``)에 기댄다. uniffi 판을 올려 꼴이 바뀌면 아래 실증으로 다시 본다.

검사를 고치거나 uniffi 판을 올린 뒤에는 생성물 사본에 걸려야 할 필드(`transcription: String`, `texts: List<List<String>>`, `rawText: ByteArray`, `finalText: Transcript`, `relayToken: String?`, `connectUri: String`, `secretValue: List<String>`, `linkCode: String`, `recoveryPassphrase: String?`, `inviteUrl: List<String>`)와 인자(`syncConnectRecovery(link: kotlin.String, …)`, 여러 줄 인자 목록의 `passphrase: kotlin.String?`, 콜백 메서드의 `prompt: kotlin.String`), `SensitiveText` 의 `equals` 를 넣어 실패하는지 본다(판단 기록의 구분력 표).

목록을 고치려면 스크립트의 `WORDS` 와 이 절을 함께 고친다. 내용 낱말과 겹치는 이름을 내용이 아닌 `String` 필드에 쓰고 싶으면 예외 목록을 두지 않고 이름을 바꾼다.

## 시험

- `cargo test -p talkloft-ffi`: ffi 를 Rust 라이브러리로 부른다. 임시 데이터 폴더와 가짜 콜백(`SecretStore`·`HostInfo`·`LogSink`)을 쓰고 키체인·네트워크·실제 데이터 폴더를 건드리지 않는다. 여는 것(폴더·기기 ID·기기 이름), 읽기, 쓰기 경로와 실행 중 구성 교체, 거절 코드, API 키 넣기·지우기·상태(저장소 실패는 「읽지 못함」), 값이 상태·오류에 나가지 않음, `SensitiveText` 의 `Debug`, 로그 출구가 내용을 가림, 처음 값이 Android 기본 설정(원격뿐·단축키 없음·이 기기 모델 칸 없음)임, Android 기본 YAML 이 Android 규칙으로는 통과하고 데스크톱 규칙으로는 세 자리에서만 걸림(`android_defaults_pass_only_under_android_rules`)을 본다.
- 받아쓰기 세션(`session_tests.rs`): 원격 STT·LLM 은 가짜 서버(wiremock), 오디오는 합성 신호(톤·무음), VAD 는 모델이 없어도 되는 Earshot 이다. 시작할 때 막는 넷(`no_stt`·`no_local_stt`·`vad_failed`·`busy`), 한 발화의 상태 알림·조각 수·음량·기록(`insert_unconfirmed`)과 `report_insert`, `recordHistory: false` 가 행을 남기지 않음, 48 kHz 리샘플, PCM 거절, 무음은 `EMPTY`, STT 실패는 `FAILED` 와 까닭 코드, 녹음 중 취소(기록은 `cancelled`, 전사 요청 없음), 정리 중 취소가 걸린 LLM 요청을 끊음, 던지는 콜백에도 끝까지 감, 선택 텍스트 맥락과 결과 `Debug` 에 내용이 없음, `context.max_chars` 를 넘는 선택이 줄어 쓰임, 미리보기 띠(`preview` 프로필의 띠·조각 오가기·`report_preview` 의 상태와 미리보기 열·수정 로그, 버리기의 `cancelled`, `FAILED` 뒤 `report_insert`, 폴백해도 `auto` 면 띠가 없음, 시크릿 칸의 띠, 세션 밖 `PreviewDraft`)를 본다.
- 릴레이(`relay_tests.rs`, 세션 쪽은 `session_tests.rs`): 루프백 임의 포트(`127.0.0.1:0`)에 띄운 실제 `talkloft-relay` 라우터(시험용 토큰 표, 업스트림은 wiremock)와 아무도 듣지 않는 루프백 주소를 쓴다. 연결이 토큰을 보안 저장소에만·설정에는 참조만 둠, 다시 연결이 다른 칸을 지킴, 틀린 URI·ID·공개 `http` 주소가 아무것도 쓰지 않음(보안 저장소의 `set` 도 부르지 않음), 끊기의 순서, 연결 확인 결과와 실패 코드(`unknown_relay`·`Auth`·`connect`·`unauthorized`), 전송 표시(통합 처리일 때만, 업스트림·클라우드 회사, 프로필의 `steps`), 통합 처리 받아쓰기가 릴레이를 거쳐 끝까지 감(연결 URI → 통합 처리 켜기 → 녹음 → 릴레이 결과 입력·기록, 기록의 `prompt_version_id` = 릴레이 판, `WARMING` 이 켜졌다 꺼짐, `CLEANING` 없음), 릴레이만 있는 기기의 시작과 닿지 않을 때의 `FAILED`·`relayOutcome`, 닿지 않을 때 원격 단계별 폴백을 본다.
- **결정적 단계 동등**(D-72 「결과가 같은지 보는 방법」 첫 줄, `manifest_items_give_the_same_deterministic_result_through_ffi_and_core`): 합성 시험 픽스처 `eval/fixtures/synthetic-manifest.yaml`(매니페스트 형식, 새로 지은 문장 — 개인 평가 매니페스트는 저장소에 없다, [D-83](../../adr/d-83-private-eval-manifest.md))의 모든 발화를 그 프로필로, ffi 겉면(가짜 서버가 `verbatim` 을 전사로, `expected` 를 정리 결과로 줌)과 core 직접 호출(같은 구성, 프로세스 안 가짜 제공자)로 돌려 사전 치환 글·프롬프트 버전(내용 주소)·정리 제공자·건너뛴 까닭·출력 검사 기록·최종 글이 모두 같은지 본다.
- **조각 경계 동등:** 같은 16 kHz PCM 을 `feed` 로 넣은 경계(기록의 `chunks_json`)가 `ChunkSegmenter` 에 바로 넣은 경계와 같다. CI 는 Earshot·합성 신호로 돈다. Silero·실제 말소리(공개 음성 파일, 평가 오디오 아님)는 `TALKLOFT_SILERO_MODEL`·`TALKLOFT_SPEECH_WAV` 가 있을 때만 돈다(`ignored`, 만드는 법은 시험 주석). Android(arm64)와 macOS 의 경계 비교는 작업 F 다.
- 동기화(`sync_tests.rs`): 동기화 서버의 릴레이(릴레이 없는 서버의 제안은 `null`, 토큰 복사, 끊기의 순서, 지운 키와 `replacedOther`, 토큰 저장 실패, 못 끊는 릴레이와 `force`, 릴레이만 끊긴 실패), 부르는 때의 판정 표(`should_run`), 연결 전에는 어느 때도 서버에 묻지 않고 `not_connected`, 틀린 입력이 그 글자를 오류에 싣지 않고 아무것도 쓰지 않음, 그리고 **루프백 임의 포트(`127.0.0.1:0`)에 띄운 실제 `talkloft-sync-server`**(임시 데이터 폴더, 시험이 끝나면 멈춤)와 ffi 겉면만으로 두 기기를 끝까지 돌림: 초대 → 흐름 기다림 동안 트리거가 묻지 않음 → 복구 암호문구(짧으면 `recovery`) → 첫 동기화 → 바뀐 5초 뒤(올릴 것이 있을 때만)·IME 1분 간격·겹친 두 트리거 중 하나만 → 연결 코드(`SensitiveText`, `Debug` 에 없음) → 둘째 기기의 미리보기·합치기로 용어가 옴 → 같은 코드 두 번은 `invalid_code` → 기록 몫은 처음에 꺼짐 → 받은 프로필이 열린 코어의 실행 중 구성(앱 매칭)에 바로 들어감(첫 동기화와 평소 동기화, `poll_settings`) → 기기 목록·해제 → 해제된 기기의 `unauthorized`·할 일 → 연결 끊기(키·토큰 지움, 로컬 값은 남음) → 복구 초대와 틀린·맞는 암호문구 → 바꾸기. 그리고 같은 길을 자식 프로세스에서 전역 로그 출구(`install_log_sink(Trace)`, `talkloft_core::test_support::run_log_child`)로 돌려 비밀 10개(초대 코드, 복구 초대 코드, 연결 코드와 그 안의 연결 토큰·동기화 키, 보안 저장소의 동기화 키, 두 기기의 기기 토큰, 맞는·틀린 복구 암호문구)가 어느 줄에도 없음을 본다. 동기화 서버의 릴레이 쓰기(성공·토큰 저장 실패)와 제안(성공·401·5xx)도 그 길에 있다(`sync_secrets_stay_out_of_the_log`, 캡처가 돌았는지 「줄이 있다」 단언을 먼저 둔다).
- Kotlin/JVM(D-72 사용자 결정 5): `apps/android` 의 `:core-bridge` 단위 시험 `RealFfiTest` 가 생성 바인딩과 JNA 로 호스트용 `libtalkloft_ffi.dylib`/`.so` 를 불러 한국어·이모지·결합 문자·긴 글의 왕복, 빈 글, 오류 갈래(`Config`·`Storage`·`Auth`), 코루틴 취소, 콜백(`SecretStore`·`LogSink`)이 던진 Kotlin 예외, 닫은 객체, `SensitiveText`, 파사드 시나리오 표를 본다(목록은 android.md 「시험」). CI 는 `ffi-bindings` 잡이 바인딩을 다시 만든 그 라이브러리로 돈다: `./gradlew :core-bridge:testDebugUnitTest -Ptalkloft.hostFfiDir=target/debug`. 바인딩과 라이브러리의 체크섬이 어긋나도 여기서 실패한다.
- `RealFfiTest` 에 세션 겉면(진행 중 HTTP 를 끊는 취소, `SessionListener` 콜백 예외)을 더하는 것은 남았다(작업 C 판단 기록 「남은 것」).

## 다음 작업이 더할 자리

| 작업 | 더하는 것 |
| --- | --- |
| D | 동기화 겉면과 `Sync` 갈래는 D-75 작업 E 가 더했다(「동기화」). 남은 것: 메모리 서버(D-71 작업 A 의 전송 trait)로 도는 시험은 두지 않고 실제 서버 시험으로 대신했다 |
| C 후속 | `RealFfiTest` 에 세션 겉면 — 이제 `SettingValue.Map` 으로 원격 STT 제공자를 만들 수 있다(D-75 작업 D). APK 의 ONNX Runtime 고지는 D-75 작업 D 가 넣었다 |
| D-75 C | 미리보기 띠(`insertMode` 가 `PREVIEW` 일 때, 기록의 `output_mode`), 선택 텍스트를 선택 끝 뒤에 넣기 |
| D-75 | 릴레이 화면·`relayOutcome` 문구는 작업 D 가 넣었다(android.md 「화면」). 동기화 화면·겉면은 작업 E 가 넣었다(android.md 「동기화」) |
