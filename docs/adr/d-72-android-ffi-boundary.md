# D-72 Android 가 쓰는 공용 FFI 크레이트와 그 경계

- 상태: 제안 (2026-11-26). 사용자 결정(2026-11-26): 2단계([phase2](../guides/plan/phase2.md)) 가운데 iOS·Windows 를 뺀 나머지를 진행한다. D-71 이 정한 순서대로 이 결정은 「2단계 로드맵」 1(코어 확장: UniFFI 바인딩, 데스크톱과 모바일 결과가 같은지 평가로 확인)을 Android 에 대해 정한다. 아래 「사용자 결정 필요」의 다섯 자리는 아직 고르지 않았고, 본문은 작성자 추천 쪽으로 쓰였다. 나머지는 작성자 판단이다.
- 원본: [phase2](../guides/plan/phase2.md) 「2단계 아키텍처」·「서버 역할과 배치」·「모바일」·「보안과 프라이버시」·「2단계 로드맵」, [D-71](d-71-self-hosted-sync.md) 「모바일(Android) 경계」·「다음 결정에 넘김」, [D-21](d-21-workspace.md)·[저장소와 크레이트 구조](../guides/design/workspace.md)(core 는 OS·UI·네트워크를 모른다, 의존은 아래로만), [D-08](d-08-provider-interface.md)·[제공자 인터페이스](../guides/design/providers.md) 「2단계에서 바뀌는 것」(UniFFI 로는 trait 이 아니라 세션 단위 API 만), [D-24](d-24-logging.md)·[로그와 진단 정보](../guides/design/logging.md)(`Sensitive<String>`), [D-14](d-14-evaluation.md)·[평가](../guides/design/evaluation.md), [D-40](d-40-defer-windows-support.md)(Windows 보류).
- 설계: `docs/guides/design/ffi.md` 는 작업 B 가 새로 쓴다. 그때까지 이 문서의 「결정」이 설계 초안이다.

Android IME 는 Kotlin 앱이고, 받아쓰기 파이프라인(조각 나누기 뒤 STT 체인, 사전 치환, 프롬프트 조립, 출력 검사, 기록)과 동기화 클라이언트는 Rust 에 있다. 1단계는 이것을 위해 core 를 OS·UI·네트워크와 떼어 두었다. 이 결정은 그 Rust 코드를 Kotlin 에 내보내는 크레이트 하나와, 그 너머로 무엇이 오가고 무엇이 오가지 않는지를 정한다. Android 앱 자체(IME 화면, 녹음 흐름, 키보드 UX, 권한 안내)는 D-75 몫이고, 이 결정은 그 앱이 기댈 경계만 정한다.

## 지금 있는 것

- `talkloft-core` 는 Tauri·OS API·reqwest·transcribe-cpp·cpal 을 모른다(금지 의존 검사 `scripts/check-forbidden-deps.sh`). Android 에 그대로 올라간다.
- `talkloft-store` 는 `rusqlite`(`bundled`)라 SQLite 를 함께 빌드한다. Android 의 시스템 SQLite 에 기대지 않는다.
- `talkloft-llm` 은 reqwest(`rustls`)로 OpenAI 호환·Anthropic LLM 과 원격 STT(D-55)를 부른다. OS 에 묶인 것은 TLS 신뢰 저장소뿐이다.
- `talkloft-runtime` 은 조립(`Assembly`), 설정 쓰기 경로와 실행 중 설정 교체(D-27), 이 기기 ID, 비밀 저장(`SecretStore` trait 과 keyring 구현), 데이터 폴더 위치(macOS·Windows 만, 그 밖의 OS 는 `None`), 로그 초기화(파일 appender), 녹음(`talkloft-audio` 의 cpal)과 로컬 STT(`talkloft-engine`, 엔진 워커 프로세스)를 모두 안다. **Android 가 runtime 을 통째로 쓰면 cpal·transcribe-cpp·keyring·엔진 워커가 따라온다.**
- `talkloft-audio` 의 조각 나누기(`ChunkSegmenter`, Silero·Earshot VAD, 약한 조각 판정 D-67)는 cpal 녹음과 같은 크레이트에 있다. Silero 는 `vad-rs` 가 ONNX Runtime(`ort`)으로 돌린다.
- D-71 작업 A 가 `talkloft-sync-proto`·`talkloft-sync` 를 만드는 중이다. `talkloft-sync` 는 `sync-proto`·`store`·`config` 에만 의존하고 core 를 모르며, 플랫폼 기능(비밀 저장·지금 시각·기기 이름)을 trait 으로 받는다. 이 결정은 그 크레이트 이름·모양을 D-71 문서대로 본다.

## 결정

### 크레이트 배치

```mermaid
flowchart TB
    subgraph bins[실행 파일·라이브러리 산출물]
        app["talkloft-app<br/>(Tauri)"]
        cli["talkloft<br/>(CLI)"]
        ffi["talkloft-ffi (새)<br/>cdylib · UniFFI"]
    end
    runtime["talkloft-runtime<br/>데스크톱 조립: keyring · 데이터 폴더 · 파일 로그 · 녹음 · 로컬 STT"]
    host["talkloft-host (새)<br/>호스트 중립 조립 · 설정 쓰기 경로 · 동기화 구동"]
    sync[talkloft-sync]
    llm[talkloft-llm]
    audio["talkloft-audio<br/>(capture 기능 = cpal)"]
    engine[talkloft-engine]
    core[talkloft-core]
    store[talkloft-store]
    config[talkloft-config]
    proto[talkloft-sync-proto]

    app --> runtime
    cli --> runtime
    runtime --> host
    runtime --> engine
    runtime --> audio
    ffi --> host
    ffi --> audio
    host --> sync
    host --> llm
    host --> core
    host --> store
    host --> config
    sync --> proto
    sync --> store
    sync --> config
    llm --> core
    audio --> core
    engine --> core
    core --> store
    store --> config
```

- **`talkloft-ffi`(새, `crates/ffi/`)** 가 Kotlin 에 내보내는 유일한 크레이트다. `crate-type = ["cdylib", "staticlib", "lib"]` 로 Android 에는 `libtalkloft_ffi.so` 하나가 나간다(`staticlib` 은 나중의 iOS 용, `lib` 은 Rust 시험용). 동기화만 따로 내보내는 크레이트를 두지 않는다(D-71).
- **`talkloft-host`(새, `crates/host/`)** 는 runtime 에서 호스트 중립인 부분을 떼어 담는다: 설정 DB 를 열고 쓰는 경로와 실행 중 설정 교체(D-27), 조립(`Assembly` 가운데 원격 STT·LLM 체인, 사전·프로필·프롬프트), 이 기기 ID, `SecretStore` trait 과 메모리 구현, 동기화를 언제 돌릴지 묻는 쪽이 부르는 진입점(`sync_now`)과 받은 값을 쓰기 경로로 얹기·보류·변경 기록 `sync`(D-71 작업 C 의 runtime 몫 가운데 OS 를 모르는 부분). host 는 데이터 폴더를 **값으로 받는다** — 위치를 OS 로 정하는 일(`paths::data_dir`)은 runtime 에 남는다. host 에는 cpal·transcribe-cpp·keyring·Tauri·파일 로그 appender 가 없다(금지 의존 검사에 더한다). 이렇게 나누는 것은 「사용자 결정 필요」 1 이다.
- runtime 은 host 위에 데스크톱 것만 얹는다: keyring `SecretStore`, 데이터 폴더 위치, 파일 로그와 진단 정보 내보내기, 녹음(cpal), 로컬 STT(엔진 워커)와 모델 관리, 보관 오디오. 앱·CLI 는 지금처럼 runtime 을 쓰고 동작은 바뀌지 않는다.
- **`talkloft-audio` 의 cpal 은 `capture` 기능(기본 켜짐) 뒤로 옮긴다.** ffi 는 `default-features = false` 로 조각 나누기(`ChunkSegmenter`)·리샘플링·VAD 만 쓴다. audio 는 바뀌는 의존이 cpal 하나라 크레이트를 나누지 않고 기능으로 가른다.
- ffi 가 쓰지 않는 것: `talkloft-platform`(단축키·포커스 앱·선택 텍스트 읽기·붙여넣기·권한, 데스크톱 셸 전용), `talkloft-engine`(로컬 STT, 「사용자 결정 필요」 3), `talkloft-mcp`, `talkloft-eval` 의 실행기(시험에서만 쓴다, 아래 「결과가 같은지」), Tauri.

### 무엇을 내보내는가

Kotlin 이 보는 겉면은 **객체 몇 개와 콜백 인터페이스 몇 개**다. core 의 trait(`SttProvider`·`LlmProvider`·`AudioSource`)은 내보내지 않는다(providers.md 「2단계에서 바뀌는 것」: 세션 단위 API 만).

| 겉면 | 하는 일 | 비고 |
| --- | --- | --- |
| `TalkloftCore`(객체) | 데이터 폴더 경로·호스트 콜백을 받아 연다. 설정 DB·기록 DB·이 기기 ID 를 열고 조립을 만든다. 설정 바뀜을 받으면 조립을 다시 만든다 | 앱 프로세스에 하나. 안에 tokio 런타임 하나 |
| 설정 읽기 | 프로필 목록·이름·말투, 사전(용어·치환), 기기 설정 가운데 Android 가 쓰는 칸, API 키 상태(있음·없음·읽지 못함, 값은 싣지 않음) | 읽기는 화면용 평범한 레코드(내용 아님) |
| 설정 쓰기 | 칸 저장·프로필·사전 항목 더하기·지우기를 D-27 쓰기 경로(트랜잭션 → 검증 → 커밋 → 실행 중 교체)로. 거절은 `code`(D-70 방식) | 화면 범위는 D-75. 경로는 데스크톱과 같다 |
| API 키 넣기·지우기 | `keychain:<이름>` 참조의 값을 `SecretStore` 에 쓴다 | 아래 「저장소」 |
| `DictationSession`(객체) | 받아쓰기 한 번: 시작(프로필 결정 재료 = 입력 대상 앱 패키지 이름, 선택 텍스트 맥락), PCM 공급, 끝, 취소. 끝나면 결과 하나 | 아래 「받아쓰기 세션」 |
| 기록 | 최근 발화 목록·한 발화·수정 로그 저장(`fix_last` 에 해당하는 고치기) | 기록 화면 범위는 D-75 |
| 동기화 | 연결(초대 링크·`talkloft-sync:` URI 해석), 첫 동기화의 합치기·바꾸기 미리보기, `sync_now`, 상태(마지막 시각·올리지 못한 수·보류 수), 기기 목록·해제, 연결 끊기, 새 기기 연결용 URI 만들기 | D-71 「모바일(Android) 경계」. 클라이언트에는 타이머가 없다 |
| 진단 | 판 번호, 빌드 정보, 데이터 폴더 상태 | 진단 정보 내보내기는 D-75 |

콜백 인터페이스(Kotlin 이 구현해 넣는 것):

| 콜백 | 받는 것 | Android 구현 |
| --- | --- | --- |
| `SecretStore` | `get(name)`·`set(name, value)`·`delete(name)`. runtime 의 같은 이름 trait 과 같은 약속(없으면 `None`, 실패는 OS 사유 문장, 값은 오류에 넣지 않음) | Android Keystore(아래 「저장소」) |
| `HostInfo` | 기기 이름(동기화 기기 목록용), 플랫폼 이름 | `Build.MODEL` 또는 사람이 정한 이름 |
| `SessionListener` | 세션 진행: 상태(듣는 중·전사 중·정리 중), 조각 하나가 전사됨(수만, 내용 없음), 음량 | 녹음 화면 표시(D-75) |
| `LogSink` | 로그 한 줄(수준·대상·문장). 문장은 이미 가려진 것이다 | logcat |

- 지금 시각은 콜백으로 받지 않는다. Rust 가 시스템 시계를 읽고, 시험은 host 안의 시계 trait 을 가짜로 바꾼다(D-71 이 말한 「지금 시각」 trait 은 sync 안에 남고 ffi 는 시스템 시계를 넣는다).
- **오디오는 콜백이 아니라 밀어 넣기다.** Kotlin 이 `AudioRecord` 로 읽은 PCM 을 `DictationSession.feed(samples, sample_rate)` 로 넣는다. Rust 가 Kotlin 에 오디오를 달라고 부르지 않는다. 녹음 장치·권한·포커스는 호스트가 다룬다.
- **네트워크는 콜백이 아니다.** STT·LLM·동기화 요청은 지금처럼 Rust 의 reqwest 가 보낸다. Kotlin 의 OkHttp 로 넘기려면 llm·sync 의 전송을 모두 trait 뒤로 옮겨야 하고, 같은 요청이 데스크톱과 Android 에서 다른 HTTP 구현을 지나 「결과가 같은지」가 흐려진다. OS 에 묶인 TLS 신뢰 저장소는 `rustls-platform-verifier` 로 Android 시스템 저장소를 쓴다(아래 「확인할 것」).

### UniFFI 를 쓰는 방식

- **proc-macro 방식**(`#[uniffi::export]`, `#[derive(uniffi::Record)]`, `uniffi::setup_scaffolding!()`)이다. UDL 파일은 두지 않는다. 겉면이 Rust 타입 옆에 있어야 타입을 고칠 때 겉면이 함께 바뀐다.
- UniFFI 판은 작업 B 가 그때의 판을 워크스페이스 `[workspace.dependencies]` 에 고정하고, 바인딩 생성기(`uniffi-bindgen`)는 같은 판의 `uniffi` 크레이트로 워크스페이스 안 실행 파일(`cargo run -p talkloft-ffi --bin uniffi-bindgen`)로 둔다. 생성기와 런타임 판이 어긋나면 체크섬 검사로 실행 때 실패하기 때문이다.
- **비동기:** 오래 걸리는 메서드(세션 끝, `sync_now`, 설정 쓰기, 연결)는 `async fn` 으로 내보내고 Kotlin 에서는 `suspend fun` 이다. `#[uniffi::export(async_runtime = "tokio")]` 로 core 와 같은 tokio 위에서 돈다. Kotlin 코루틴을 취소하면 Rust 퓨처가 버려지는데, 받아쓰기는 그것만 믿지 않고 `DictationSession.cancel()` 이 core 의 `CancelToken` 을 켠다(providers.md 「동시성과 취소」와 같은 길).
- 블로킹 호출(SQLite)은 지금처럼 `spawn_blocking` 안이다. Kotlin 은 어떤 메서드도 메인 스레드에서 블로킹으로 기다리지 않는다(동기 메서드는 설정 읽기처럼 짧은 것만).
- **오류 꼴:** `#[derive(uniffi::Error)]` 열거 하나(`TalkloftError`)다. 갈래는 `Config { code, key_path }`(설정 검증 거절, D-70 의 `code`), `Storage { code }`, `Network { kind }`(llm 의 HTTP 오류 분류), `Auth { reference }`(`keychain:<이름>`), `NotReady { reason }`(데스크톱 `NotReadyReason` 과 같은 까닭 코드), `Sync { code }`, `Cancelled`, `Internal { code }`. **화면 문구는 Kotlin 이 코드로 고른다** — Rust 오류 문장은 Kotlin 에 넘기지 않고 Rust 로그에만 남긴다(D-70 「백엔드는 문장 대신 구조를 넘긴다」를 그대로 쓴다). 오류에는 받아쓴 내용·선택 텍스트·API 키를 싣지 않는다.
- **패닉:** UniFFI 가 내보낸 함수의 패닉을 잡아 Kotlin 예외로 바꾸므로, ffi 산출물은 `panic = "unwind"` 를 유지한다. 잡힌 패닉은 `Internal` 로 보고하고 그 `TalkloftCore` 는 다시 연다.
- 이름은 플랫폼 중립이다(`SecretStore`, `HostInfo`). ffi 의 공개 겉면에 JNI·Android 타입을 두지 않는다. Android 전용 초기화(아래 TLS)는 `#[cfg(target_os = "android")]` 안에 둔다. 그래서 같은 크레이트로 Swift 바인딩을 만드는 길(iOS)을 막지 않는다. iOS 는 이번 범위 밖이고 Swift 바인딩은 만들지 않는다.

### `Sensitive<String>` 을 FFI 너머로 지킨다

받아쓴 내용은 Kotlin 에 넘어가야 한다(IME 가 `commitText` 로 입력한다). 지키는 것은 「Kotlin 쪽에서도 로그·`toString` 으로 새지 않는 것」이다.

- **내용은 레코드의 `String` 필드로 내보내지 않는다.** UniFFI 레코드는 Kotlin `data class` 가 되고, `data class` 의 `toString()` 은 모든 필드를 찍는다. `Log.d("x", "$result")` 한 줄이 받아쓴 글을 logcat 에 남긴다.
- 대신 **객체 `SensitiveText`** 로 감싼다(`#[derive(uniffi::Object)]`). Kotlin 에서는 핸들이라 `toString()` 이 내용을 찍지 않는다. 꺼내는 메서드는 `expose(): String` 하나, 로그에 남겨도 되는 수치는 `charLen()` 이다. core 의 `Sensitive::expose` 와 같은 약속이다 — Kotlin 은 입력하는 자리(`commitText`)와 화면에 보이는 자리에서만 `expose()` 를 부른다.
- 들어오는 내용(선택 텍스트 맥락, 사람이 고친 글)도 `SensitiveText` 로 받는다(`SensitiveText(value)` 생성자). 받은 쪽 Rust 는 바로 `Sensitive<String>` 으로 옮긴다.
- 내용이 아닌 것(프로필 이름, 사전 용어, 앱 패키지 이름, 상태 코드)은 평범한 `String` 이다. 사전 용어는 사용자 파일이라 가리지 않는다(config.md 와 같은 기준).
- **API 키**는 `SecretStore` 콜백과 「API 키 넣기」에서만 `String` 으로 FFI 를 건넌다. Rust 는 받자마자 `SecretString` 으로 감싸고, Kotlin 구현은 값을 로그에 남기지 않는다(구현 안내 규칙 5). 키 상태를 돌려주는 메서드는 값을 싣지 않는다.
- **로그:** Rust 의 `tracing` 은 `LogSink` 로 logcat 에 간다. Rust 쪽 내용은 이미 `Sensitive` 라 `<redacted len=N>` 만 나간다. 내용 디버그 모드(logging.md)는 Android 에서 켜지지 않게 한다(첫 판). 릴리스 빌드의 기본 수준은 `info` 다.
- **검사:** 생성된 Kotlin 에서 레코드(`data class`)의 `String` 필드 이름이 내용을 뜻하는 목록(`text`·`transcript`·`prompt`·`selection`·`raw`·`final`)에 걸리면 실패하는 스크립트(`scripts/check-ffi-sensitive.sh`)를 CI 에 둔다. 이름으로 고른 목록이라 리뷰를 대신하지 않는다(금지 의존 검사와 같은 한계).

### 받아쓰기 세션

```mermaid
sequenceDiagram
    participant K as Kotlin (IME)
    participant F as talkloft-ffi
    participant H as host · core
    participant N as 원격 STT·LLM
    K->>F: start(app_package, selection?)
    F->>H: 프로필 결정 · 체인 고르기 · ChunkSegmenter
    loop 녹음하는 동안
        K->>F: feed(PCM, sample_rate)
        F->>H: 리샘플링(16 kHz) → VAD → 조각
        H->>N: 조각마다 전사(문맥 prompt)
        F-->>K: SessionListener: 조각 전사됨(수만)
    end
    K->>F: finish()
    H->>N: LLM 정리(체인)
    H->>H: 출력 검사 · 기록 DB 쓰기
    F-->>K: DictationOutcome(SensitiveText, 상태, 쓴 제공자)
    K->>K: commitText(outcome.text.expose())
```

- 세션 안의 일은 데스크톱 녹음 세션과 같은 core 경로(`RecordingSession` → `StreamingTranscriber` → `SttChain` → `Replacer` → `Cleaner` → `LlmChain` → 기록)다. 다른 것은 오디오 출처(cpal 대신 `feed`)와 STT 칸(이 기기 칸 없음)뿐이다.
- 조각 나누기는 기기에서 한다(VAD 조각 스트리밍, D-30). VAD 는 데스크톱 기본과 같은 Silero 다 — 「사용자 결정 필요」 2.
- **첫 판의 STT 는 원격뿐이다**: 원격 STT 제공자(OpenAI 전사 API 형식, D-55)와 D-73 이 더할 클라우드 STT. 이 기기 칸이 없으므로 체인이 모두 실패하면 그 발화는 실패이고(데스크톱처럼 이 기기로 폴백하지 않는다), 결과 상태로 알린다. Android 의 기기 안 로컬 STT 는 「사용자 결정 필요」 3.
- LLM 체인의 끝에는 지금처럼 `raw`(사전 치환까지 한 원문)가 붙는다. LLM 서버에 닿지 않아도 사전 치환한 원문은 입력된다.
- 프로필 결정 재료는 입력 대상 앱의 패키지 이름(`EditorInfo.packageName`)이다. 데스크톱의 번들 ID 와 같은 자리(`app_id`)에 넣는다. 프로필의 대상 앱 규칙이 Android 패키지를 어떻게 적는지는 D-75 몫이다(아래 「다음 결정에 넘김」).
- 결과의 입력(붙여넣기)은 호스트가 한다. 데스크톱의 출력 방식(`output_mode`, 읽기 영수증, 클립보드 복원)은 ffi 에 없다. 기록의 입력 결과 칸은 Kotlin 이 `commitText` 결과를 `report_insert(utterance_id, result)` 로 알려 채운다.
- **통합 처리(D-74)를 위한 자리:** 세션 API 는 「PCM 을 넣고 결과 하나를 받는다」라서, 기기가 조각을 나눠 원격 STT·LLM 을 각각 부르든 릴레이에 오디오를 흘려 보내든 Kotlin 쪽 호출은 같다. 어느 길인지는 조립(host)이 설정으로 고른다. `PipelineProvider`(providers.md)는 host 의 조립에 들어가고 ffi 겉면은 바뀌지 않는다.

### 저장소

- **설정 DB·기록 DB 는 데스크톱과 같은 SQLite 파일이다**(`settings.db`, `talkloft.db`, 같은 스키마·마이그레이션, `rusqlite` 의 `bundled`). Android 용 스키마를 따로 두지 않는다. 동기화(D-71)가 같은 행을 주고받으므로 스키마가 하나여야 한다.
- **위치는 Kotlin 이 정해 넘긴다:** `Context.getNoBackupFilesDir()` 아래 `talkloft/data/`. Rust 는 Android 의 경로를 짐작하지 않는다(host 는 데이터 폴더를 값으로 받는다). `filesDir` 가 아니라 `noBackupFilesDir` 인 까닭은 둘이다.
    - Android 자동 백업은 `filesDir` 를 Google 계정의 백업으로 올린다. 받아쓰기 기록이 사용자가 고르지 않은 클라우드로 간다(phase2 「보안과 프라이버시」의 원칙을 어김).
    - `device_id` 파일이 백업에서 새 휴대폰으로 복원되면 두 기기가 같은 기기 ID 를 갖는다. D-71 의 충돌 규칙(`(updated_at, updated_by)`)과 기기 토큰이 깨진다.
- 데이터 폴더 안의 모양은 데스크톱과 같다(`device_id`, DB 파일). 보관 오디오(`keep_recent_audio`)와 파일 로그는 Android 첫 판에 없다 — 기기 설정의 그 키는 Android 기본값에서 꺼져 있고, 켜는 화면을 두지 않는다.
- **Android 기본 설정:** `talkloft-config` 의 OS 기본값에 Android 를 더한다(지금은 Windows 가 아니면 macOS 기본값이다). Android 기본은 STT 방식 원격, 전역 단축키 없음, 오디오 장치 기본, 로컬 엔진 칸 없음이다. 데스크톱 전용 키(단축키, 출력 방식)는 스키마에 남고 Android 에서는 읽기만 하고 쓰지 않는다. 그래서 동기화로 받은 프로필의 전용 단축키는 Android 에서 검증 대상이 아니다(D-71 「합친 결과가 이 기기에서 틀릴 때」의 단축키 겹침은 Android 에서 생기지 않는다).
- **비밀(API 키·동기화 기기 토큰·동기화 키):** Android Keystore 는 임의의 값을 담는 저장소가 아니라 키를 담는 곳이다. 그래서 Keystore 안에 AES-256-GCM 키 하나(별칭 `talkloft-secrets`, 사용자 인증을 요구하지 않음, 가능하면 StrongBox)를 두고, 비밀 값은 그 키로 암호화해 `noBackupFilesDir/talkloft/secrets/` 아래 이름별 파일로 둔다. Keystore 키는 기기 밖으로 나가지 않으므로 그 파일이 백업·복사돼도 다른 기기에서 열리지 않는다. Jetpack Security(`EncryptedSharedPreferences`)는 쓰지 않는다(더 관리되지 않는 라이브러리다, 「확인할 것」).
- **참조 꼴은 그대로 `keychain:<이름>` 이다.** Android 에서도 `keychain:anthropic` 은 `SecretStore.get("anthropic")` 이다. 참조 꼴을 플랫폼마다 바꾸면 동기화되는 프로필·설정(제공자 정의는 동기화하지 않지만, YAML 내보내기를 다른 기기로 가져가는 일)이 기기마다 깨진다. 이름이 「키체인」인 것은 감수한다(「대가」). `env:<변수>` 참조는 Android 에서 늘 「없음」이다.
- 사용자 인증을 요구하지 않는 까닭: 잠금 화면을 바꾸면 인증을 요구하는 Keystore 키는 무효가 되고, IME 는 잠금 화면 위에서도 뜬다. 대가는 기기 잠금이 풀린 상태의 그 앱 프로세스는 비밀을 읽을 수 있다는 것이다 — 데스크톱 키체인과 같은 수준이다.
- Keystore 키가 사라지거나 열리지 않으면(제조사 Keystore 결함, 앱 데이터 지움) 비밀은 「읽지 못함」이다(데스크톱의 키 상태 셋과 같다). 사람이 다시 넣는다. 동기화 키를 잃으면 D-71 의 복구 흐름(암호문구)이나 다른 기기의 QR 로 다시 연결한다.

### 동기화를 Android 에서 돌리는 때

D-71 은 「언제 돌릴지는 호스트가 정한다」고 했다. Android 호스트는 다음 때 `sync_now` 를 부른다(「사용자 결정 필요」 4).

- IME 가 뜰 때(데스크톱의 「앱 시작」에 해당, 마지막 동기화에서 1분이 지났을 때만), 앱의 설정 화면을 열 때, 「지금 동기화」, 동기화 몫의 설정이 바뀐 5초 뒤(앱 프로세스가 살아 있을 때만).
- 켜져 있으면 **WorkManager 의 주기 작업 15분**(WorkManager 가 허락하는 가장 짧은 주기다), 조건은 「네트워크 연결됨」. Doze·제조사 백그라운드 제한이 이 주기를 미룰 수 있다 — 다른 기기의 변경이 15분보다 늦게 올 수 있다는 것을 동기화 화면에 적는다(D-75).
- 받아쓰기는 동기화를 기다리지 않는다(D-71 「오프라인」).

### QR

- ffi 는 `talkloft-sync:` URI 를 해석하는 함수와 새 기기 연결용 URI 를 만드는 함수만 내보낸다(형식은 D-71 작업 A). 카메라로 QR 을 읽는 것과 QR 그림을 그리는 것은 호스트 몫이다(D-75).
- URI 에는 동기화 키가 들어 있다. Kotlin 은 읽은 글자를 `SensitiveText` 로 넘기고 로그에 남기지 않는다.

### 결과가 같은지 보는 방법

phase2 의 「MVP 평가 세트로 데스크톱과 모바일 결과가 같은지 확인한다」를 두 층으로 나눈다. 모델이 끼는 단계(STT·LLM 응답)는 같은 입력에도 실행마다 달라질 수 있으므로 글자 일치를 요구하지 않는다.

| 층 | 무엇을 | 같다의 기준 | 어디서 |
| --- | --- | --- | --- |
| 결정적 단계 | 매니페스트(`eval/manifest.yaml`, 저장소에 있음)의 `verbatim` 을 STT 결과로 주는 가짜 STT → 사전 치환 → 프롬프트 조립(`prompt_version` 내용 주소) → `expected` 를 주는 가짜 LLM → 출력 검사 판정 → 최종 글 | **글자·해시·판정 모두 같음.** core 를 직접 부른 결과와 ffi 겉면으로 부른 결과를 비교한다 | 호스트 CI(Rust 시험), 그리고 Kotlin/JVM 호스트 시험(「사용자 결정 필요」 5) |
| 조각 나누기 | 같은 PCM(공개 음성 파일: 엔진 연기 시험의 transcribe.cpp 예제 음성)을 `feed` 로 넣은 조각 경계·약한 조각 판정 | **같음**이 목표. Android(arm64·ONNX Runtime Android)와 macOS 의 부동소수 차이로 갈리면 VAD 프레임 하나(30 ms) 안인지 보고 「확인할 것」으로 다시 본다 | 호스트 CI(aarch64 macOS), 기기(작업 F) |
| 모델 단계 | 개인 평가 세트(오디오는 저장소에 없음)를 같은 원격 STT·LLM 서버로 데스크톱 `talkloft eval` 과 Android 기기 실행기에서 돌린 지표(CER, 용어 정확도, 출력 검사 실패율, 꼬리 지연) | **데스크톱 두 번 실행 사이의 차이 안.** 먼저 데스크톱을 두 번 돌려 실행 사이 폭을 재고, Android 결과가 그 폭 안이면 같다. 꼬리 지연은 망이 달라 따로 적고 판정하지 않는다 | 로컬만(작업 F), 결과 요약을 `eval/reports/` 에 커밋 |

- 개인 평가 오디오를 기기에 올리는 것은 작업 F 의 실행 중에만이다. `adb push` 로 앱 전용 폴더에 넣고 실행이 끝나면 지운다. 저장소·CI 에는 넣지 않는다(D-14).
- **CI 는 에뮬레이터를 돌리지 않는다.** 결정적 단계 시험은 호스트(macOS·Linux)에서 ffi 를 Rust 라이브러리로 부르는 `cargo test -p talkloft-ffi` 와, 호스트용으로 빌드한 `libtalkloft_ffi.dylib`/`.so` 를 생성된 Kotlin 바인딩(JNA 로 네이티브 라이브러리를 읽는다)으로 JVM 에서 부르는 Kotlin 시험이다. Kotlin 시험은 바인딩이 한국어 UTF-8·빈 글·긴 글·오류 갈래·취소·`SensitiveText` 를 제대로 나르는지 본다.
- Android 대상 빌드는 CI(Linux)에서 **빌드만** 한다(`cargo ndk`). 시험은 호스트에서 돈다. 기기에서 도는 것은 작업 F 의 로컬 실행뿐이다.

### Android 빌드

- 대상 ABI 는 **`arm64-v8a`(`aarch64-linux-android`)** 가 기본이고 **`x86_64`(`x86_64-linux-android`)** 는 에뮬레이터용으로 함께 빌드한다. `armeabi-v7a`(32비트)는 두지 않는다 — 원격 STT·LLM 이 기본인 앱이라도 64비트만 내는 것이 Play 요건이고, 32비트 전용 기기는 이 앱의 대상이 아니다.
- 빌드는 **`cargo-ndk`** 로 한다(`cargo ndk -t arm64-v8a -t x86_64 -o <jniLibs> build -p talkloft-ffi --release`). NDK 판과 `cargo-ndk` 판은 고정한다: `cargo-ndk` 는 `mise.toml`, NDK 는 Android SDK 의 `sdkmanager` 판 번호를 CI 와 개발 안내에 적는다. ffi 의 NDK API 수준(링크 하한)은 26 이다. 앱의 `minSdk` 는 D-75 가 정하되 26 아래로 내리지 않는다.
- Rust 대상은 `rust-toolchain.toml` 의 `targets` 에 두 Android 대상을 더한다.
- Silero 를 쓰므로 ONNX Runtime 의 Android 라이브러리(`libonnxruntime.so`)를 함께 낸다. `ort` 가 Android 용 미리 빌드한 바이너리를 내려받지 못하면 ONNX Runtime 의 Android 배포본에서 그 `.so` 를 판 고정으로 가져오는 단계를 작업 C 가 만든다(「확인할 것」).
- 릴리스 `.so` 는 `strip` 하고 크기를 CI 출력에 적는다. 크기 목표는 두지 않고 작업 E 의 첫 값으로 「확인할 것」을 연다.
- 생성된 Kotlin 바인딩은 **커밋한다**(`crates/ffi/bindings/kotlin/`, 패키지 `dev.talkloft.ffi`). 데스크톱의 `bindings.ts` 처럼 CI 가 생성 명령 뒤 `git diff --exit-code` 로 커밋본과 같은지 본다. Rust 의 문서 주석도 생성 파일에 들어가므로, 주석만 고쳐도 다시 생성해 함께 커밋한다(workspace.md 「데스크톱 UI」의 2026-11-13 교훈과 같다). Android 앱(D-75)은 이 폴더를 Gradle 소스로 가져다 쓴다.

## 사용자 결정 필요

다섯 자리를 골라야 한다. 본문은 추천 쪽으로 쓰였다.

| # | 자리 | 선택지 | 작성자 추천 | 까닭 |
| --- | --- | --- | --- | --- |
| 1 | runtime 을 Android 에 맞게 어떻게 나누는가 | A. 호스트 중립 부분을 새 크레이트 `talkloft-host` 로 떼고 runtime 은 그 위에 데스크톱 것만 얹음 / B. runtime 하나에 cargo 기능(`desktop`: audio capture·engine·keyring·파일 로그)을 두고 ffi 는 기능을 끄고 씀 / C. ffi 가 조립·설정 쓰기 경로를 따로 씀 | **A** | B 는 크레이트가 그대로라 옮기는 코드가 적지만, `cargo test --workspace` 는 기능을 합쳐 빌드하므로 ffi 가 데스크톱 기능 없이 컴파일되는지를 워크스페이스 시험이 보지 못하고, 금지 의존 검사도 크레이트 단위로 걸 수 없다. C 는 설정 쓰기 경로(D-27)와 동기화 얹기가 두 벌이 되어 「같은 결과」를 깬다. A 의 대가는 runtime 코드를 옮기는 작업 하나(작업 A)다 |
| 2 | Android 의 조각 나누기(VAD) | A. 데스크톱 기본과 같은 Silero(ONNX Runtime Android 라이브러리를 앱에 넣음) / B. Earshot(순수 Rust, 데스크톱 기본과 다름) / C. 기기에서 조각을 나누지 않고 녹음이 끝난 뒤 한 번에 보냄 | **A** | 같은 VAD 여야 같은 조각, 같은 STT 입력이 되어 「결과가 같은지」를 볼 수 있다. B 는 앱이 작고 빌드가 쉽지만 조각 경계가 데스크톱과 달라 모델 단계 비교가 VAD 차이를 섞는다. C 는 꼬리 지연이 녹음 길이만큼 늘어 1~2초 목표를 깬다. A 가 ONNX Runtime 을 Android 에 올리지 못하면(작업 C 첫 확인) B 로 내려가고 그 대가를 평가 보고에 적는다 |
| 3 | Android 기기 안 로컬 STT(phase2 「소형 로컬 STT 선택」) | A. 이번 결정 범위 밖. 원격 STT 만으로 시작하고, 로컬 STT 는 조건부 작업 G 로 남김 / B. 첫 판부터 transcribe-cpp 를 Android 로 빌드해 체인 끝에 이 기기 칸을 둠 | **A** | 데스크톱 엔진은 자기 자신을 워커 프로세스로 다시 띄워 격리하는데(D-21), Android 앱은 실행 파일을 다시 띄울 수 없어 격리 방식(같은 프로세스, 별도 `android:process` 서비스)부터 새로 정해야 한다. 모델 받기·저장 공간·발열도 따로 본다. 모바일 기본은 서버·API(phase2)라 첫 판에 없어도 쓸 수 있다. 대가는 서버·망이 모두 없을 때 받아쓰기가 실패한다는 것이다 |
| 4 | Android 의 15분 백그라운드 동기화 | A. 켜져 있으면 WorkManager 주기 작업 15분, 네트워크 조건 / B. 백그라운드 주기 없음. IME 가 뜰 때·설정 화면·「지금 동기화」·변경 5초 뒤만 | **A** | D-71 이 정한 「켜져 있으면 15분마다」를 Android 에서도 지킨다. 바뀐 것이 없는 풀은 수백 바이트이고 WorkManager 는 Doze 에 맞춰 묶어 돌린다. B 는 배터리·데이터를 조금 아끼지만 오래 키보드를 열지 않은 휴대폰이 옛 사전으로 받아쓰고, 다른 기기와의 차이가 IME 를 연 순간에 몰린다 |
| 5 | 호스트 CI 의 Kotlin 시험 | A. JDK·Kotlin 을 개발 도구에 더하고(`mise.toml`), 생성된 Kotlin 바인딩을 JVM 에서 호스트 라이브러리로 부르는 시험을 CI 에 둠 / B. Rust 시험만 두고, Kotlin 쪽 시험은 Android 앱(D-75)이 생길 때 | **A** | UniFFI 가 나르는 자리(한국어 UTF-8, 오류 갈래, 비동기 취소, 객체 수명)는 Rust 시험으로는 보이지 않는다. A 는 에뮬레이터 없이 몇 초 안에 돈다. 대가는 개발 도구에 JDK 가 하나 늘고 CI 잡이 하나 생긴다는 것이다. B 면 D-75 가 앱 화면과 바인딩 결함을 한꺼번에 만난다 |

## 근거

- core 가 OS 를 모르게 만든 이유가 2단계 모바일이었다(D-21 「근거」). ffi 는 core 를 고치지 않고 그 위에 겉면만 얹는다. 데스크톱과 Android 가 같은 core·host 코드를 지나므로 결정적 단계는 글자까지 같아야 하고, 그것을 시험으로 고정할 수 있다.
- 내보낼 겉면을 세션 단위로 좁히면(providers.md) 제공자·체인·폴백이 Kotlin 에 다시 구현되지 않는다. 통합 처리(D-74)도 같은 겉면 뒤에서 조립만 바꾼다.
- 네트워크를 Rust 에 두면 데스크톱과 같은 요청 조립·시간 제한·오류 분류(llm 크레이트)를 그대로 쓴다. 콜백으로 OS 에 넘기는 것은 OS 만 가진 것(보안 저장소, 기기 이름, 로그 출구)으로 한정한다.
- 내용을 객체로 감싸는 것은 UniFFI 의 `data class` 가 `toString` 으로 모든 필드를 찍는다는 한 가지 사실 때문이다. 규칙(로그에 내용 금지)을 사람의 주의가 아니라 타입으로 지킨다 — core 의 `Sensitive` 와 같은 생각이다.
- `noBackupFilesDir` 는 데이터가 사용자가 고르지 않은 곳(자동 백업)으로 가지 않게 하고, 기기 ID 가 복제되지 않게 한다. 둘 다 D-71 이 기대는 전제다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| 직접 JNI(`jni` 크레이트로 `Java_…` 함수를 손으로 씀) | 겉면이 객체·비동기·콜백·오류 열거를 갖는데, 그 변환(수명, 예외, 코루틴 이어 붙이기)을 손으로 쓰고 시험해야 한다. iOS 로 가면 C ABI 를 한 벌 더 쓴다. 의존이 적은 이득보다 결함이 날 자리가 크다 |
| UDL 파일로 UniFFI 겉면 정의 | 겉면과 Rust 타입이 두 곳에 있어 타입을 고칠 때 UDL 이 함께 바뀌어야 한다. proc-macro 가 같은 일을 타입 옆에서 한다 |
| 다른 바인딩 생성기(Mozilla 밖의 Kotlin 전용 생성기, `flutter_rust_bridge` 류, Diplomat 류) | Android 앱이 Flutter 가 아니고(phase2: 네이티브 셸), Kotlin·Swift 를 모두 생성하며 비동기·콜백 인터페이스를 갖춘 것은 UniFFI 다. phase2 가 이미 UniFFI 를 권장 구조로 적었다 |
| Kotlin Multiplatform 으로 파이프라인을 다시 씀 | core 를 두 벌로 만들고 「결과가 같은지」가 시험이 아니라 바람이 된다 |
| 크레이트마다 따로 FFI(동기화 FFI, 파이프라인 FFI) | Android 에 `.so` 가 여럿이고 tokio 런타임·SQLite 연결이 둘씩 생긴다. 한 프로세스에 겉면 하나가 상태(설정 바뀜 → 조립 다시 만들기, 동기화로 받은 값 얹기)를 한곳에서 다룬다(D-71 도 공용 크레이트 하나로 정함) |
| 네트워크를 Kotlin(OkHttp) 콜백으로 | 위 「무엇을 내보내는가」. llm·sync 의 전송을 모두 trait 뒤로 옮겨야 하고 요청 경로가 두 벌이 된다. 얻는 것은 시스템 프록시·사용자 CA 처리인데, 플랫폼 검증기로 신뢰 저장소를 쓰면 대부분 덮인다 |
| 레코드의 `String` 필드로 내용을 내보내고 Kotlin 리뷰로 지킴 | `data class` 의 `toString` 한 번이 logcat 에 내용을 남긴다. 리뷰는 매번 놓칠 수 있다 |
| 데이터 폴더를 `filesDir` 에 두고 매니페스트에서 백업만 끔(`allowBackup="false"`) | 매니페스트는 D-75 의 것이고 빠뜨리기 쉽다. 기기 간 이전(`dataExtractionRules` 의 기기 대 기기 전송)은 따로 막아야 한다. 폴더 자리로 막는 편이 한 곳에서 끝난다 |
| 참조 꼴을 플랫폼 중립 이름(`secret:<이름>`)으로 바꿈 | 설정 스키마와 YAML 형식이 바뀌고 옛 꼴을 읽는 변환이 필요하다. 이름의 어색함보다 비용이 크다. 바꾸려면 따로 결정한다 |
| CI 에서 에뮬레이터로 시험 | Linux 러너의 에뮬레이터는 KVM 이 필요하고 느리며 자주 흔들린다. 결정적 단계는 호스트에서 같은 코드를 돌려 보이고, 기기 고유의 것(ONNX Runtime Android, TLS 검증기)은 작업 F 의 로컬 실행이 본다 |

## 대가

- runtime 을 둘로 나누는 작업(작업 A)이 데스크톱 코드를 옮긴다. 동작은 그대로여야 하므로 runtime·앱·CLI 시험이 모두 그대로 통과해야 하고, 시험이 덮지 않는 곳(키 상태 읽기 때, 설정 다시 읽기의 키 문제 알림)은 옮긴 뒤 데스크톱에서 한 번 본다.
- 첫 판의 Android 는 서버나 API 가 없으면 받아쓰지 못한다(「사용자 결정 필요」 3 이 A 일 때). 사전 치환한 원문도 STT 가 있어야 생긴다.
- Silero 를 쓰면 ONNX Runtime 이 `.so` 크기에 더해지고(수 MB 수준, 작업 E 가 잰다), `ort` 의 Android 빌드가 데스크톱보다 손이 간다.
- `keychain:` 이라는 이름이 Android 에서 사실과 다르다. 설정 화면은 참조를 「자세히」 아래에만 보이므로(config.md) 사람이 보는 일은 드물다.
- 호스트의 결정적 단계 시험이 통과해도 Android 고유의 차이(ONNX Runtime 커널, TLS 검증기, 제조사 Keystore 결함)는 기기 실행(작업 F)에서만 보인다. 그것은 로컬 실행이라 CI 가 회귀를 막지 못한다 — 판을 올릴 때 작업 F 를 다시 돌리는 것을 릴리스 확인 목록에 둔다(D-75).
- 생성된 Kotlin 을 커밋하므로 ffi 겉면을 고치는 모든 변경이 생성 파일 diff 를 함께 낸다.
- 내용 객체(`SensitiveText`)는 Kotlin 에서 `expose()` 를 한 번 더 불러야 해 손이 간다. 의도한 불편이다.

## 구현 나누기

모두 무음 트랙이다(스피커·마이크가 필요 없다). 작업 F 는 Android 기기나 에뮬레이터가 필요하고 개인 평가 오디오를 쓰므로 사람이 기기를 연결해 로컬에서 돌린다 — 실제 데스크톱 앱과 실제 데이터 폴더는 건드리지 않는다.

| 작업 | 범위 | 앞선 작업 |
| --- | --- | --- |
| A | `talkloft-host` 떼기(「사용자 결정 필요」 1): 설정 DB 쓰기 경로·실행 중 교체·조립(원격 체인·사전·프로필·프롬프트)·기기 ID·`SecretStore` trait 과 메모리 구현을 runtime 에서 옮김, 데이터 폴더를 값으로 받음. runtime 은 host 를 다시 내보내 앱·CLI 코드는 그대로. `talkloft-audio` 의 cpal 을 `capture` 기능 뒤로. 금지 의존 검사에 host(cpal·transcribe-cpp·keyring·Tauri 없음)와 `audio --no-default-features`(cpal 없음)를 더함. workspace.md 의 크레이트 표·의존 그림 갱신. D-71 작업 C 가 아직이면 그 runtime 몫을 host 에 놓도록 순서를 맞춤 | — |
| B | `crates/ffi`(`talkloft-ffi`): UniFFI 판 고정과 워크스페이스 안 `uniffi-bindgen`, `TalkloftCore`(열기·설정 읽기·쓰기·API 키 넣기·지우기·키 상태), 콜백 `SecretStore`·`HostInfo`·`LogSink`, `SensitiveText`, `TalkloftError`, Android 기본 설정(config). 생성 Kotlin 커밋과 CI diff 확인, `check-ffi-sensitive.sh`. 설계 문서 `docs/guides/design/ffi.md` | A |
| C | `DictationSession`: `feed`(리샘플링 → `ChunkSegmenter`) → 원격 STT 체인 → 정리 → 출력 검사 → 기록, `cancel`, `SessionListener`, `report_insert`. 결정적 단계 동등 시험(매니페스트 `verbatim`·`expected` 로, core 직접 호출과 ffi 호출 비교)과 조각 경계 동등 시험(공개 음성 파일). ONNX Runtime Android 라이브러리를 가져오는 단계의 첫 확인(「사용자 결정 필요」 2 의 내려가는 길 포함) | B |
| D | 동기화 겉면: 연결·URI 해석·만들기·첫 동기화 미리보기·`sync_now`·상태·기기 목록·해제·연결 끊기. 동기화 키·기기 토큰을 `SecretStore` 에. 메모리 서버(D-71 작업 A 의 전송 trait)로 ffi 를 거친 두 기기 수렴 시험 | B, D-71 A·C |
| E | Android 빌드와 호스트 Kotlin 시험: `rust-toolchain.toml` 대상, `cargo-ndk`·NDK 판 고정, CI(Linux) Android 빌드 잡(`arm64-v8a`·`x86_64`, strip, 크기 출력), 「사용자 결정 필요」 5 가 A 이면 `mise.toml` 에 JDK·Kotlin 과 JVM 바인딩 시험 잡, Android 에서 `rustls-platform-verifier` 초기화 | B |
| F | 기기 위 평가 실행기: 계측 시험(instrumented test) 하나가 기기에 올린 평가 WAV 를 실시간 속도로 `feed` 해 `talkloft eval` 과 같은 꼴의 요약을 냄. 데스크톱 두 번 실행의 폭을 먼저 재고 Android 결과와 비교해 `eval/reports/` 에 커밋. 실행 뒤 기기의 오디오를 지움 | C, E |
| G | (조건부: 「사용자 결정 필요」 3 이 B 이거나, 서버·망 없이 쓰려는 요구가 생길 때) Android 로컬 STT: transcribe-cpp Android 빌드, 격리 방식, 모델 받기·저장 자리, 체인 끝의 이 기기 칸 | C |

## 다음 결정에 넘김

- **D-73 클라우드 STT:** 새 제공자는 llm(또는 새 제공자 크레이트)에 들어가고 host 의 조립이 고르므로 ffi 겉면은 바뀌지 않는다. 키는 `keychain:<이름>` → `SecretStore` 다. 오디오 압축 업로드(Opus)를 그 제공자가 쓰면 인코더가 Android 에서 빌드되는지(순수 Rust 인가, libopus 인가)를 D-73 이 본다. 「무엇이 나가는지」 표시(phase2)는 D-75 화면이 ffi 의 제공자 정보로 그린다 — ffi 가 제공자마다 「오디오·텍스트·앱 맥락 중 무엇이 나가는가」를 내보내야 하는지는 D-73 이 정한다.
- **D-74 모델 릴레이·통합 처리:** `PipelineProvider` 를 host 조립에 넣는 일, 모바일 기본 처리 방식을 「통합 처리」로 두는 일(phase2), 릴레이에 오디오를 흘려 보낼 때 세션 `feed` 가 조각을 나누지 않고 그대로 넘기는 길. 릴레이가 사전·프로필을 어떻게 얻는지(D-71 「다음 결정에 넘김」)는 그 결정 몫이다. 이 결정은 세션 겉면을 그대로 두는 것만 정한다.
- **D-75 Android IME 앱:** 앱 모듈 배치(`apps/android/`), `minSdk`(26 이상), IME 화면·녹음 흐름·키보드 UX, 마이크 권한, `commitText` 와 입력 결과 보고, 선택 텍스트 맥락(`InputConnection.getSelectedText`), 프로필 대상 앱 규칙에 Android 패키지 이름을 적는 꼴(동기화되는 프로필이 macOS 번들 ID 와 Android 패키지를 함께 가질 수 있어야 하는지), Kotlin `SecretStore`(Keystore) 구현, WorkManager 작업, QR 카메라 읽기(카메라 라이브러리와 바코드 인식기, Google Play 서비스에 기대는지)와 QR 그리기, 동기화 화면, 진단 정보 내보내기, 매니페스트의 백업 규칙.
- **iOS(범위 밖):** 같은 ffi 로 Swift 바인딩을 만들 수 있게 겉면은 플랫폼 중립으로 둔다. iOS 키보드 확장의 메모리 상한(phase2: 약 30~48 MB)에서 `.so` 와 tokio·SQLite 가 함께 뜨는지, App Group 공유 폴더를 데이터 폴더로 쓰는지는 iOS 결정이 본다.

## 다른 문서에 넣을 문장

이 결정이 확정되면 다음을 고친다(제안 상태에서는 고치지 않는다).

- [저장소와 크레이트 구조](../guides/design/workspace.md) 「디렉터리」에 `crates/host/`(`talkloft-host` 호스트 중립 조립·설정 쓰기 경로·동기화 구동)와 `crates/ffi/`(`talkloft-ffi` UniFFI 겉면, Android `.so`)를, 「크레이트 의존 관계」 그림에 `runtime --> host`, `ffi --> host`, `ffi --> audio`, `host --> sync·llm·core·store·config` 를, 크레이트 표에 두 줄을 더한다. runtime 줄의 「담는 것」은 「host 위에 데스크톱 것: keyring, 데이터 폴더 위치, 파일 로그와 진단 정보, 녹음, 로컬 STT 와 모델, 보관 오디오」로 바꾼다. audio 줄에 「cpal 은 `capture` 기능(기본 켜짐)」을 더한다.
- 같은 문서 「테스트와 CI」 표에 「Android 빌드 | Linux | `cargo ndk` 로 `talkloft-ffi` 를 `arm64-v8a`·`x86_64` 로 빌드만, 크기 출력」과 「FFI 바인딩 | macOS | 생성 Kotlin 일치 확인, `check-ffi-sensitive.sh`, (결정 5 가 A 이면) JVM 바인딩 시험」 줄을, 「금지 의존」 줄에 「host 에 cpal·transcribe-cpp·keyring·Tauri 가 없는지, `audio` 를 기능 없이 빌드하면 cpal 이 없는지」를 더한다.
- [제공자 인터페이스](../guides/design/providers.md) 「2단계에서 바뀌는 것」 끝 항목을 「UniFFI 로는 trait 이 아니라 세션 단위 API(녹음 시작, 오디오 공급, 종료, 결과)만 노출한다. 겉면은 `talkloft-ffi` 의 `DictationSession` 이다([D-72](../../adr/d-72-android-ffi-boundary.md))」로 바꾼다.
- [로그와 진단 정보](../guides/design/logging.md) 「구현 규칙」에 「FFI 너머(Kotlin)로 내용을 넘길 때는 레코드의 `String` 필드가 아니라 `SensitiveText` 객체로 넘긴다. 생성된 `data class` 의 `toString` 이 모든 필드를 찍기 때문이다([D-72](../../adr/d-72-android-ffi-boundary.md))」를 더한다.
- [설정](../guides/design/config.md) 「config.yaml」의 `api_key` 규칙에 「Android 에서 `keychain:<이름>` 은 앱의 Keystore 로 감싼 비밀 저장소의 `<이름>` 항목이고, `env:` 는 늘 없음이다」를, 기본값 설명에 Android 기본(원격 STT 방식, 전역 단축키 없음, 로컬 엔진 칸 없음)을 더한다.
- [phase2](../guides/plan/phase2.md) 「2단계 로드맵」 1 끝에 「Android 경계와 공용 FFI 크레이트는 [D-72](../../adr/d-72-android-ffi-boundary.md)」를 더한다.
- 구현 안내 「어기면 안 되는 규칙」 규칙 5(API 키는 보안 저장소에만)에 「Android 는 Keystore 키로 감싼 앱 전용 파일(`noBackupFilesDir`)」을 더한다.

## 확인할 것

- UniFFI 의 비동기 내보내기(`async_runtime = "tokio"`)와 콜백 인터페이스를 함께 쓸 때, Kotlin 코루틴 취소가 Rust 쪽 퓨처를 실제로 버리는지와 `DictationSession.cancel()` 뒤 진행 중 HTTP 요청이 끊기는지(작업 C 시험).
- reqwest(`rustls`)가 Android 에서 시스템 신뢰 저장소를 쓰려면 `rustls-platform-verifier` 의 Android 초기화(JVM·`Context` 넘기기)와 그 Kotlin 구성 요소가 앱에 필요하다. 사용자가 추가한 CA(사설 CA 로 연 동기화 서버)는 Android 의 네트워크 보안 설정이 허락할 때만 믿어진다 — 셀프 호스팅 서버를 사설 CA 로 연 사람에게 무엇을 안내할지(작업 E, D-75).
- `ort` 가 `aarch64-linux-android`·`x86_64-linux-android` 용 ONNX Runtime 바이너리를 내려받는지, 아니면 ONNX Runtime 의 Android 배포본에서 `.so` 를 가져와야 하는지(작업 C 첫 일). 안 되면 「사용자 결정 필요」 2 는 B 로 내려간다.
- Silero 조각 경계가 Android(arm64)와 macOS(arm64)에서 같은지, 다르면 몇 프레임인지(작업 C·F).
- Jetpack Security(`androidx.security:security-crypto`)가 더는 관리되지 않는다는 판단을 작업 B 때 다시 본다. 관리되고 있어도 이 결정은 Keystore 를 직접 쓴다(의존이 적다).
- `libtalkloft_ffi.so`(+ ONNX Runtime) 크기, 앱 시작 때 `TalkloftCore` 를 여는 시간(설정 DB·기록 DB 열기, 마이그레이션), 저사양 Android 에서 IME 가 뜰 때 동기화가 받아쓰기 시작을 늦추지 않는지(작업 E·F).
- 데스크톱 두 번 실행 사이의 지표 폭(작업 F 의 기준)이 「같다」 판정에 쓸 만큼 좁은지. 넓으면 같은 STT 캐시를 쓰는 LLM 단계만 비교하는 길을 본다.
- WorkManager 15분 주기가 Doze·제조사 백그라운드 제한에서 실제로 얼마나 밀리는지(D-75 의 앱 확인, 「사용자 결정 필요」 4 가 A 일 때).
