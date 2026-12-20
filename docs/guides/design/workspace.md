# 저장소와 크레이트 구조 (D-21)

- 상태: 확정 (2026-10-10). 저장소 라이선스: MIT(루트 `LICENSE`)
- 관련 결정: [D-21](../../adr/d-21-workspace.md), [D-72 Android FFI](../../adr/d-72-android-ffi-boundary.md), [D-04 Handy 부품](../../adr/d-04-handy-reuse.md), [D-08 제공자](providers.md), [D-17 플레이그라운드](playground.md)

Cargo 워크스페이스 하나에 라이브러리 크레이트(`crates/` 16개와 서버의 `apps/sync-server`·`apps/relay`·`apps/server`)와 실행 파일 3개(데스크톱 앱, CLI, 통합 서버)를 둔다. 핵심 규칙은 하나다: **`talkloft-core`는 OS와 UI를 모른다.** 오디오 입력, STT 엔진, LLM 호출, 저장소는 core가 정의한 trait을 통해서만 쓰고, 실제 구현은 바깥 크레이트가 넣어 준다. 그래야 데스크톱 앱, CLI, 평가 도구, 2단계 모바일(UniFFI)이 같은 core를 그대로 쓴다. `crates/` 가운데 동기화 둘(`talkloft-sync-proto`·`talkloft-sync`, [D-71](../../adr/d-71-self-hosted-sync.md) 작업 A), `talkloft-opus`(릴레이 업로드의 Opus, [D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md) 작업 B), `talkloft-relay-proto`(릴레이 와이어 타입, D-74 작업 A), `talkloft-host`(runtime 에서 뗀 호스트 중립 조립, [D-72](../../adr/d-72-android-ffi-boundary.md) 작업 A)와 `talkloft-ffi`(Android 겉면, D-72 작업 B, 아래 「2단계에서 더하는 크레이트」)는 2단계에서 더한 것이다.

## 디렉터리

```text
talkloft/
├── Cargo.toml                 # 워크스페이스, 공통 의존성 버전 고정
├── rust-toolchain.toml        # Rust stable 버전 고정
├── mise.toml                  # node·pnpm·cmake 버전 고정
├── pnpm-workspace.yaml        # pnpm 워크스페이스 (apps/desktop/ui·apps/server/ui)
├── crates/
│   ├── config/                # talkloft-config  설정 타입·검증·버전 변환·YAML 가져오기·내보내기
│   ├── store/                 # talkloft-store   SQLite 스키마·마이그레이션·쿼리 (기록 DB, 설정 DB)
│   ├── core/                  # talkloft-core    파이프라인·trait·체인·프롬프트·출력 검사·플레이그라운드·통계
│   ├── audio/                 # talkloft-audio   녹음·리샘플링·VAD·조각 나누기 (Handy audio_toolkit 복사)
│   ├── engine/                # talkloft-engine  transcribe.cpp 격리 실행·STT 제공자·모델 관리 (Handy engine_supervisor 복사)
│   ├── llm/                   # talkloft-llm     OpenAI 호환·Anthropic 클라이언트, 원격·클라우드 STT
│   ├── platform/              # talkloft-platform 데스크톱 OS 연동: 단축키·포커스 앱·선택 텍스트·붙여넣기·권한 (Handy paste_tx 복사)
│   ├── eval/                  # talkloft-eval    평가 지표와 실행기
│   ├── mcp/                   # talkloft-mcp     MCP 서버 (플레이그라운드 서비스 노출)
│   ├── sync-proto/            # talkloft-sync-proto 동기화 와이어 타입 (클라이언트·서버 공용, D-71)
│   ├── sync/                  # talkloft-sync    동기화 클라이언트: 키·봉투·충돌 규칙·한 번의 동기화 (D-71)
│   ├── host/                  # talkloft-host    호스트 중립 조립·설정 쓰기 경로·실행 중 교체·기기 ID (D-72)
│   ├── runtime/               # talkloft-runtime host 위에 데스크톱 것(데이터 폴더 위치·keyring·로그·녹음·로컬 STT)을 얹음
│   └── ffi/                   # talkloft-ffi     (2단계, D-72) UniFFI 겉면, Android `.so`, 생성 Kotlin 바인딩(`bindings/kotlin/`)
├── apps/
│   ├── desktop/
│   │   ├── src-tauri/         # 실행 파일 talkloft-app (Tauri 2)
│   │   └── ui/                # React + TypeScript + Vite (설정 창, 플로팅 UI, 기록, 통계)
│   ├── cli/                   # 실행 파일 talkloft (clap)
│   ├── sync-server/           # talkloft-sync-server (라이브러리: 동기화 HTTP, 계정 DB, D-71)
│   ├── relay/                 # talkloft-relay (라이브러리: 통합 처리·게이트웨이, D-74)
│   ├── server/                # 실행 파일 talkloft-server (위 둘을 한 포트로, 명령, 컨테이너 이미지·compose 예시, D-91)
│   │   └── ui/                # React + TypeScript + Vite (관리자 콘솔 화면, 실행 파일에 넣는다)
│   └── android/               # (2단계, D-75) Android 앱 Gradle 프로젝트: `:app`(IME·화면) · `:core-bridge`(ffi 파사드) · `:lint-rules`(lint 규칙)
├── scripts/                   # 개발 보조 스크립트 (macOS 개발 빌드 서명, Silero VAD 모델 받기 등)
├── skills/
│   └── talkloft-tuning/       # 에이전트 스킬 원본 (SKILL.md + examples/, `talkloft skill install` 이 실행 파일에 넣어 설치, D-17)
├── eval/                      # 평가 세트 매니페스트·카드 (오디오 제외)
├── docs/
├── LICENSE                    # MIT
└── THIRD_PARTY_NOTICES.md     # Handy 등 가져온 코드의 출처·커밋·라이선스
```

## 크레이트 의존 관계

```mermaid
flowchart TB
    subgraph bins[실행 파일]
        app["talkloft-app<br/>(Tauri)"]
        cli["talkloft<br/>(CLI)"]
        server["talkloft-server<br/>(통합 서버)"]
    end
    runtime[talkloft-runtime]
    host[talkloft-host]
    mcp[talkloft-mcp]
    eval[talkloft-eval]
    platform[talkloft-platform]
    audio["talkloft-audio<br/>(capture 기능 = cpal)"]
    engine[talkloft-engine]
    llm[talkloft-llm]
    core[talkloft-core]
    store[talkloft-store]
    config[talkloft-config]
    sync[talkloft-sync]
    syncproto[talkloft-sync-proto]

    app --> runtime
    app --> platform
    app --> engine
    app --> audio
    app --> core
    app --> store
    app --> config
    app --> eval
    app --> llm
    cli --> runtime
    cli --> mcp
    cli --> eval
    cli --> engine
    cli --> audio
    cli --> core
    cli --> store
    cli --> config
    mcp --> core
    eval --> core
    runtime --> host
    runtime --> audio
    runtime --> engine
    runtime --> llm
    runtime --> core
    runtime --> store
    runtime --> config
    host --> sync
    host --> llm
    host --> core
    host --> store
    host --> config
    audio --> core
    audio --> config
    engine --> core
    llm --> core
    llm --> config
    platform --> config
    core --> store
    core --> config
    store --> config
    sync --> store
    sync --> syncproto
    server --> syncserver["talkloft-sync-server"]
    server --> relay["talkloft-relay"]
    syncserver --> syncproto
```

`talkloft-sync` 는 `llm` 과 같은 줄이고(아래로 store, 위에서 동기화를 구동하는 크레이트), `talkloft-sync-proto` 는 config 와 같이 맨 아래다(D-71 「크레이트 배치」). 구동하는 간선은 D-72 대로 `host --> sync` 다(runtime·앱·CLI 는 host 를 거쳐 쓴다, D-71 작업 C) — 아래 「host 에 들어올 것」. 동기화 서버 라이브러리 `talkloft-sync-server`(`apps/sync-server`)는 talkloft 크레이트 가운데 `sync-proto` 만 의존한다 — 평문을 다루지 않으므로 store·config·core·sync 를 링크하지 않는다. 클라이언트와 맞물리는 시험만 dev-dependencies 로 sync·store 를 쓴다. D-71 표의 `sync --> config` 는 작업 A 가 config 를 쓰지 않아 아직 없다([동기화](sync.md) 「크레이트와 할 일」). 통합 서버 `talkloft-server`(`apps/server`)만 동기화 서버와 릴레이 라이브러리를 함께 안다([통합 서버](server.md) 「크레이트」).

화살표는 "의존한다"이다. 아래로만 흐르고, 같은 줄의 크레이트끼리는 서로 모른다. 아래층으로 건너뛰는 직접 의존(`audio --> config`처럼 core를 거치지 않고 config 타입을 쓰는 것)은 허용한다. 위로 향하거나 같은 줄끼리 잇는 의존은 허용하지 않는다.

실행 파일은 runtime을 거치지 않고 아래층 크레이트를 직접 써도 된다. 지켜야 하는 것은 라이브러리 크레이트끼리의 화살표다. 지금 실행 파일이 아래층을 직접 쓰는 자리는 다음과 같다. eval은 core의 공개 API에 나오는 store 타입(`UtteranceId`·`PromptVersionSource`)을 core가 다시 내보낸 것으로 쓰고 store를 직접 의존하지 않는다.

- `app --> engine`, `cli --> engine`: 두 실행 파일 모두 첫 줄에서 엔진 워커 진입(`talkloft_engine::run_worker`)을 부른다. CLI는 `talkloft models` 하위 명령도 engine의 카탈로그·받기를 직접 쓴다.
- `cli --> store`: CLI가 기록 DB를 읽기 전용(`Store::open_read_only`)으로 열어 core 플레이그라운드 서비스에 넘긴다(`traces`·`replay`·`compare`·`stats`, `talkloft mcp`의 같은 도구). 트레이스의 거르기와 `traces list·show·diff`의 JSON 조립은 서비스(`playground::trace_view`)가, 통계 계산은 core `stats`(store `stats_rows` 의 행으로)가 한다. 설정 DB 경로(`SettingsStore::path_in`)도 store 것을 쓴다.
- `cli --> mcp`: `talkloft mcp`가 MCP 서버를 띄우고 그 도구 실행(`talkloft_mcp::Backend`)을 CLI 명령과 같은 함수로 구현한다. 설정 DB 쓰기(runtime)·평가 채점(eval)·실행 재료는 CLI가 만들어 넣으므로 `mcp --> runtime`·`mcp --> eval` 간선은 없다.
- `cli --> config`: CLI 로그를 걸 때 설정의 `logging` 절을 읽는다. `talkloft eval`은 실행에 쓴 설정을 `config.snapshot.yaml`에 싣고, `--config-dir`의 YAML을 가져오기와 같은 읽기·검증으로 읽는다. `talkloft settings`가 YAML 가져오기·내보내기를 쓴다.
- `cli --> audio`, `cli --> core`: `talkloft eval`이 앱과 같은 조각 나누기(`ChunkSegmenter`)와 core 녹음 세션 경로로 평가를 돈다. 오디오 재생 실행기(`talkloft-eval`)는 audio(cpal)를 모르므로 조각 나누기를 trait으로 받고, CLI가 audio의 것을 넣어 준다.
- `app --> audio`: 녹음기(`RecordingSource`), 음량 콜백, 입력 장치 목록.
- `app --> core`: 받아쓰기 흐름(녹음 세션, 프로필 결정, 트레이스).
- `app --> store`: 기록 화면 조회와 수정 로그 저장.
- `app --> eval`: 플레이그라운드 「프로필로 저장」의 저장 전 확인이 `prompt propose` 의 회귀 확인과 같은 채점기(`talkloft_eval::EvalScorer`, CER·영어 용어 판정)를 쓴다. 채점기는 eval 에 하나만 두고 CLI 와 앱이 함께 쓴다.
- `app --> llm`: 설정 화면의 연결 확인이 llm 의 함수를 바로 부른다. LLM 화면은 서버 주소 검사·모델 목록 받기(`list_models`)·API 키 확인 요청(`provider_from_config`), 원격 STT 화면은 연결 확인(`check_connection`)이고, 둘 다 주소의 호스트·루프백 판정(`url_host`·`is_loopback_url`)을 쓴다.
- `app --> config`: 로그를 걸기 전에 설정의 `logging` 절 읽기(CLI와 같은 이유), 프로필 출력 설정 타입, 설정 화면이 바꿀 값의 키 경로, 모델 받기 화면의 설정 조회.

의존 방향은 다시 잴 수 있다: `cargo metadata --format-version 1 --no-deps`의 `packages[].dependencies` 중 talkloft 크레이트끼리의 간선이 위 그림과 같아야 한다.

| 크레이트 | 담는 것 | 의존하면 안 되는 것 |
| --- | --- | --- |
| `talkloft-config` | 설정 몫(`config.yaml`·`profiles.yaml`·`dictionary.yaml`·`prompts/`) 타입(serde), 검증, 버전 변환, 오류 위치 보고, YAML 가져오기·내보내기와 설정 DB 값(JSON) 사이 변환, JSON Schema 출력(내보낸 YAML을 고칠 때 에디터 자동 완성용) | 다른 talkloft 크레이트 전부 |
| `talkloft-store` | SQLite 스키마와 마이그레이션(D-10, D-17~D-20 열 포함), 기록·수정 로그·프롬프트 버전 읽기 쓰기, 통계용 집계 쿼리. 설정 DB(`settings.db`, D-27)의 스키마·마이그레이션과 행 읽기 쓰기 | core, 네트워크, OS |
| `talkloft-core` | `RecordingSession`(단계별과 통합 처리, 통합 처리가 실패하면 단계별로 처음부터 — [모델 릴레이](relay.md) 「녹음 세션」), `StreamingTranscriber`, `SttProvider`·`LlmProvider`·`AudioSource`·`PipelineProvider` trait, `SttChain`·`LlmChain`, 사전 치환, 프롬프트 층 조립·출력 검사(D-12), 프로필 결정, 말투 변화 분석, 트레이스 기록, 플레이그라운드 서비스(D-17), 통계 계산(D-18) | Tauri, OS API, reqwest, transcribe-cpp, cpal |
| `talkloft-audio` | `AudioSource` 구현(cpal 녹음), 리샘플링(rubato), VAD(Silero·Earshot), VAD 조각 나누기(`ChunkSegmenter`: 쉼·최대 길이, D-30. 약한 조각 판정, D-67). cpal 에 닿는 것(`AudioCapture`·`RecordingSource`·장치 목록)은 `capture` 기능(기본 켜짐) 뒤에 있다(D-72) | Tauri, UI. 기본 기능 없이는 cpal |
| `talkloft-engine` | `SttProvider` 구현(`TranscribeCppStt`), 엔진 워커 프로세스 격리와 CPU 재시도, 모델 카탈로그·다운로드·검증 | Tauri, UI |
| `talkloft-llm` | `LlmProvider` 구현(`OpenAiCompatibleLlm`, `AnthropicLlm`), 원격 `SttProvider` 구현(`OpenAiCompatibleStt`, D-55. 클라우드 `DeepgramStt`·`ElevenLabsStt`, D-73), HTTP 오류 분류 | Tauri, UI |
| `talkloft-platform` | handy-keys 단축키, 포커스 앱·창 제목, 선택 텍스트 읽기와 편집 가능 판단, 캐럿 위치, 붙여넣기와 읽기 영수증 복원, 클립보드 기록 제외 표시, 권한 확인. 단축키 목록과 출력 설정은 config 타입으로 받는다 | Tauri(메인 스레드 실행은 trait으로 주입받음), core |
| `talkloft-eval` | CER·용어 정확도·말투 유지율 등 지표, 매니페스트 읽기, 실시간 재생 실행기, 결과 비교 | Tauri, platform |
| `talkloft-mcp` | MCP 서버(stdio, 줄 단위 JSON-RPC를 SDK 없이 직접), 도구·리소스 정의와 인자 해석(core 타입으로), 쓰기 도구의 `confirm` 확인, `--redact` 가리기, 프라이버시 안내. 도구 실행은 trait `Backend`로 받는다(CLI가 구현). 바깥 의존은 `serde_json`·`tracing`뿐 | Tauri, platform, runtime, eval |
| `talkloft-sync-proto` | 동기화 와이어 타입(봉투 겉모양, 푸시·풀 요청과 응답, 감싼 키), 프로토콜 판([동기화](sync.md)). 암호화와 합치기는 없다 | serde 밖의 의존, 다른 talkloft 크레이트 전부 |
| `talkloft-sync` | 동기화 클라이언트: 동기화 키·하위 키·복구본(Argon2id), 봉투 암호화·열기(XChaCha20-Poly1305, 행 이름 HMAC), 충돌 규칙(순수 함수), 몫, 한 번의 동기화(풀 → 합치기 → 푸시, 보류). 전송은 trait `Transport` 뒤에 두고 시험은 메모리 서버로 한다. 시각·난수는 trait 으로 받고 타이머가 없다 | core, Tauri, keyring(키·토큰은 호스트가 꺼내 넘긴다) |
| `talkloft-opus` | Opus 인코드·디코드와 릴레이 조각 본문 틀(아래 「`talkloft-opus`」). 인코더 의존(`opus-rs`)을 여기에만 둔다 | 다른 talkloft 크레이트 전부, C 빌드가 드는 의존(Android 교차 빌드) |
| `talkloft-relay-proto` | 릴레이 와이어 타입(세션 열기·조각 답·`finish` 결과·`/v1/info`·오류 분류), 프로토콜 판, `talkloft-relay:` 연결 URI([모델 릴레이](relay.md) 「와이어 프로토콜」). 설정 묶음은 판 + JSON 값이다 | serde·serde_json 밖의 의존, 다른 talkloft 크레이트 전부 |
| `talkloft-host` | runtime 에서 뗀 호스트 중립 부분(D-72): `Host`(기록 DB·이 기기 ID·설정 DB 를 열고 지금 구성을 든다), 설정 DB 쓰기 경로와 실행 중 설정 교체(D-27), 조립(`Assembly`: 원격 STT·LLM 체인, 사전·프로필·프롬프트, STT 경로 이름 고르기), 이 기기 ID(`device_id` 파일), API 키 참조 해석과 `SecretStore` trait·메모리 구현. 데이터 폴더와 기기 이름은 값으로 받는다 | cpal, transcribe-cpp, keyring, Tauri, 파일 로그 appender, platform, audio, engine |
| `talkloft-runtime` | host 위에 데스크톱 것을 얹는다: 데이터 폴더 위치 결정, keyring `SecretStore`(macOS 키체인, Windows 자격 증명 관리자), 행 이름으로 쓰는 호스트 이름, 로그 초기화와 진단 정보 내보내기(D-24), VAD 자원과 마이크 열기(cpal), 로컬 STT 올리기(엔진 워커)와 모델 관리, 보관 오디오·`replay --from stt` 재료, 플레이그라운드의 LLM 체인·실행 결과 파일. host 의 타입을 같은 이름으로 다시 내보내 앱과 CLI 는 runtime 하나로 core 를 띄운다 | Tauri, platform |

`talkloft-platform`은 core에 의존하지 않는다. 포커스 앱, 선택 텍스트, 붙여넣기 결과 같은 값을 평범한 구조체로 돌려주고, 이를 core의 녹음 세션에 넘기는 일은 데스크톱 앱이 한다. 그래서 platform은 CLI·평가·모바일 어디에도 끌려 들어가지 않는다.

### host 와 runtime 의 경계

runtime 은 시작할 때 데이터 폴더(`paths`)와 호스트 이름을 정해 `Host::open` 에 넘기고, 그 위에 엔진·모델·VAD 자원을 얹는다. `Runtime` 의 설정 메서드(`reload`·`poll_settings`·`write_settings`·`stored_settings` 등)는 `Host` 의 같은 메서드를 부른다. 옮긴 모듈은 runtime 이 같은 경로로 다시 내보낸다(`talkloft_runtime::settings`·`secrets`·`device`, 그리고 `Assembly`·`Secrets` 등 루트 이름). runtime 에만 남은 것은 그 모듈에 더해 둔다: `settings::diagnostics_settings`(진단 정보의 설정 몫, 파일 로그와 함께), `secrets::KeyringStore`·`secrets::system()`(OS 보안 저장소와 프로세스 환경 변수), `device::host_name`. 옮긴 코드의 로그 target 은 `talkloft_host::…` 다(`TALKLOFT_LOG=talkloft_host=debug` 로 준비 운전·설정 감시 줄을 본다).

### host 에 들어올 것

host 의 모양은 아래를 받도록 잡았다. 들어온 것은 그렇게 적는다.

- **동기화 구동(D-71 작업 C, 들어왔다):** `host --> sync` 간선과 `talkloft_host::sync`. `Host::sync()` 가 든 `SyncDriver` 의 `sync_now`·연결·기기 관리가 진입점이고(언제 돌릴지는 부르는 쪽이 정한다 — 데스크톱은 runtime 의 `sync_schedule` 과 앱의 루프, Android 는 WorkManager), CLI 는 받아쓰기 구성 없이 `SyncDriver::new` 로 직접 만든다. 받은 값은 같은 검증(`LoadedSettings::check`)을 지나는 `SettingsGate`(`ApplyGate` 구현)로 보류하거나 얹고, 같은 트랜잭션에 변경 기록 출처 `sync` 를 남긴다. 동기화는 설정 DB 에 **따로 연 연결**로 쓴다 — 네트워크를 기다리는 동안 `Host` 의 쓰기 경로(`reload_lock`)를 막지 않고, 커밋은 `data_version` 감시(`poll_settings`, `reload_lock` 안)가 다른 연결의 커밋으로 알아봐 실행 중 설정을 바꾼다(앱은 동기화 뒤 바로 부른다). 동기화 키·기기 토큰은 `Host` 가 든 `Secrets` 의 `SecretStore` 로 읽는다(데스크톱 keyring, Android Keystore). 기기 이름은 `HostOptions::device_name` 으로 받은 값이다. 자세한 것은 [동기화](sync.md) 「호스트가 할 일」.
- **STT 경로와 원격 제공자(D-73 작업 E, 들어왔다):** 칸 풀기 `Assembly::stt_slots`(`SttSlots { mode, remote, local }`), 이 기기 칸 없는 `RemoteSttSource`(ffi 세션), 원격 연결 확인 `SttCheckRequest`, 전송 표시 `SttDisclosure`, 설정 화면의 API 키 상태 `api_key_status` 가 host 에 있다. 데스크톱 `EngineStt` 는 `SttSlots` 의 이 기기 칸만 채운다(올리기·되돌리기는 셸·runtime 에 남는다).

## 2단계에서 더하는 크레이트

[D-72](../../adr/d-72-android-ffi-boundary.md)가 정한 Android 경계다. ffi 는 작업 B 가 `TalkloftCore`(설정 읽기·쓰기·API 키)·콜백·`SensitiveText`·`TalkloftError`·생성 Kotlin 까지, 작업 C 가 받아쓰기 세션(`DictationSession`, audio 의 `StreamResampler`, host 의 원격 STT 체인)까지 만들었고, Android 빌드와 JVM 시험(작업 E)도 됐다. 동기화 겉면(작업 D)은 아직이다. Silero VAD 가 ONNX Runtime 을 들이므로 Android 빌드는 ABI 마다 `scripts/fetch-onnxruntime-android.sh` 가 받은 `libonnxruntime.so` 에 링크한다([FFI](ffi.md) 「ONNX Runtime」). 겉면과 규칙은 [FFI](ffi.md)가 원본이다. host 와 audio 의 `capture` 기능은 작업 A 가 만들어 위 크레이트 표·그림에 있고, 동기화 크레이트(`talkloft-sync-proto`·`talkloft-sync`)도 위에 있다([동기화](sync.md)). 서버 `talkloft-server` 는 위 그림의 실행 파일이다. 아래 그림은 ffi 가 들어온 뒤의 모양이고, `host --> sync` 는 D-71 작업 C 가 이었다(위 「host 에 들어올 것」).

```mermaid
flowchart TB
    app["talkloft-app"] --> runtime
    cli["talkloft"] --> runtime
    ffi["talkloft-ffi<br/>cdylib · UniFFI"] --> host
    ffi --> audio
    runtime[talkloft-runtime] --> host[talkloft-host]
    runtime --> engine[talkloft-engine]
    runtime --> audio["talkloft-audio<br/>(capture 기능 = cpal)"]
    host --> sync[talkloft-sync]
    host --> llm[talkloft-llm]
    host --> core[talkloft-core]
    host --> store[talkloft-store]
    host --> config[talkloft-config]
```

| 크레이트 | 담는 것 | 의존하면 안 되는 것 |
| --- | --- | --- |
| `talkloft-ffi` | Kotlin 에 내보내는 겉면(UniFFI proc-macro): `TalkloftCore`, `DictationSession`, `SensitiveText`, `TalkloftError`, 콜백 `SecretStore`·`HostInfo`·`SessionListener`·`LogSink`, 동기화 겉면. `crate-type = ["cdylib", "staticlib", "lib"]` | platform, engine, mcp, Tauri, JNI·Android 타입(공개 겉면에) |

- ffi 는 `talkloft-audio` 를 `default-features = false` 로 써서 조각 나누기·리샘플링·VAD 만 들인다(cpal 없음).
- Android 대상은 `aarch64-linux-android`·`x86_64-linux-android` 이고 `rust-toolchain.toml` 의 `targets` 에 둔다(그래서 모든 CI 잡의 `rustup toolchain install` 이 두 대상의 표준 라이브러리도 받는다). 빌드는 `cargo-ndk` 4.1.2(`mise.toml`), NDK 는 r28c `28.2.13676358`(`apps/android/gradle/libs.versions.toml` 의 `ndk` 하나 — AGP 와 CI 가 그 값을 읽는다), ffi 의 NDK API 수준은 26 이다. 릴리스 `.so` 는 `scripts/build-android-ffi.sh` 가 빌드·strip 하고 크기를 적는다(값은 [Android 앱](android.md) 「빌드」).
- ffi 의 Android 전용 코드(TLS 검증기 초기화, `crates/ffi/src/android.rs`)와 그 의존(`jni`·`rustls-platform-verifier`)은 `cfg(target_os = "android")` 뒤에 있다([FFI](ffi.md) 「Android TLS 초기화」).
- 생성된 Kotlin 바인딩은 커밋한다(`bindings.ts` 와 같은 규칙: Rust 문서 주석만 고쳐도 다시 생성해 함께 커밋한다).
- 모델 릴레이([D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md), 설계는 [모델 릴레이와 통합 처리](relay.md). `talkloft-opus`·`talkloft-relay-proto`·core 의 `PipelineProvider`·릴레이 라이브러리 `apps/relay`(작업 C, [relay.md](relay.md) 「릴레이 서버」)가 모두 구현돼 있다): 크레이트 `talkloft-relay-proto`(와이어 타입·프로토콜 판·`talkloft-relay:` URI, serde 만)와 `talkloft-opus`(Opus 인코드·디코드·조각 본문 틀, 아래 「`talkloft-opus`」), 라이브러리 `apps/relay`(`talkloft-relay`, axum, 실행 파일과 이미지는 [통합 서버](server.md)). `apps/relay` 는 core·llm·config·relay-proto·opus 에 의존하고 store·sync·host·runtime 을 모른다(store 는 core 를 거쳐 들어오므로 직접 의존하지 않는다는 뜻이다). `talkloft-llm` 은 `RelayPipeline`(core `PipelineProvider` 구현)을 위해 relay-proto·opus 를 더하고, 제공자 만들기를 공개 함수로 내어 host 와 릴레이가 같이 쓴다. host 는 설정 묶음·통합 처리 고르기·`PipelineDisclosure` 를 맡는다.

### `talkloft-opus`

D-74 「Opus 압축 업로드」의 틀을 코드로 정한 것이다. 기기(`RelayPipeline`)와 릴레이가 같은 크레이트로 인코드·디코드하므로 틀은 이 크레이트 밖에 적지 않는다.

- 인코더는 순수 Rust 구현 `opus-rs`(정확한 판 고정, BSD-3-Clause)다. C 빌드가 없어 Android 두 대상에 NDK 없이 교차 컴파일되고, 기준 구현 libopus 와 맞대는 시험(시험 전용 의존 `opus` → libopus 1.6.1)이 왕복을 지킨다. libopus 보다 인코드가 1.7~1.9배 느리고 실행 파일이 약 280 KB 더 커지지만, SNR 은 같고(±0.03 dB) 12초 조각을 0.3초 안팎에 인코드한다(Apple Silicon, 2026-11-26). 올릴 때는 `talkloft_opus::ENCODER` 도 함께 바꾼다 — 0.x 판은 판마다 출력이 바뀌고, 평가 캐시가 이 값으로 갈린다.
- 꼴: 16 kHz 모노, `VOIP` 응용, 20 ms 프레임(320 샘플), 고정 비트율(CBR, `Kbps` 6..=510, 첫 값 24). 패킷은 비트율로 크기가 정해진다(24 kbps 에 60 바이트).
- 본문: 컨테이너 없이 「길이(2바이트, **큰 끝**) + 패킷」을 이어 붙인다. 길이 0 이나 1275 바이트(RFC 6716 패킷 상한) 초과, 끊긴 본문, 20 ms 프레임 하나가 아닌 패킷은 디코드 오류다.
- 지연 맞추기: 인코더 lookahead(16 kHz 에서 104 샘플)만큼 인코드 끝에 0을 더 넣고 디코드 앞을 버린다. 풀어낸 PCM 은 원래 PCM 과 시각이 맞고 길이는 원래 길이 이상·원래 길이 + 320 샘플 미만이다. 본문에 원래 길이를 싣지 않으므로 끝의 20 ms 미만은 0에 가까운 소리다.
- 받은 본문은 믿지 않는다: `decode(body, max_samples)` 는 부른 쪽이 정한 샘플 상한을 넘으면 오류다(작은 본문이 큰 PCM 으로 부풀지 않게). 릴레이는 조각 길이 상한(`vad.max_chunk_ms` 에 여유)으로 이 값을 준다.
- `ENCODER`(`opus-rs <판>`)는 평가 STT 캐시 키에 든다. 인코더 판을 올리면 출력이 바뀌므로 캐시가 저절로 갈린다(시험이 `Cargo.lock` 과 견준다).

## 실행 파일

| 실행 파일 | 크레이트 | 역할 |
| --- | --- | --- |
| `talkloft-app` | `apps/desktop/src-tauri` | 데스크톱 앱. 단축키 대기, 플로팅 UI, 설정 창 |
| `talkloft` | `apps/cli` | CLI: `eval`, `traces`, `settings`(`export`·`import`·`history`·`undo`·`schema`, D-27·D-36), `models`(`list`·`download`·`verify`, D-22), `diagnostics`(`export`, D-24), `replay`, `compare`, `prompt`, `examples`, `dict`, `stats`, `mcp`, `skill` (D-14, D-17, D-18) |
| `talkloft-server` | `apps/server` | 사용자가 띄우는 서버. 동기화와 모델 릴레이를 한 포트로 연다([통합 서버](server.md)) |

`talkloft-app`·`talkloft` 는 모두 첫 줄에서 엔진 워커 호출인지 확인한다(`--transcribe-worker`, Handy 방식). STT를 쓰는 실행 파일은 자기 자신을 워커로 다시 띄우므로, 엔진이 죽어도 앱이나 CLI는 살아 있다.

CLI를 앱과 같은 실행 파일에 넣지 않는 이유:

- Windows 릴리스 빌드의 Tauri 앱은 GUI 서브시스템이라 콘솔 출력이 없다. 에이전트가 CLI의 JSON 출력을 읽어야 하므로 콘솔 실행 파일이 따로 필요하다.
- CLI가 Tauri와 웹뷰를 끌고 오지 않아 빠르게 뜨고, 빌드도 가볍다.

CLI 설치: 앱 설정 창의 "CLI 설치"가 macOS에서는 앱 번들 안의 `talkloft`를 `/usr/local/bin`(또는 `~/.local/bin`)에 심볼릭 링크로 걸고, Windows에서는 설치 폴더를 사용자 PATH에 더한다.

## 데스크톱 UI

- `apps/desktop/ui`: React + TypeScript + Vite, 패키지 관리자는 pnpm.
- 창 세 종류: 설정 창, 녹음 알약, 미리보기 패널(D-19). 알약과 패널은 같은 웹뷰 페이지의 다른 경로로 띄운다.
- 미리보기 패널의 에디터는 CodeMirror 6 이다(`@codemirror/state`·`view`·`commands`, [D-92](../../adr/d-92-preview-editor-voice-edits.md)). 코드는 `ui/src/preview/editor/` 에 있다.
    - **`index.html` 의 빈 `<style id="style-nonce"></style>` 를 지우지 않는다.** CodeMirror 는 스타일을 실행 중에 넣는데 출시 빌드의 CSP 가 nonce 없는 스타일을 막는다. Tauri 는 빌드 때 `style` 요소에 nonce 자리를 넣고 페이지를 열 때마다 값을 바꾼다. 에디터가 그 값을 읽어 쓴다. 개발 서버에는 CSP 가 없어, 지우면 출시 빌드에서만 깨진다. 시험 `index_html_keeps_the_place_for_the_style_nonce` 가 막는다.
    - 에디터나 패널을 고치면 `pnpm --filter talkloft-ui webkit-check` 를 돌린다. 화면 없는 WebKit 에 같은 CSP 로 띄워 조합·잠금·선택·배치를 본다. CI 는 돌리지 않는다. 처음에는 `pnpm --filter talkloft-ui exec playwright install webkit` 이 필요하다. 진짜 한글 입력기는 보지 못하므로 [수동 확인](../manual-check.md)의 「미리보기」 행을 함께 본다.
- 설정 창의 내비는 네 묶음이다([D-68](../../adr/d-68-desktop-ui-redesign.md)): 홈 / 받아쓰기(기본 설정·프로필·사전) / 활동(기록·통계) / 관리(API 키·가져오기·내보내기·문제 해결). 설정 도우미(첫 실행 안내)는 내비에 없는 전용 화면이다. 화면의 틀과 조작은 [설정](config.md) 「설정 창의 틀」.
- 화면의 기초는 공용이다: 색 토큰(로고 색에서 만든 청록 강조색, 그쪽으로 살짝 기운 중립색, [D-90](../../adr/d-90-logo-accent-color.md)), 대비 기준, 다크 모드, 시스템 글꼴, SVG 아이콘 한 벌(D-68). 색은 `styles.css` 의 토큰으로만 쓰고 대비는 `styles.test.ts` 가 잰다. 글자 아이콘과 프로필 이모지를 아이콘 자리에 쓰지 않는다.
- 로고 원본은 `apps/desktop/src-tauri/icons/source/` 의 SVG 셋(앱 아이콘, macOS 여백을 둔 앱 아이콘, 메뉴 막대 마크)과 `apps/desktop/ui/public/favicon.svg`(32px 이하용, 설정 창과 설정 도우미 왼쪽 위에도 쓴다)다. 앱 아이콘·메뉴 막대 아이콘·README 로고는 `scripts/gen-icons.mjs` 로 만들어 커밋한다. Android 런처 아이콘은 같은 마크를 벡터 자원으로 옮긴 것이라(`apps/android/app/src/main/res/drawable/ic_launcher_*.xml`) 로고가 바뀌면 손으로 함께 고친다.
- Rust ↔ TypeScript 타입은 tauri-specta로 생성한다(Handy와 같은 방식). 생성은 `cargo run -p talkloft-app --example export_bindings`이고 결과는 `apps/desktop/ui/src/bindings.ts`다. 생성 파일은 커밋하고, CI의 UI 잡이 같은 명령 뒤 `git diff --exit-code`로 커밋본과 같은지 확인한다. 이 단계 때문에 UI 잡은 앱 전체(엔진 포함)를 빌드한다. 명령·이벤트 타입의 문서 주석(`///`)도 생성 파일에 들어가므로, 주석만 고쳤어도 생성 명령을 다시 돌려 `bindings.ts` 를 함께 커밋한다. 주석 한 줄만 달라도 UI 잡이 실패한다.
- 앱 화면이 사용자에게 보이는 안내 문구는 「~어요」체로 쓴다. 설정 검증의 진단 문구는 CLI와 화면이 같이 쓰므로 「~다」체이고, 화면은 그것을 「~어요」체 안내 아래에 그대로 붙인다. YAML 가져오기·되돌리기 확인·저장 뒤 경고는 진단 줄(`<파일>:<줄>:<칸>: error: <키 경로>: <이유>`, 설정 DB의 값이면 파일 자리에 몫 이름이 오고 줄·칸이 없다)을 CLI와 같은 모양으로, 칸 저장과 첫 실행 안내의 거부는 「키 경로: 이유」로 붙인다([설정](config.md) 「1단계 설정 화면」). 녹음을 시작하지 못한 알림(알약의 「녹음할 수 없어요」)은 src-tauri 가 Rust 오류 문장 대신 까닭 코드(`events::NotReadyReason`: 모델 없음·받는 중·올리는 중·쓸 수 없음, 마이크 없음·권한 없음·열지 못함, 음성 구간 감지 실패)를 보내고 화면이 「~어요」체 문구를 고른다(`format.ts` 의 `notReadyText`). 오류 문장은 로그에만 남긴다. 준비 상태 할 일의 `model_failed`·`hotkeys_not_started`·`hotkey_failed`(`model_setup::ModelProblem`·`readiness::HotkeyStartFailure`·`HotkeyFailureReason`), 모델 받기 실패(`model-download` 의 `failed`, `model_setup::DownloadFailure`)와 모델 파일 `invalid` 의 사유(`ModelProblem`), 명령의 오류 결과(`commands::CommandError`)도 같은 방식이다(`format.ts` 의 `modelProblemText`·`downloadFailureText`·`todoText`·`commandErrorText`). 사용자가 고칠 때 필요한 원문(모델 파일 경로, 내보내기에서 겹친 파일 이름, 파일을 쓰지 못한 OS 오류 문장, 저장된 설정의 진단 줄)만 문구 뒤에 붙이고, 받아쓴 내용·API 키는 싣지 않는다. 아직 Rust 문장을 그대로 붙이는 것: 시작 실패 화면의 사유(`startup_error`), 설정 DB를 읽지 못한 화면에서 YAML 가져오기가 검증 밖 이유로 실패한 한 줄과 「기본값으로 초기화」가 실패한 까닭(`ImportFailed::one`·`CommandError::SettingsReset` 의 `detail`. 데이터 폴더 경로가 들 수 있어 로그에는 남기지 않는다), 설정 반영 결과(`config-reloaded`·저장 뒤 경고)의 구성 오류 줄(`AssemblyError`), API 키 상태 「읽지 못함」의 이유(`settings_screen::KeyState::Unreadable` 의 `reason`, `SecretError` 문장).
- 화면 문구는 한국어 원문과 영어 번역 두 벌이다(아래 「화면 언어」).
- 설정 창에 들어가는 길은 트레이 메뉴(「설정 열기」·「기록」·준비 상태)와, macOS 에서 이미 도는 앱을 Finder·Spotlight 로 다시 여는 것(`applicationShouldHandleReopen`, Tauri `RunEvent::Reopen`, `shell::windows::reopen`, [D-88](../../adr/d-88-reopen-opens-settings.md))이다. macOS 앱은 Accessory 정책이라([D-38](../../adr/d-38-macos-accessory-pill-full-screen.md)) Dock 아이콘도 Cmd+Tab 항목도 없어, 메뉴 막대가 붐벼 트레이 아이콘이 가려지면 다시 열기가 남은 길이다. 다시 열면 설정 창이 열려 있을 때 경로를 옮기지 않고 앞으로만 가져온다(보던 화면에서 끌어내지 않게). 없으면 시작할 때처럼 안내를 마치지 않았으면 이어 갈 안내 단계, 아니면 홈으로 연다. 배선(`lib.rs` 의 `RunEvent::Reopen` 갈래)은 시험이 잡지 못한다 — 그 이벤트는 Tauri 밖에서 만들 수 없어서다. 시험은 경로 판정과 가짜 앱에서 창이 뜨는 것만 본다.
- 설정 창 경로(홈·기록·문제 해결·편집·안내)는 src-tauri `events::route` 가 원천이다. 같은 값을 바인딩 상수 `ROUTES` 로 내보내고, 화면 라우터와 탐색 막대가 그것을 쓴다. 트레이·`fix_last` 가 여는 경로와 화면 라우터가 어긋나지 않게 하기 위해서다.

### 화면 언어

[D-70](../../adr/d-70-desktop-ui-languages.md). 데스크톱 앱이 사람에게 보이는 문구를 한국어(원문)와 영어로 낸다. 받아쓰기 결과 언어는 이것과 따로다(기기 설정 `ui.language` 는 셸과 UI 만 읽는다, [설정](config.md) 「config.yaml」 규칙).

```mermaid
flowchart LR
    S[ui.language<br/>system·ko·en] --> R[셸 ui_language::resolve]
    P[macOS 선호 언어] --> R
    R --> T[트레이·Secure Input 경고·파일 창 제목<br/>셸의 언어별 표]
    R -- "ui_language 명령<br/>ui-language-changed 이벤트" --> W[창 세 개<br/>i18n 사전]
```

- 셸의 판정(`apps/desktop/src-tauri/src/ui_language.rs`): `ko`·`en` 은 그대로, `system` 이면 macOS 선호 언어 목록(`NSLocale.preferredLanguages`)을 앞에서부터 보고 주 언어가 `ko`·`en` 인 첫 언어, 둘 다 없으면 영어다. Windows 는 목록을 읽지 않아 영어다(D-40, 확인하지 않는다). 설정 DB 를 읽기 전(시작 실패·설정을 읽지 못한 화면)에는 `system` 으로 판정한다.
- 셸은 설정이 바뀐 뒤처리(`Services::after_settings_change`)마다 다시 판정하고, 바뀌었으면 트레이 고정 항목과 맨 위 준비 상태를 다시 쓰고 `ui-language-changed` 를 보낸다. 다시 시작하지 않는다. `system` 이면 OS 선호 언어도 이때 다시 읽는다 — 설정이 바뀌지 않는 동안 OS 언어를 바꾼 것은 따라가지 않는다.
- 셸의 문구(트레이 메뉴, 내용 디버그 항목, Secure Input 경고, 파일 고르기·저장 창 제목과 거르개 이름)는 `ui_language::Text` 의 언어별 `match` 표와 변수 있는 문구 함수에 둔다. 셸 로그·트레이스는 번역하지 않는다.
- 창은 처음 그리기 전에 `ui_language` 명령으로 언어를 받고(`main.tsx` 의 `startLanguageSync`), 그 뒤 이벤트를 따른다. `<html lang>` 도 그 언어로 바꾼다.
- macOS 권한 요청 문구는 macOS 가 시스템 언어로 고른다: `src-tauri/macos/<언어>.lproj/InfoPlist.strings` 를 `tauri.conf.json` 의 `bundle.macOS.files` 가 번들 `Contents/Resources/` 에 넣는다. `Info.plist` 의 문구는 그 둘에 없는 언어의 기본값이다. 화면 언어를 따르지 않는다.

UI 사전(`apps/desktop/ui/src/i18n/`):

- `ko/` 가 원본, `en/` 이 번역이다. 영역마다 파일 하나(`ko/common.ts`, `ko/settings/<화면>.ts` …)이고 `ko/index.ts` 가 묶어 `Messages` 타입을 만든다. `en/` 의 영역 파일은 `satisfies Messages["<영역>"]` 라 키가 빠지거나 함수 인자가 다르면 `pnpm typecheck` 가 실패한다. 새 영역은 두 `index.ts` 에 함께 더한다.
- 항목은 글자이거나, 변수가 있으면 함수다(`(n: number) => string`). 영어 복수형은 `en/plural.ts`(`Intl.PluralRules("en")`)로 고르고, 한국어는 단위 명사(「3개」)라 복수형이 없다. 한국어 조사는 변수 뒤에 오지 않게 문장을 짠다. 문장 중간에 링크·`<kbd>`·`<code>`·굵은 글자가 끼면 앞·뒤 조각(`…Before`·`…After`)으로 나눈다 — 미리보기 위쪽 줄은 한국어 「**Slack** 에 넣어요」, 영어 「Into **Slack**」 처럼 앞 조각이 언어마다 비거나 찬다. 알림·준비 상태·클립보드 사유·모델 문제·선택 텍스트 명령 사유 문구는 `notice.ts`(알약과 설정 창이 함께 쓴다), 알약은 `pill.ts`, 미리보기 패널은 `preview.ts` 다. 화면에 남겨 두는 오류는 문장이 아니라 코드(`CommandError`)로 쥐고 그릴 때 문장으로 바꾼다 — 그래야 언어가 바뀌면 그 언어로 다시 그린다.
- 화면은 `useT()`(`i18n/react.ts`)로 지금 사전을 읽는다. 창의 뿌리(`Settings`·`Pill`·`Preview`)가 `useT()` 를 부르므로 언어가 바뀌면 그 아래가 다시 그린다. 순수 모듈(`*Logic.ts`·`screen.ts`·`format.ts`)은 `t()`(`i18n/index.ts`)로 읽고, 언어를 정하기 전(시험 포함)에는 한국어다. 그래서 순수 모듈은 문구를 모듈 상수로 두지 않고 부를 때 사전을 읽는 함수로 둔다(`navGroups()`, `llmMethods()` …).
- 숫자·날짜는 `formatNumber`·`formatDateTime`(`Intl`, `ko-KR`·`en-US`)으로 낸다. `toLocaleString` 에 지역을 박지 않는다.
- 사용자가 쓴 값(프로필 이름·사전·지시문)과 받아쓴 글은 번역하지 않는다. 기록 DB·트레이스에는 코드를 남기고 화면이 그때의 언어로 읽는다.
- 기본 프로필 이름(D-70 「기본 프로필 이름」): 셸이 저장된 `name` 을 기본 YAML(`talkloft_config::defaults`)의 그 `id` 이름과 글자 그대로 견줘(`src-tauri/src/default_profile_name.rs`) 프로필 이름을 넘기는 화면 값마다 `name_is_default` 를 싣는다(`ProfileView`·`ProfileLlmView`·`ProfileSpeechView`·`PlaygroundProfileOption`). 화면은 `i18n/profileName.ts` 의 `profileName` 으로 보이고, 그것이 `true` 일 때만 `profileNames` 사전의 이름을 쓴다. 이름 칸은 보이는 이름 그대로 떠나면 쓰지 않는다(`profileNameCommit`) — 영어 화면에서 칸을 지나기만 해도 영어 이름이 저장되지 않게 한다. 알약(`PillProfile`)과 미리보기의 번호 칩(`PreviewProfile`)·「다시 정리 중 · <프로필>」(`PreviewBusy::Recleaning` 의 `profile_id`·`name_is_default`)도 같은 값을 싣는다.
- 시험: `*.test.ts` 는 한국어 사전으로 지금 문구를 그대로 확인한다. `i18n/i18n.test.ts` 는 영어 복수형과 영어 사전에 한글이 남지 않았는지 본다. 화면 컴포넌트는 `settings/render.test.ts`(틀·홈·기본 설정)와 `settings/screens.test.ts`(나머지 화면)가 `react-dom/server` 로 두 언어로 그려 본다 — 시험 파일이 `module.register` 로 거는 `src/test/tsx-hooks.mjs` 가 `.tsx` 를 vite 의 oxc 변환으로 읽는다. 효과(`useEffect`)는 돌지 않아 처음 그림만 보므로, 값이 있어야 그려지는 부분은 안쪽 부품에 값을 넣어 그린다. `i18n/profileName.test.ts` 는 한국어 사전의 기본 프로필 이름이 기본 YAML 과 같은지 본다.

## 가져온 코드 관리 (D-04)

| 원본 (Handy `src-tauri/src/`) | 옮길 곳 | 고칠 것 |
| --- | --- | --- |
| `audio_toolkit/` | `crates/audio/src/handy/` | Handy 설정 타입 대신 talkloft-config 타입 사용 |
| `engine_supervisor/` | `crates/engine/src/supervisor/` | 워커 플래그 이름, 로그 환경 변수 이름 |
| `paste_tx/` | `crates/platform/src/paste/` | Tauri `AppHandle` 대신 메인 스레드 실행 trait |
| `secure_input.rs` | `crates/platform/src/secure_input.rs` | Tauri 단축키 대체 등록 부분을 trait으로 분리 |

- Handy에서 가져오는 코드는 모두 같은 커밋 `48a3d8e9ee456c1c6a3b7223779271c457890b4d`(transcribe-cpp `0.3.1`을 쓰는 판)에서 가져온다. 이 커밋 다음의 Handy는 녹음을 `handy-recorder` 크레이트로, Silero VAD를 transcribe.cpp VAD로 옮겼으므로 더 새 커밋으로 올리려면 결정(D-04)부터 바꾼다.
- 가져온 디렉터리마다 `UPSTREAM.md`에 원본 경로, Handy 커밋 해시, 가져온 날짜, 바꾼 점을 적는다(`crates/audio/src/handy/`, `crates/engine/src/supervisor/`, `crates/platform/`). 원본 그대로의 사본은 `Import Handy … verbatim at 48a3d8e` 제목의 커밋에 있고, 바꾼 내용은 그 커밋과의 diff로 본다. 저장소 루트의 `THIRD_PARTY_NOTICES.md`에 MIT 저작권 고지를 모은다.
- 가져온 파일의 맨 위 저작권 주석은 지우지 않는다.
- 분기마다 `UPSTREAM.md`의 커밋 이후 원본 경로의 변경을 확인한다(D-04 운영 원칙).

## 공통 규칙

- Rust 에디션: 새 크레이트는 2024, 가져온 코드가 있는 크레이트(`audio`, `engine`, `platform`)는 원본과 같은 2021.
- 공통 의존성 버전은 워크스페이스 루트 `[workspace.dependencies]`에 한 번만 적는다. 고정할 것: `transcribe-cpp`·`transcribe-cpp-sys` `"=0.6.0"`([D-84](../../adr/d-84-cohere-transcribe2.md) 3, 확정. D-04·D-21 의 `=0.3.1` 을 보완. 모델 파일은 매핑하지 않고 메모리에 복사해 올린다), `handy-keys = "0.3.4"`, `cpal = "0.16"`, `rubato = "0.16"`, `vad-rs`(git, 커밋 고정).
- GPU 백엔드 기능은 `talkloft-engine`의 대상별 의존성으로 켠다: macOS `metal`, Windows x86_64 `vulkan`(+ 선택 기능 `cuda`).
- `talkloft-engine` 빌드(transcribe-cpp-sys)에는 cmake 실행 파일이 필요하다. 버전은 `mise.toml`이 고정한다. Windows 빌드에는 Vulkan SDK도 필요하다.
- `vad-rs`는 빌드 때 `ort-sys` 빌드 스크립트가 ONNX Runtime 바이너리를 내려받는다. 오프라인 빌드·배포 패키지를 만들 때 이 파일이 필요하다.
- 비동기 런타임은 tokio 하나. core의 공개 API는 async이고, 블로킹 작업(엔진 호출, SQLite 쓰기)은 `spawn_blocking`으로 감싼다.
- 오류: 라이브러리 크레이트는 `thiserror`로 오류 타입을 정의하고, 실행 파일만 `anyhow`를 쓴다.
- 로그: `tracing`. 받아쓴 내용은 `Sensitive<String>`으로 다뤄 로그에 나가지 않게 한다. 규칙은 [로그와 진단 정보](logging.md)(D-24).

## 테스트와 CI

| 대상 | 실행 환경 | 내용 |
| --- | --- | --- |
| 전 크레이트 공통 | macOS(Apple Silicon) | `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, `cargo test --workspace`. `--all-features`는 쓰지 않는다(engine의 `cuda`가 Windows에서 CUDA 툴킷을 요구한다) |
| 전 크레이트 컴파일 | Windows | 링크하지 않는 `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`만. `cargo test`와 링크(`vulkan-1.lib`를 찾지 못해 실패한다)는 Windows 지원 단계에서 다시 켠다([D-40](../../adr/d-40-defer-windows-support.md)). 빌드 스크립트가 쓰는 Vulkan SDK를 판 고정으로 깐다 |
| core·config·store·eval·sync-proto·sync·sync-server·opus·relay-proto·relay·server | Linux (빠른 확인용) | 위와 같음. OS 연동 크레이트는 제외. 서버 컨테이너 이미지가 빌드되는지(`docker build -f apps/server/Dockerfile .`, 올리지 않음) |
| 금지 의존 | Linux | `scripts/check-forbidden-deps.sh`: `cargo tree --target all`(모든 OS 의 일반·빌드 의존)로 core 에 Tauri·reqwest·hyper·cpal·transcribe-cpp·handy-keys·OS API 크레이트·위층 talkloft 크레이트(sync 포함)가, platform 에 Tauri·core 가, sync-proto 에 다른 talkloft 크레이트·암호·HTTP 크레이트가, sync 에 core·Tauri·keyring 이, sync-server 에 sync-proto 밖의 talkloft 크레이트(허용 목록으로 본다)·봉투를 열 암호 크레이트·reqwest 가 없는지 본다. 이름으로 고른 목록이라 목록 밖의 크레이트와 시험 전용 의존은 보지 않는다. 새 OS·UI·네트워크·STT 의존을 들이면 목록에도 더한다. host 에 cpal·transcribe-cpp·keyring·Tauri·`tracing-appender`·gethostname·audio·engine·runtime 이 없는지, `audio` 를 기본 기능 없이(`--no-default-features`) 보면 cpal 이 없는지, ffi 에 runtime·engine·platform·mcp·eval·keyring·cpal·Tauri·`tracing-appender`·gethostname 이 없는지도 본다(D-72). 의존 목록만 보고 빌드하지 않으므로 `capture` 를 끈 audio 가 컴파일되는지는 보지 않는다. 워크스페이스 빌드도 runtime 이 켠 기본 기능과 합쳐 빌드하므로 보지 못한다 — 그래서 Linux 잡이 `cargo check -p talkloft-audio --no-default-features --all-targets` 를 따로 돌린다. 릴레이(D-74): `talkloft-relay-proto` 에 다른 talkloft 크레이트와 HTTP 크레이트가, core 에 `talkloft-relay-proto` 가 없는지 본다(작업 A). `apps/relay` 에 sync·sync-proto·host·runtime·engine·platform·audio·eval·mcp·ffi·transcribe-cpp·cpal·keyring·Tauri·봉투 암호 크레이트가 없는지, store 에 직접 의존하지 않는지(core 가 store 를 끌어오므로 일반 의존 전체로는 막지 못한다) 본다. `apps/sync-server` 에 core·relay 크레이트가 없는 것은 sync-server 의 허용 목록(sync-proto 만)이 본다(작업 C). `apps/server` 에 `argon2`·`chacha20poly1305`·`hkdf`·`hmac`·`keyring`·`tauri` 와 기기 쪽 talkloft 크레이트가 없는지 본다(D-91). `talkloft-opus` 에 다른 talkloft 크레이트와 C 빌드(`cmake`·`cc`)·libopus 바인딩(`opus`·`opusic-sys`·`audiopus_sys`)이 없는지 본다(libopus 는 시험 전용 의존이라 보지 않는다) |
| Android 빌드 (2단계, D-72) | Linux | CI `android` 잡 앞부분: NDK(`sdkmanager`, 판은 `libs.versions.toml`), Android 대상 clippy(`cargo ndk -t arm64-v8a clippy -p talkloft-ffi`), `scripts/build-android-ffi.sh`(`talkloft-ffi` 릴리스를 `arm64-v8a`·`x86_64` 로 빌드만 하고 strip 한 `.so` 크기를 잡 요약에), `talkloft-opus` 의 Android 두 대상 교차 빌드. 시험은 호스트에서 돈다(에뮬레이터 없음) |
| FFI 바인딩 (2단계, D-72) | macOS | `ffi-bindings` 잡: `scripts/gen-ffi-bindings.sh` 뒤 생성 Kotlin(`crates/ffi/bindings/kotlin/`)이 커밋본과 같은지(`git diff --exit-code`, 새 파일도), `scripts/check-ffi-sensitive.sh`(레코드·오류 갈래의 `String` 필드 이름이 내용을 뜻하는 목록에 걸리는지, `SensitiveText` 의 `toString` 덮어쓰기. 이름으로 고른 목록이라 리뷰를 대신하지 않는다, [FFI](ffi.md) 「검사」). 이어서 그 호스트 라이브러리(`target/debug/libtalkloft_ffi.dylib`)를 생성 바인딩·JNA 로 부르는 JVM 시험(`apps/android` `:core-bridge` 의 `RealFfiTest`, `-Ptalkloft.hostFfiDir=target/debug`). JDK 는 `mise.toml`, Kotlin 은 Gradle 판 목록(`libs.versions.toml`)이 고정한다([D-77](../../adr/d-77-kotlin-version-in-gradle-catalog.md)) |
| Android 앱 (2단계, D-75) | Linux | `apps/android` 의 `-Ptalkloft.rust=true assembleDebug`(cargo ndk 로 빌드한 `.so` 를 APK 에), JVM 단위 시험·Robolectric(입력·화면 시험, 에뮬레이터 없음), Android lint(`MissingTranslation`·사용자 규칙 `TalkloftSensitiveLog` 등 오류로, 그 규칙의 시험 `:lint-rules:test`), Silero 모델 자산(`scripts/fetch-silero-vad.sh`), 디버그 APK·릴리스 `.so` 산출물(CI `android` 잡). 실제 기기 확인은 사람([D-75](../../adr/d-75-android-ime-app.md) 작업 F, [Android 앱](android.md) 「릴리스 확인」) |
| UI | macOS | 데스크톱 UI 의 `pnpm typecheck`, `pnpm lint`, `pnpm test`, tauri-specta 생성 파일 일치 확인(위 「데스크톱 UI」). 콘솔 화면(`talkloft-server-ui`)의 typecheck·lint·test·build([통합 서버](server.md) 「화면」) |
| 엔진 연기 시험 | macOS (Windows는 Windows 지원 단계, D-40) | 작은 공개 모델(whisper-tiny)과 transcribe.cpp 예제 음성으로 `talkloft eval` 한 번. 모델은 CI 캐시 |
| 플랫폼 연동 | 수동 | 붙여넣기 영수증, 선택 텍스트, 포커스 처리는 대상 앱 목록으로 사람이 확인(D-11 검증 목록) |

- core 단위 시험은 가짜 제공자(정해진 응답·지연·오류를 내는 `SttProvider`, `LlmProvider`)로 체인, 폴백, 출력 검사, 프롬프트 조립을 확인한다. 모델과 네트워크 없이 돈다.
- UI 의 상태 → 문구·표시 로직은 순수 모듈(`ui/src/format.ts`, `pill/view.ts`, `settings/logic.ts`)에 두고 `pnpm test`(Node 내장 `node --test`, 타입은 Node 가 지운다)로 시험한다. 새 개발 의존이 없다. 시험 파일(`*.test.ts`)은 `@types/node` 가 없어 tsc 대상에서 빠지고, 시험 대상 모듈끼리 값을 가져올 때는 `.ts` 확장자를 붙인다. 화면 컴포넌트(`.tsx`)를 그려 보는 시험은 위 「화면 언어」의 `settings/render.test.ts` 꼴을 따른다.
- 내 목소리 평가 세트는 CI에서 돌리지 않는다(오디오가 저장소에 없음). 로컬에서 `talkloft eval`로 돌리고 결과 요약만 `eval/reports/`에 커밋한다.
- 로그 내용을 검사하는 시험은 범위 구독자(`set_default`·`with_default`)를 쓰지 않고 전역 구독자로 본다. 범위 구독자는 `tracing` 의 콜사이트 관심 캐시 때문에 다른 스레드가 먼저 지난 자리의 줄을 잃어, 시험 하나뿐인 별도 파일에서도 「로그에 없다」 단언이 거짓 통과할 수 있다(진단: `docs/superpowers/reports/2026-11-28-flaky-relay-log.md`). 같은 바이너리에 다른 시험이 있으면 `talkloft_core::test_support` 로 자식 프로세스에서 돌리고, 캡처가 실제로 돌았는지 「줄이 있다」 단언을 함께 둔다([로그](logging.md) 「구현 규칙」).

## 1단계 구현 순서

크레이트를 아래 순서로 만들면, 앞 단계 결과를 바로 시험하면서 나아갈 수 있다.

1. `config`, `store`: 설정 읽기·검증, 스키마와 마이그레이션.
2. `core` 골격: trait, 체인, 사전 치환, 가짜 제공자로 단위 시험.
3. `eval` 지표 + `cli`의 `eval`: 텍스트 입력만으로 지표 계산 시험.
4. `audio`, `engine`: Handy 코드를 옮기고 `talkloft eval`로 실제 STT 연결(D-05 비교 시작).
5. `llm`: 제공자 연결, LLM 단계까지 평가. 앱에서 LLM 정리를 켜는 것은 로드맵 3단계지만, 평가로 미리 볼 수 있게 1단계 끝에 만든다.
6. `platform` + `apps/desktop`: 단축키, 녹음 알약, 붙여넣기. 여기서 처음으로 실제 앱에서 받아쓰기.
7. `cli`의 `traces`(읽기 전용).

## 확인할 것

- macOS 키체인: 앱(`talkloft-app`)이 저장한 API 키를 CLI(`talkloft`)가 읽을 때 접근 허락을 묻는다. 같은 개발자 서명과 키체인 접근 그룹으로 묻지 않게 할 수 있는지, 아니면 첫 사용 때 한 번 허락받는 것으로 둘지 구현 때 확인한다.
