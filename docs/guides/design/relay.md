# 모델 릴레이와 통합 처리

- 관련 결정: [D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md)(이 문서의 원본 결정), [D-08](../../adr/d-08-provider-interface.md)(제공자 trait), [D-54](../../adr/d-54-llm-warm-up-at-recording-start.md)·[D-60](../../adr/d-60-cleanup-waits-for-the-warm-up.md)(준비 운전), [D-67](../../adr/d-67-drop-weak-chunks.md)(약한 조각), [D-71](../../adr/d-71-self-hosted-sync.md)(동기화와 신뢰 경계), [D-72](../../adr/d-72-android-ffi-boundary.md)(Android 세션 겉면), [D-73](../../adr/d-73-cloud-stt-and-shared-routing.md)(전송 표시의 값)
- 함께 읽을 것: [제공자 인터페이스](providers.md) 「체인과 폴백」, [설정](config.md) 「config.yaml」, [저장소와 크레이트 구조](workspace.md) 「2단계에서 더하는 크레이트」, [로그와 진단 정보](logging.md)
- 코드의 자리:
  - core 의 `PipelineProvider`·`PipelineSession`: 녹음 세션의 통합 처리 길과 단계별 폴백.
  - `talkloft-config`: `pipeline.*`, 프로필 `pipeline.mode`, 검증, 설정 묶음의 꼴(`talkloft_config::bundle`).
  - `talkloft-relay-proto`(와이어 타입·연결 URI), `talkloft-opus`(Opus 틀), `apps/relay`(아래 「릴레이 서버」).
  - 기기 쪽(아래 「기기 쪽 구현」): HTTP 구현 `RelayPipeline`(`talkloft-llm`), 묶음 만들기·고르기·토큰·전송 표시·연결 확인과 연결·끊기(`talkloft_host::relay`), `talkloft relay check`, `talkloft eval --pipeline`, 동등 시험.
  - 데스크톱: 설정 창 「릴레이」 화면과 프로필 「처리 방식」(아래 「데스크톱 화면(작업 E)」), 받아쓰기 흐름 `dictation/`(아래 「데스크톱 받아쓰기(작업 E 음성)」).
  - Android: ffi 의 릴레이 연결·연결 확인·전송 표시와 `DictationSession` 의 통합 처리 길([Android FFI](ffi.md) 「릴레이」·「받아쓰기 세션」).

모델 릴레이(라이브러리 `talkloft-relay`)는 사용자가 띄우는 [통합 서버](server.md)의 한쪽으로, GPU 가 없고 모델을 돌리지 않는다. 기기가 보낸 조각 오디오와 그 발화의 설정 묶음을 받아 STT → 사전 치환 → 정리를 core 코드 그대로 서버에서 하고(통합 처리), 인증된 OpenAI 호환 주소로 뒤의 추론 서버 묶음을 라우팅하며(게이트웨이), 업스트림이 살아 있는지 서버 쪽에서 본다. 기기는 녹음·조각 나누기·입력·기록을 그대로 하고, 릴레이가 실패하면 그 발화를 단계별로 처음부터 한다.

```mermaid
flowchart LR
    subgraph dev[내 기기]
        d["데스크톱 · Android<br/>조각 나누기(VAD) · Opus · 설정 묶음<br/>기록 · 트레이스 · 폴백"]
    end
    sync["동기화 서버<br/>암호문만 (D-71)"]
    relay["talkloft-relay<br/>평문 처리 · 상태 없음<br/>인증 · 통합 처리 · 라우팅"]
    infer["추론 서버들<br/>whisper · Ollama · LM Studio"]
    cloud["클라우드 API<br/>(릴레이 설정에서 명시적으로 켠 것만)"]
    dev <-- "암호문 봉투" --> sync
    dev <-- "조각(Opus) + 설정 묶음 → 최종 글" --> relay
    relay <--> infer
    relay -.-> cloud
```

릴레이는 동기화 서버와 이어지지 않는다. 동기화 키를 갖지 않고 동기화 기기로 등록되지 않으며, 그 발화에 쓸 설정은 기기가 세션을 열 때 싣는다(D-74 「신뢰 경계」).

## 신뢰 경계

- 릴레이는 평문을 본다: 처리 중인 오디오, 받아쓴 글, 사전, 프로필의 말투·지시문, 프롬프트 사용자 층, 받아쓰기 방식의 선택 텍스트 맥락(그 프로필이 쓸 때)이 릴레이 메모리를 지난다.
- 릴레이는 요청 본문·오디오·글을 디스크에 쓰지 않고(규칙 4) 로그에 남기지 않는다(규칙 3). 세션 상태는 메모리에만 두고 `finish`·취소나 마지막 요청 뒤 60초(`SESSION_IDLE_SECS`)가 지나면 버린다.
- 기기도 같다: 통합 처리 녹음의 조각 PCM 은 세션이 끝날 때까지 메모리에만 있고(1분에 약 3.8 MB) 폴백이 쓴다. 와이어 타입의 내용 칸(설정 묶음, 결과의 글 셋, 조각 글)은 `Debug` 가 길이·판만 낸다.

## core 의 계약

core 에 `PipelineProvider`·`PipelineSession`(`crates/core/src/pipeline.rs`)이 있다. STT·LLM trait 처럼 운반만 맡고, 시간 제한과 폴백은 core 의 녹음 세션이 한다. core 는 여전히 네트워크를 모른다 — HTTP 구현 `RelayPipeline` 은 `talkloft-llm` 에 둔다(작업 D).

| 자리 | 모양 | 뜻 |
| --- | --- | --- |
| `PipelineProvider::id` | `&str` | 릴레이 ID(`pipeline.relays` 의 키). 로그·트레이스에 남는다 |
| `PipelineProvider::open` | `(PipelineStart, CancelToken) -> Result<Box<dyn PipelineSession>, ProviderError>` | 세션 열기. `PipelineStart` 는 설정 묶음(`PipelineBundle { schema, value: Sensitive<Value> }`)과 프로필 ID·앱 ID·STT 언어·녹음 시작 시각(유닉스 ms, 부르는 쪽이 넣는다) |
| `PipelineSession::chunk` | `(&AudioChunk, CancelToken) -> Result<ChunkAck, ProviderError>` | 조각 하나. 순번은 구현이 센다. `ChunkAck` 는 전사된 조각 수와 `warming` — 내용 없음 |
| `PipelineSession::finish` | `(Instant, CancelToken) -> Result<PipelineOutcome, ProviderError>` | 키를 그 시각에 뗐다. 결과 하나 |
| `PipelineSession::cancel` | `()` | 버림(최선 노력, 기다리지 않는다) |
| `PipelineSession::warming` | `&self -> bool`(기본 `false`) | 세션을 연 답의 `warming`. core 는 열자마자 한 번 읽어 첫 조각의 답(최대 12초)을 기다리지 않고 「모델 불러오는 중」을 켠다 |
| `PipelineOutcome` | `raw_text`·`replaced_text`·`final_text`(`Sensitive`), `status`(`Ok`·`Empty`·`Fallback(FallbackReason)`), `trace` | `trace`: 조각마다 업스트림·모델·`stt_ms`·실은 용어 수·글, STT 실패 시도(조각 순번), LLM 시도, 결과를 낸 LLM 업스트림·모델·`llm_ms`·토큰, `llm_skipped_reason`, `prompt_version_id`. 시도는 `PipelineAttempt`(이름으로 된 결과 — 릴레이에만 있는 `skipped_down` 때문에 core `Attempt` 를 쓰지 않는다) |

- 시간 제한(`PipelineTimeouts`)은 기기 쪽이다: 세션 열기·조각마다 `request`(기본 10초), `finish` 는 `finish`(기본 30초). 설정 `pipeline.relays.<id>.timeout_ms`·`finish_timeout_ms` 가 바꾼다. 넘기면 `Timeout` 이고 구현에 넘긴 자식 취소 토큰을 켠다.
- 오류 분류는 지금 표 그대로다(`Timeout`·`Unavailable`·`Auth`·`InvalidOutput`·`Cancelled`). 릴레이 오류 응답을 어느 분류로 받는지는 아래 「오류」.

## 녹음 세션

`RecordingSession::start_integrated(source, stt, settings, IntegratedPipeline { provider, start, timeouts })` 가 통합 처리 녹음이다. `RecordingSession::start` 는 단계별 녹음 그대로다. 어느 쪽으로 시작할지는 host 조립이 설정으로 고른다(`PipelineConfig::integrated_relay`, 아래 「기기 쪽 설정」, 작업 D).

```mermaid
sequenceDiagram
    participant A as AudioSource (VAD)
    participant S as RecordingSession
    participant R as PipelineSession (릴레이)
    participant T as StreamingTranscriber (기기 STT 체인)
    S->>R: open (request 시간 제한)
    loop 조각마다
        A->>S: AudioChunk
        S->>S: 메모리에 둠 (약한 조각 포함)
        S->>R: chunk (약한 조각은 올리지 않음)
    end
    S->>R: finish (finish 시간 제한)
    alt 결과가 옴
        R-->>S: PipelineOutcome
    else 열기·조각·finish 중 하나가 실패 (취소 밖)
        S->>R: cancel (최선 노력)
        S->>T: 메모리의 모든 조각을 처음부터
        T-->>S: Transcript (단계별)
    end
```

- **조각 나누기는 기기다.** 단계별과 같은 조각 경계다. 약한 조각(D-67)은 올리지 않고 트레이스(`weak_chunks`)는 기기가 남긴다.
- **조각은 하나씩 차례로 보낸다.** 녹음은 릴레이를 기다리지 않는다 — 조각은 작업 큐에 쌓이고 작업 하나가 순서대로 보낸다.
- **폴백:** 세션 열기·조각·`finish` 가운데 하나라도 `Timeout`·`Unavailable`·`Auth`·`InvalidOutput` 이면 릴레이 세션을 버리고(`cancel`) 그 발화의 모든 조각(이미 올린 것 포함)을 기기의 STT 체인으로 처음부터 전사한다. 조각에서 실패하면 녹음이 끝나기를 기다리지 않고 곧바로 단계별로 넘어가 남은 조각도 그쪽으로 보낸다. 폴백한 발화의 결과는 단계별 녹음과 같은 꼴이고, 치환·정리는 부르는 쪽이 지금처럼 한다(데스크톱은 그 프로필의 `stt.mode` 대로 원격·이 기기, Android 는 원격 STT 가 있으면 그것).
- **결과를 믿는 조건:** `finish` 결과의 조각 수가 올린 조각 수와 다르면 `InvalidOutput` 으로 보고 폴백한다.
- **LLM 만 실패한 것은 폴백이 아니다.** 릴레이가 STT 를 마쳤는데 LLM 이 모두 실패해 `raw` 로 끝난 결과(`status: Fallback`)는 정상 결과다(규칙 10). 릴레이 안에서 한 조각의 STT 체인이 모두 실패하면 릴레이가 발화 실패(`stt_failed`)를 돌려주고, 기기는 그것을 `Unavailable` 로 받아 단계별로 다시 한다.
- **`Cancelled` 는 폴백하지 않는다.** 취소 단축키든 구현이 스스로 낸 `Cancelled` 든 같다. 전사는 `Cancelled` 이고 릴레이 세션은 버린다.
- **맥락을 뺀 폴백:** `RecordingSession::abandon_integrated()` 를 부르면 릴레이 세션을 버리고(`cancel`) 그 발화를 단계별로 처음부터 한다. 결과는 `ContextRemoved`(`fallback_context_removed`)다. 세션을 연 뒤 사람이 묶음에 실린 선택 텍스트 맥락을 뺐을 때 데스크톱이 부른다(아래 「선택 텍스트 맥락」). 키를 뗀 뒤(`finish` 를 보낸 뒤)에는 듣지 않고, 이미 단계별로 넘어간 녹음과 단계별 녹음에서는 아무 일도 하지 않는다.
- **준비 운전 표시:** `RecordingSession::warming()` 이 `watch::Receiver<bool>` 을 준다(단계별 녹음은 `None`). 조각 답의 `warming` 을 따르고, 폴백·끝나면 거짓이다. 알약·Android 녹음 화면이 「모델 불러오는 중」을 보인다(작업 E·F).
- **결과:** `SessionOutput::pipeline` 이 `PipelineRun { relay, result }` 이고 `result` 는 `Integrated(PipelineOutcome)`·`Fallback(ErrorKind)`(처음 실패한 단계의 분류)·`ContextRemoved`·`Cancelled` 다. 릴레이가 처리했으면 `transcript` 는 릴레이의 조각 글을 기기의 조각 시각에 맞춰 채운 것이다(앞 조각 문맥도 기기에서 다시 잇는다). `transcript.vocabulary` 는 기기의 용어 목록(맥락 용어 → 사전 용어) 앞에서 마지막 조각이 실은 수만큼이다. `stt_tail_ms` 는 통합 처리에서 키를 뗀 뒤 릴레이 결과가 오기까지다(정리 시간을 포함한다).

### 트레이스

- 릴레이가 처리한 발화는 기기에서 다시 정리하지 않는다: `Trace::run_llm`·`run_llm_when_ready` 는 아무것도 하지 않고, `Trace::outcome` 은 릴레이의 `final_text` 를 입력한다(빈 글이면 `Empty`).
- 사전 치환은 결정적 단계라 기기가 같은 사전으로 다시 한다(`Trace::from_session`). 그 결과가 릴레이의 `replaced_text` 와 다르면 길이 둘만 담은 `warn` 한 줄을 남기고 기기의 치환 기록(`dictionary_hits_json`·`replaced_text`)을 쓴다 — 릴레이와 앱의 core 판이 어긋난 신호다.
- 기록 열: `llm_provider`·`llm_model`·`llm_ms`·토큰·`llm_skipped_reason`·`llm_attempts_json` 은 릴레이 트레이스에서 온다. 릴레이가 `raw` 로 끝냈는데(`status: Fallback`) `llm_skipped_reason` 을 비워 보내면 상태의 까닭(`fallback_<분류>`)으로 채운다. `stt_params_json` 에 `pipeline: { relay, outcome: ok | fallback_<분류> | fallback_context_removed | cancelled }` 를 두고, 릴레이가 처리했으면 그 안에 릴레이의 `stt_failed_attempts` 와 `prompt_version_id` 를 함께 둔다(기록 DB 스키마는 그대로, JSON 칸 안). `prompt_version_id` 열은 기기가 같은 묶음으로 조립한 프롬프트의 ID 다: 부르는 쪽이 `Trace::set_integrated_prompt(&talkloft_host::relay::device_cleaner(&bundle, source))` 를 부르면(데스크톱·ffi 는 둘을 묶은 host `record_integrated_prompt(trace, bundle, profile, prompts)` 를 부른다 — 출처는 단계별 정리와 같은 `talkloft_host::dictation::prompt_source`), 릴레이가 정리를 불렀을 때(무음·짧은 발화·정리 끔이 아닐 때 — 단계별 길과 같은 조건) 그 열과 `prompt_version` 행이 기기의 것이고, 릴레이의 ID 와 다르면 `warn` 한 줄(두 ID, 내용 없이)을 남긴다. 부르지 않으면 열이 빈다.
- 폴백한 발화는 단계별 기록 그대로이고 `stt_params_json.pipeline.outcome` 만 `fallback_<분류>` 다.

## 와이어 프로토콜

`talkloft-relay-proto`(`crates/relay-proto`, serde·serde_json 만)가 원본 타입이다. HTTPS 위의 JSON 이고(오디오는 바이트 본문), 세션은 요청 여러 개로 이루어진다 — 요청 하나의 본문을 스트리밍하지 않는다. 모든 요청이 `Authorization: Bearer <릴레이 토큰>` 을 싣는다(`/healthz` 만 빼고).

```mermaid
sequenceDiagram
    participant D as 기기 (core · RelayPipeline)
    participant R as 릴레이
    participant S as STT 업스트림
    participant L as LLM 업스트림
    D->>R: POST /v1/pipeline/sessions (OpenSession)
    R-->>L: 준비 운전(맨 앞이 키 없는 openai_compatible 일 때, D-54)
    R-->>D: 201 SessionOpened(session_id, warming)
    loop 조각마다 (말하는 동안)
        D->>R: POST /v1/pipeline/sessions/{id}/chunks/{n} (Opus 틀)
        R->>S: 전사(앞 조각 문맥, 체인·폴백)
        R-->>D: ChunkAck(transcribed, warming)
    end
    D->>R: POST /v1/pipeline/sessions/{id}/finish (FinishRequest)
    R->>R: 사전 치환 · 프롬프트 조립
    R->>L: 정리(체인, 예산, 출력 검사, 끝에 raw)
    R-->>D: PipelineOutcome
```

| 요청 | 본문 → 응답 | 비고 |
| --- | --- | --- |
| `POST /v1/pipeline/sessions` | `OpenSession { protocol, bundle: { schema, value }, utterance: { profile_id, app_id, language, started_at_ms } }` → 201 `SessionOpened { protocol, session_id, warming }` | 본문은 gzip 으로 보낼 수 있다. 푼 크기 상한 `MAX_OPEN_BODY_BYTES`(1 MiB). 살아 있는 업스트림이 없으면 503 `no_upstream` — 기기는 조각을 올리기 전에 폴백한다 |
| `POST …/{id}/chunks/{n}` | 바이트(`Content-Type: application/vnd.talkloft.opus-chunk`, `talkloft-opus` 의 틀, 헤더 `talkloft-relay-protocol: 1`) → `ChunkAck { protocol, transcribed, warming }` | `n` 은 올린 조각의 0부터 순번(약한 조각은 세지 않음). 전사를 기다리지 않고 답한다. 같은 `n` 을 다시 받으면 앞 답을 그대로 돌려준다. 본문 상한 `MAX_CHUNK_BODY_BYTES`(2 MiB) |
| `POST …/{id}/finish` | `FinishRequest { protocol, release_age_ms, chunks }` → `PipelineOutcome { protocol, raw_text, replaced_text, final_text, status: ok\|empty\|fallback, trace }` | `release_age_ms` 는 보낼 때까지 키를 뗀 뒤 흐른 시간이라, 릴레이는 받은 시각에서 이 값을 뺀 때부터 발화 예산을 잰다(두 시계를 맞추지 않는다). `chunks` 가 받은 수와 다르면 400 `bad_request` |
| `POST …/{id}/cancel` | `Empty { protocol }` → `Empty` | 최선 노력 |
| `GET /v1/info` | → `RelayInfo { protocol, relay_version, bundle_schema, upstreams: [{ id, role: stt\|llm, destination: own_server\|cloud{vendor}, host, retention: not_stored\|vendor_policy\|unknown, status: up\|down\|unchecked }] }` | 릴레이의 자기 신고. 키·주소의 userinfo·쿼리는 싣지 않는다. 전송 표시와 연결 확인이 쓴다 |
| `GET /healthz` | → `ok` | 인증 없음. 컨테이너 상태 확인용이고 앱은 부르지 않는다 |

- 프로토콜 판은 `PROTOCOL_VERSION`(1)이고 JSON 본문은 `protocol` 칸, 조각 요청은 `talkloft-relay-protocol` 헤더로 싣는다. JSON 타입은 모르는 칸을 거부한다(`deny_unknown_fields`).
- `trace` 의 칸: `chunks`(올린 순서, `{ upstream, model, stt_ms, vocabulary_sent, text }`), `stt_failed_attempts`·`llm_attempts`(`{ chunk?, upstream, outcome, elapsed_ms }`, `outcome` 은 `ok`·오류 분류 이름·`skipped_budget`·`skipped_down`), `llm_upstream`·`llm_model`·`llm_ms`·`llm_input_tokens`·`llm_output_tokens`, `llm_skipped_reason`(`short_utterance` 또는 `fallback_<분류>`), `prompt_version_id`.

### 오류

오류 응답은 모두 `ErrorResponse { protocol, error, message }` 다. `message` 는 영어 설명이고 요청의 내용을 싣지 않는다. 기기는 `ErrorCode::device_class` 로 core 분류에 옮기고, 어느 것이든(취소 밖) 그 발화를 단계별로 폴백한다.

| `error` | 상태 | 기기 분류 |
| --- | --- | --- |
| `protocol` | 400 | `Unavailable { detail: "protocol" }` |
| `schema` | 400 | `Unavailable { detail: "schema" }` — 묶음의 스키마 판이 릴레이가 아는 것보다 새롭다 |
| `unauthorized` | 401 | `Auth`(사용자 알림 한 번) |
| `not_found` | 404 | `Unavailable { detail: "session" }` — 지났거나 버린 세션 |
| `bad_request`·`too_large` | 400·413 | `Unavailable { detail: "bad_request" \| "too_large" }` — `talkloft-llm` 의 HTTP 분류와 같이 401·403 밖의 4xx 는 `Unavailable` 이다. `InvalidOutput` 은 기기가 읽지 못한 성공 본문(꼴이 틀림, 조각 수가 다름)에만 쓴다 |
| `no_upstream` | 503 | `Unavailable { detail: "no_upstream" }` |
| `stt_failed` | 502 | `Unavailable { detail: "stt_failed" }` — 한 조각의 STT 체인이 모두 실패 |
| `internal` | 500 | `Unavailable { detail: "internal" }` |
| `limit_exceeded` | 402 | `Unavailable { detail: "limit_exceeded" }` — 계정이 이번 달 한도를 다 썼다(D-99) |
| `rate_limited` | 429 | `Unavailable { detail: "rate_limited" }` — 분류만 있다. 지금 릴레이는 내지 않는다 |

`limit_exceeded` 의 응답은 머리말 `Talkloft-Limit`(`audio-month`·`tokens-month`)과 `Retry-After`(달이 바뀔 때까지의 초)를 단다. 본문에 칸을 더하지 않는다 — 기기는 모르는 칸이 든 응답을 통째로 읽지 못한다. 이 분류를 모르는 옛 앱은 HTTP 상태로 읽어 같은 폴백을 한다. 지금 앱은 머리말이 아는 값이면 core 의 `ProviderError::LimitExceeded` 로 옮긴다(아래 「한도를 넘었을 때 앱」). 분류(`kind`)와 기록의 값은 `Unavailable` 과 같다. 401·403 은 쓰지 않는다: 기기가 토큰이 거절된 것으로 알린다.

### 연결 URI

`talkloft-relay:<판>:<토큰>:<릴레이 주소>`(예: `talkloft-relay:1:AbCd…:https://relay.home.ts.net`). `ConnectUri::parse`·`to_uri` 가 읽고 쓴다. 토큰은 base64url 글자(`[A-Za-z0-9_-]`) 16~128자이고 `:` 가 없어, 주소를 맨 뒤에 두면 주소 안의 `:` 를 감싸지 않아도 된다. 판이 이 앱보다 새로우면 `NewerVersion` 이다. `https` 가 아닌 주소를 받아도 되는지는 URI 가 아니라 설정 검증이 본다(아래). [통합 서버](server.md)의 `device create` 가 공개 주소가 있으면 글자와 QR 로 한 번 보이고, Android 는 QR 로, 데스크톱은 글자 붙여넣기로 읽는다. 토큰은 `SecretStore` 의 `relay-<id>` 에 두고 설정에는 `keychain:relay-<id>` 참조만 둔다(규칙 5).

## 기기 쪽 설정

기기 설정 `pipeline`(기기 몫, 동기화하지 않음)과 프로필 `pipeline.mode`(프로필과 함께 동기화)다. 타입은 `talkloft-config` 의 `pipeline` 모듈이다.

```yaml
pipeline:
  mode: integrated           # steps(기본, 단계별) | integrated(통합 처리). 프로필 pipeline.mode 가 덮어씀
  relay: home                # 통합 처리에 쓸 릴레이 ID. 기기 mode 가 integrated 면 필수
  relays:
    home:
      base_url: https://relay.home.ts.net   # http 는 루프백·사설망 IP 만
      token: keychain:relay-home            # 필수. keychain: 참조만
      # timeout_ms: 10000                   # 선택. 세션 열기·조각. 생략하면 10초
      # finish_timeout_ms: 30000            # 선택. finish. 생략하면 30초
      # opus_kbps: 24                       # 선택. 6~510. 생략하면 talkloft-opus 기본값 (작업 G 가 정함)
```

프로필에는 `pipeline.mode` 만 둔다.

```yaml
pipeline:
  mode: steps                # 생략하면 기기 pipeline.mode. 이 프로필은 늘 단계별로
```

- 검증(`validate.rs`): 기기 `mode: integrated` 인데 `relay` 가 없으면 오류(`pipeline.mode`), `relay` 가 `relays` 에 없으면 오류, `base_url` 은 `http(s)` 로 시작하고 호스트가 있어야 하며 userinfo 는 오류, `http` 는 `localhost`·`127.0.0.0/8`·`10.0.0.0/8`·`172.16.0.0/12`·`192.168.0.0/16`·Tailscale `100.64.0.0/10`·`::1`·`fc00::/7` 만(`relay_url_problem`, 화면도 같은 함수를 쓴다 — 이름 주소는 가리키는 IP 를 알 수 없어 `https` 여야 한다), `token` 은 `keychain:` 참조만(`env:` 는 오류, 평문은 참조 검사가 원래 글자를 싣지 않고 거부한다), `timeout_ms` 는 1~60000(이 기기 모델 STT 한 조각의 기본 시간 제한과 같다 — 열기·조각은 전사를 기다리지 않는다), `finish_timeout_ms` 는 1~120000(준비 운전 기다림까지 늘릴 수 있게 하되 멈춘 릴레이 뒤 폴백을 2분 넘게 기다리지 않게, 판단값), `opus_kbps` 는 6~510.
- 고르기(`PipelineConfig::mode_for`·`integrated_relay`): 방식은 프로필 `pipeline.mode`, 없으면 기기 `pipeline.mode` 다. 방식이 `integrated` 이고 기기 `pipeline.relay` 가 가리키는 릴레이가 있을 때만 통합 처리이고, 아니면 단계별이다. 그래서 기기 방식이 `steps` 여도 `relay` 를 둔 기기는 `integrated` 프로필을 통합 처리로 한다.
- 동기화로 온 `integrated` 프로필이 릴레이 없는 기기에 와도 오류가 아니고 보류하지 않는다 — 그 기기에서는 단계별이다. 앱은 그 프로필 값을 바꾸지 않는다(「앱이 사용자 모르게 값을 바꾸지 않는다」). 프로필 화면이 「이 기기에 릴레이가 없어 단계별로 처리한다」를 보인다(작업 E).
- 선택 텍스트 명령 방식(D-66)은 프로필이 `integrated` 여도 단계별이다. 받아쓰기 방식의 선택 텍스트 맥락(D-20)은 묶음에 실려 간다.
- 기본값은 데스크톱·Android 모두 `steps` 다. Android 는 첫 실행의 「릴레이 연결(QR)」 뒤 같은 화면의 「통합 처리 사용」을 사람이 확인해야 `integrated` 를 쓴다(규칙 6, D-75). 앱이 스스로 `integrated` 로 바꾸지 않는다.
- 게이트웨이는 새 키 없이 `openai_compatible` 제공자(`base_url` = 릴레이 주소 + `/v1`, `api_key: keychain:relay-<id>`)로 붙인다.

## 기기 쪽 구현

```mermaid
flowchart LR
    flow["받아쓰기 흐름<br/>(데스크톱 dictation · Android ffi, 작업 E·F)"]
    host["talkloft_host::relay<br/>묶음 · 고르기 · 토큰 · 전송 표시 · 연결 확인"]
    llm["talkloft_llm::RelayPipeline<br/>HTTP · gzip · Opus · 오류 분류"]
    core["core RecordingSession::start_integrated<br/>시간 제한 · 폴백 · Trace"]
    relay["talkloft-relay"]
    flow -- "integrated_pipeline(profile, selected, meta)" --> host
    host -- "IntegratedPipeline" --> core
    core -- "PipelineProvider" --> llm
    llm -- "와이어 프로토콜" --> relay
    flow -- "set_integrated_prompt(device_cleaner)" --> core
```

### `RelayPipeline`(`talkloft-llm`)

- `RelayPipeline::new(id, base_url, token, opus_kbps)` 가 core 의 `PipelineProvider` 다. 다른 제공자와 같은 HTTP 규칙이다: 리다이렉트를 따라가지 않음(3xx 는 `Unavailable`), 연결 3초, 성공 본문 1 MiB, 토큰 헤더 민감 표시. 시간 제한과 폴백은 core 가 한다.
- **프록시는 다른 제공자와 다르다([D-96](../../adr/d-96-relay-proxy-bypass.md)).** `RelayPipeline` 과 `relay_info` 는 릴레이 주소의 스킴이 `http` 이거나 호스트가 루프백(`localhost`, 루프백 IP)이면 프록시를 쓰지 않고 바로 붙는다(`http::relay_skips_proxy`, `ClientBuilder::no_proxy` 가 환경 변수 프록시와 macOS 시스템 프록시를 함께 끈다). `http` 릴레이 주소는 설정 검증이 루프백·사설망 주소에만 받으므로(`relay_url_problem`) 평문 요청은 늘 이 기기나 사설망으로 간다. 막지 않으면 reqwest 가 평문 요청을 환경 변수 프록시(`HTTP_PROXY`·`ALL_PROXY`)로, `talkloft-engine` 이 reqwest 의 `system-proxy` 를 켜는 데스크톱 앱·CLI 빌드에서는 macOS 의 웹 프록시(HTTP, 시스템 설정의 우회 목록을 보지 않음)로도 보내, 프록시가 토큰과 오디오·받아쓴 글·설정 묶음을 평문으로 본다. 그 밖의 `https` 는 지금처럼 환경 변수 프록시(`HTTPS_PROXY`·`ALL_PROXY`, 예외는 `NO_PROXY`)와 데스크톱 앱·CLI 빌드의 macOS 보안 웹 프록시(HTTPS)를 따른다. 동기화의 `HttpTransport` 와 같은 규칙이다([동기화](sync.md) 「HTTP 와 인증」의 「프록시」). 릴레이 게이트웨이를 `openai_compatible` 제공자로 쓰는 요청은 그 제공자의 규칙을 따른다: 키 참조가 릴레이 토큰(`keychain:relay-<id>`)이면 주소가 루프백이거나, `http` 이고 호스트가 루프백·사설망 IP 일 때 프록시를 쓰지 않는다([D-97](../../adr/d-97-gateway-provider-proxy.md), [제공자 인터페이스](providers.md) 「LLM 제공자」). 제공자 주소는 릴레이 주소와 달리 설정 검증이 사설망으로 막지 않으므로 `http` 전부가 아니라 사설망만 뺀다. 설정 화면의 원격 STT 연결 확인(`SttCheckRequest`)도 같은 판정과 생성 경로를 쓴다.
- 세션 열기 본문은 gzip JSON(`Content-Encoding: gzip`)이다. 조각은 `talkloft_opus::encode`(블로킹 스레드)로 `opus_kbps`(없으면 `Kbps::DEFAULT`) 틀을 만들어 순번 `n`(성공한 조각마다 하나 오름)으로 보낸다. 같은 순번을 다시 보내는 재시도는 하지 않는다 — 실패하면 core 가 그 발화를 단계별로 한다.
- 오류 응답은 본문을 16 KiB 까지만 읽어 `ErrorResponse.error` 의 `device_class` 로 옮긴다(위 「오류」 표). 설명(`message`)은 쓰지 않는다. 401 은 본문과 상관없이 `Auth`, 읽지 못한 오류 본문은 HTTP 상태 표(`http.rs`), 읽지 못한 성공 본문은 `InvalidOutput`(`malformed response`), 답의 `protocol` 이 다르면 `Unavailable { detail: "protocol" }`, 주소에 쓸 수 없는 세션 ID 는 `InvalidOutput`(`bad session id`)다.
- 토큰이 없으면(읽지 못함) 보내지 않고 `Auth`(`missing relay token`)다. `cancel` 은 요청 하나를 띄우고 기다리지 않는다(`finish` 결과를 받은 뒤에는 보내지 않는다).
- `finish` 의 `PipelineOutcome.status: fallback` 은 `llm_skipped_reason`(`fallback_<분류>`)을 core `FallbackReason` 으로 되읽는다. 모르는 값은 `Failed(Unavailable)` 로 읽고, 기록의 `llm_skipped_reason` 은 받은 글자 그대로다.
- `relay_info(base_url, token)`: 연결 확인. `GET /v1/info` 한 번, 시간 제한 10초(`RELAY_CHECK_TIMEOUT`). 실패는 `RelayCheckError::code()`(`invalid_address`·`missing_token`·`unauthorized`·`connect`·`timeout`·`status`·`protocol`·`malformed`)로 나뉜다.
- host·화면이 relay-proto 를 따로 의존하지 않게 `talkloft_llm::relay_proto` 로 다시 내보낸다(host 의 의존은 그대로).

### host(`talkloft_host::relay`)

| 자리 | 하는 일 |
| --- | --- |
| `bundle(config, profile, selected_text)` | 그 발화의 묶음: 프로필(없으면 `{"id": ""}`), 기기가 치환에 쓰는 사전 그대로(`ConfigSet::dictionary`), 프롬프트 사용자 층, `stt.use_vocabulary`, `llm.budget_ms`, 선택 텍스트 맥락은 그 프로필 `context.selected_text` 가 켜져 있고 빈 글이 아닐 때만 |
| `device_cleaner(bundle, source)` | 기기가 같은 묶음으로 만든 정리기(릴레이 세션과 같은 재료·같은 순서). 통합 처리 발화의 기록 프롬프트(`Trace::set_integrated_prompt`) |
| `record_integrated_prompt(trace, bundle, profile, prompts)` | 위 둘을 묶은 것: 프롬프트 출처(`dictation::prompt_source`, 프로필 없으면 기본값)로 기기 정리기를 만들어 트레이스에 둔다. 데스크톱 받아쓰기와 ffi 가 같이 쓴다 |
| `Assembly::integrated_relay(profile)` | 고르기(`PipelineConfig::integrated_relay`): 통합 처리면 릴레이 ID |
| `Assembly::integrated_pipeline(profile, selected, meta)` | 통합 처리면 `IntegratedStart { pipeline: IntegratedPipeline, bundle }`, 아니면 `None`. 시작 값은 묶음·프로필 ID(빈 ID 는 싣지 않음)·앱 ID·STT 언어(`stt_settings` 와 같은 값)·시작 시각, 시간 제한은 `pipeline.relays.<id>` 의 값. 선택 텍스트 명령 방식에는 부르지 않는다 |
| `Assembly::relay_pipeline(id)` | 토큰을 그때 읽어 만든다. 읽지 못하면 토큰 없이 만들고 `warn` 한 줄 — 세션 열기가 `Auth` 로 실패해 그 발화는 단계별이다(원격 제공자의 키 없음과 같다) |
| `Assembly::pipeline_disclosure(profile, info)` | 전송 표시 `PipelineDisclosure { relay, relay_host, sends { audio, dictionary, style_and_instructions, selected_text }, upstreams? }`. 업스트림은 `/v1/info` 를 받았을 때만, `cloud_vendors()` 가 클라우드 회사 이름 |
| `check(config, secrets, id)`·`Assembly::check_relay(id)` | 연결 확인. 그 릴레이의 토큰만 읽는다(구성을 만들지 않으므로 다른 제공자 키를 읽지 않는다). 실패는 `RelayCheckFailure::code()`(`unknown_relay`·`missing_token`·`token_other_server`·`token_unreadable`·`secret_name_reserved`·위 `RelayCheckError` 의 것) |
| `connect(target, id, uri)`·`connect_token(target, id, base_url, token)`·`disconnect(target, id)` | 연결·끊기(데스크톱 화면과 Android ffi 가 같은 흐름, 아래 「연결과 끊기」). `target` 은 `RelaySettings`(저장된 설정 읽기·쓰기 경로·보안 저장소) — ffi 는 `Host`, 데스크톱은 앱의 쓰기 경로(단축키·STT 뒤처리)다. 거절은 `RelayLinkError::code()`(`relay_id`·`relay_uri_*`·`invalid`)와 `key_path()` |
| `synced_relays(target)`·`disconnect_synced(target)` | 값이 동기화 기기 토큰과 같은 릴레이를 고르고 끊는다 |
| `release_preview(target)` | 끊지 않고, 함께 끊길 릴레이와 키를 잃을 제공자를 알려 준다 |
| `sync_relay_in_use(secrets, set, server_url, token)` | 「동기화 서버의 릴레이를 쓰는 중」의 판정. `pipeline.relay` 의 주소가 동기화 서버와 같은 origin 이고, 그 토큰 참조가 그 주소로 동기화 토큰과 같은 값을 줄 때만 참(D-93 결정 4) |
| `relay_disclosure(config, id, profile, info)` | 방식 고르기 없이 릴레이 `id` 로 보낼 때의 전송 표시(「릴레이」 화면이 통합 처리를 켜기 전에도 보인다). `pipeline_disclosure` 가 고른 뒤 이것을 부른다 |
| `gateway_users(config, id)` | 이 릴레이 토큰(`keychain:relay-<id>`)을 키로 쓰는 STT·LLM 제공자. 끊으면 키가 없어진다 |
| `reads_this_bundle(info)` | 릴레이의 `bundle_schema` 가 이 앱의 `BUNDLE_SCHEMA` 이상인가. 아니면 모든 통합 처리 발화가 400 `schema` 로 단계별이 된다 |

릴레이 연결은 녹음마다 만든다(토큰 읽기 한 번, HTTP 클라이언트 하나). 원격 STT·LLM 처럼 구성을 만들 때 미리 만들려면 `Assembly` 에 칸을 더해야 해 첫 판은 이렇게 둔다.

### 연결과 끊기

`talkloft_host::relay::connect`·`disconnect` 가 데스크톱 「릴레이」 화면과 Android ffi(`connect_relay`·`disconnect_relay`)의 같은 흐름이다(작업 E 가 ffi 에서 옮겼다).

- **연결:** `connect` 는 URI 를 읽어(`ConnectUri::parse`) `connect_token(target, id, 주소, 토큰)` 을 부른다. 동기화 기기 토큰으로 잇는 길([D-91](../../adr/d-91-unified-server-admin-console.md) 「앱의 연결」)도 같은 함수다. 차례는 ID 꼴(config `relay_id_problem`) → 주소(`relay_url_problem`, 설정 검증과 같은 함수) → 빈 토큰 거절 → 설정 한 쓰기(`Change::Batch`, 토큰을 넣는 때는 아래 「순서」): 새 릴레이면 `pipeline.relays.<id>`(`base_url`, `token: keychain:relay-<id>`), 같은 ID 면 `base_url`·`token` 칸만(다른 칸은 그대로), 그리고 `pipeline.relay: <id>`. 앞에서 막히면 토큰도 넣지 않는다. `pipeline.mode` 는 바꾸지 않는다(규칙 6). 결과는 `Connected { reconnected, replaced, keys_removed, written }` 이고 `replaced` 는 `pipeline.relay` 가 가리키던 다른 릴레이다(쓰는 릴레이가 바뀐다, 앞 릴레이의 설정·토큰은 남는다).
- **토큰은 받은 서버로만 간다(연결하는 쓰기):** 같은 쓰기가, `keychain:relay-<id>` 를 `api_key` 로 쓰면서 실제 주소(생략하면 그 종류의 기본 주소)의 origin 이 새 주소와 다른 제공자의 `api_key` 를 지우고 `keys_removed`(`(stt|llm, 제공자 ID)`)로 알린다. origin 은 스킴·호스트·포트다(대소문자, 호스트 끝의 점, 기본 포트를 정규화). 읽지 못하는 주소는 다른 서버다. origin 을 읽지 못하는 릴레이 주소는 연결을 거절한다(`invalid`). 그 제공자가 `api_key` 가 필수인 `deepgram`·`elevenlabs` 면 아무것도 바꾸지 않고 `KeyRequired`(`relay_key_required`)로 거절한다.
- **받은 서버에 묶기([D-93](../../adr/d-93-bind-relay-token-to-server.md)):** 연결할 때 보안 저장소의 `relay_origin.<id>` 에 `{"v":1,"origin":[스킴,호스트,포트],"token_sha256":…}` 를 둔다. 토큰 항목 `relay-<id>` 의 꼴은 그대로다. 기록·지문·주소는 로그·설정·내보내기·동기화에 싣지 않는다.
- **꺼내기:** `Secrets::resolve(참조, 보낼 주소)` 하나이고 주소 없이 푸는 공개 함수는 없다. 생략한 주소는 요청이 실제로 가는 기본 주소다. 기록은 참조의 이름으로 찾아, 다른 릴레이 칸이나 제공자가 같은 이름을 써도 걸린다. 지문이 맞고 origin 이 다르거나 주소를 읽지 못하면 `SecretError::OtherServer`(「키 없음」이 아니다), 기록을 읽지 못하면(저장소 오류, 모르는 판·꼴) `SecretError::Store`(「읽지 못함」), 기록이 없거나 지문이 다르면 앞 판이나 「API 키」 화면이 넣은 옛 토큰으로 보고 지금처럼 준다. 통합 처리는 토큰이 없을 때처럼 단계별로 간다. 화면의 키 상태는 참조마다 한 줄이고(저장소는 참조마다 한 번 읽고 주소만 제공자마다 견준다), 다른 서버를 가리키는 제공자가 하나라도 있으면 그 상태와 그 제공자를 낸다. 릴레이 토큰이나 기록을 읽지 못한 것은 화면이 「다시 연결」로 알린다(`token_unreadable`). 토큰 이름의 접두어 `relay-` 는 대소문자를 가리지 않고 본다.
- **앱이 쓰는 이름은 키가 아니다([D-94](../../adr/d-94-reserved-secret-names.md)):** `talkloft-sync-` 와 `relay_origin.` 으로 시작하는 이름(대소문자 무시)은 `resolve` 가 저장소를 읽기 전에, `set_api_key`·`delete_api_key` 가 넣고 지우기 전에 `SecretError::Reserved`(`secret_name_reserved`, 「키 없음」이 아니다)로 거절한다. 그런 참조가 든 설정은 읽고 가져온다. 동기화와 연결 기록은 저장소를 바로 써서 걸리지 않는다.
- **순서:** 늘 앞 토큰 지우기 → 설정 쓰기 → 적용 확인(`outcome.applied`) → 기록 → 새 토큰 넣기다. 설정을 쓰지 못해 앞 토큰으로 되돌릴 때 앞 기록이 그대로 맞고, 중간에 멈춰도 기록 없는 새 토큰이 남지 않는다. 앱은 릴레이 토큰을 발화마다 새로 읽으므로, 실행 중 구성이 새 주소를 쓰기 전에 넣으면 새 토큰이 옛 주소로 간다. 같은 서버에 다시 연결할 때도 그 사이의 발화는 토큰이 없다. 키를 남긴 제공자가 있으면 토큰을 넣은 뒤 설정을 한 번 더 써서 앱이 구성을 다시 만들게 한다.
- **실패:** 설정을 쓰지 못하면 `relay-<id>` 를 앞 토큰으로 되돌린다. 되돌리지 못하면(앞 토큰을 읽지 못한 때 포함) `Restore` 다. 앞 토큰을 읽지 못해도 연결은 이어 간다 — 다시 연결이 망가진 항목을 고치는 길이다. 설정을 쓴 뒤의 실패 둘은(기록을 두지 못한 것은 뒤의 것이다) 토큰 없이 남고 `keys_removed` 를 싣는다: 앱이 적용하지 못하면 `NotApplied`(`relay_not_applied`, 설정의 오류를 고친 뒤 다시 연결), 토큰을 넣지 못하면 `TokenNotStored`(다시 연결).
- **끊기:** 설정에 있는 릴레이면 ID 꼴을 보지 않는다(키 경로를 점 경로로 다시 읽지 않고 칸으로 만든다). 한 쓰기에서, 그 릴레이가 `pipeline.relay` 면 `pipeline.mode` 를 `steps` 로(통합 처리였으면)·`pipeline.relay` 를 지우고, `pipeline.relays.<id>` 를 지운다. 순서는 토큰 지우기 → 설정 쓰기 → 기록 지우기다. 토큰은 그 쓰기보다 먼저 지우고, 쓰지 못하면 되돌린다(기록은 남아 있어 그대로 맞는다). 기록만 지우지 못하면 경고만 남긴다. 토큰을 먼저 지우는 까닭: 뒤에 지우다 실패하면 다시 끊을 때 사본을 찾지 못한다. 없는 릴레이여도 토큰은 지운다. 게이트웨이로 쓰는 제공자(`api_key: keychain:relay-<id>`)는 지우지 않는다 — 키 없음이 되고 화면이 끊기 전에 알린다(`gateway_users`).
- **동기화를 끊을 때:** `synced_relays` 는 `relay-<id>` 의 값이 동기화 기기 토큰과 같은 릴레이다. 기기 토큰이 없으면(연결하지 않음) 비어 있고, 토큰을 읽지 못하면 오류다 — 「같은 릴레이 없음」으로 보면 사본이 남는다. `disconnect_synced` 는 그것들을 위 「연결 해제」로 지운다. 동기화를 끊기 **전에** 부른다(끊고 나면 견줄 토큰이 없다). 설정에서 사라진 사본도 지운다(D-93): 제공자와 다른 릴레이 칸이 가리키는 `relay-<id>` 와 기본 ID `home` 가운데 `pipeline.relays` 에 없는 것을 동기화 토큰과 견주어, 같으면 설정은 쓰지 않고 토큰과 기록만 지운다. 이것들은 `synced_relays` 에도 `disconnect_synced` 의 끊은 릴레이에도 넣지 않는다(화면에 보일 릴레이가 아니다). 대신 결과에 지웠는지(`removed_copies`, 앱이 키를 다시 읽는다)를 싣는다. 결과의 `keyless_providers` 는 끊은 릴레이의 `relay-<id>` 나 지운 사본을 키로 쓰던 제공자이고 화면이 「키는 지워졌어요」로 알린다. 일부만 끊고 실패한 결과(`ReleaseFailed`)에도 끊은 릴레이의 제공자를 싣는다. 읽거나 지우지 못하면 경고만 남기고 끊기를 막지 않는다.
- **꼴 밖 ID 가 다른 길로 들어올 때:** 설정 검증은 꼴 밖 ID(`Home`·`my.relay`)를 **경고**로만 낸다 — 규칙 전에 저장된 ID 가 있는 설정 DB 를 시작할 때 읽지 못하게 만들지 않는다. 대신 host 쓰기 경로(`settings::write`)가 바꾸기 전에 없던 꼴 밖 ID 를 오류(`pipeline.relays.<id>`)로 거절한다: YAML 가져오기·`talkloft settings set`·화면 쓰기 모두 같은 길이다. 이미 있던 ID 는 그대로 읽고, 그 릴레이의 다른 칸이나 다른 설정을 바꾸는 쓰기도 지난다. 되돌리기(`Undo`)는 전에 있던 값으로 돌아가는 것이라 막지 않는다. 백업 YAML 을 새 기기로 가져올 때 이것에 걸리면 가져오기 전체가 거절되므로, 가져오기 미리보기(설정 창 「가져오기·내보내기」, `talkloft settings import` 의 `--yes` 없는 미리보기)가 쓰기 전에 같은 검사를 돌려 그 키(`pipeline.relays.<id>`)와 할 일(파일에서 ID 를 영문 소문자·숫자·`-`·`_` 꼴로 바꿔 다시 가져오기)을 알린다. 설정 창은 칸 거절 코드 `new_relay_id` 로 한·영 문장을 고른다. `pipeline` 은 기기 설정(`config` 문서)이라 동기화로는 오지 않는다([동기화](sync.md) 「몫」).
- **부작용 둘(화면이 알린다):** ① 연결은 `pipeline.relay` 를 쓰므로 자기 방식이 `integrated` 인 프로필(동기화로 온 것 포함)은 연결하는 즉시 릴레이로 간다 — 기기 `pipeline.mode` 가 `steps` 여도 그렇다. ② 다른 릴레이를 연결하면 쓰는 릴레이가 바뀐다.

### 데스크톱 화면(작업 E)

설정 창 내비 「관리」 묶음의 「릴레이」(동기화 다음, 폼 640px, 경로 `/relay`). 앱 쪽은 `apps/desktop/src-tauri/src/relay.rs`(명령 `relay_screen`·`relay_connect`·`relay_check`·`relay_disconnect`), 화면은 `ui/src/settings/Relay.tsx`·`relayLogic.ts`, 문구는 `i18n/{ko,en}/settings/relay.ts` 다.

- 전송 표시는 현재형이다(「말한 오디오, 사전과 말투·지시문이 릴레이(host)로 전송돼요」).
- 화면은 릴레이 하나를 다룬다: `pipeline.relay`(있는 릴레이일 때), 없으면 `pipeline.relays` 의 첫 것. 연결하는 ID 는 그 릴레이의 ID, 없으면 `home` 이다(URI 에는 ID 가 없다). 그래서 데스크톱에서 다른 링크를 붙이면 새 릴레이가 늘지 않고 그 릴레이의 주소·토큰이 바뀐다(부작용 ②를 「다른 링크로 다시 연결」 카드가 알린다).
- **연결 전:** 「릴레이에 연결」 카드 — 연결 링크(`talkloft-relay:`) 붙여넣기(비밀 칸, 연결하면 비운다). 거절은 칸 거절 코드(D-70): `relay_uri_scheme`·`relay_uri_version`·`relay_uri_newer`·`relay_uri_token`·`relay_uri_address`·`relay_address`(`http` 인데 루프백·사설망이 아님)·`relay_id`. 카드 아래에 부작용 ①(「동기화로 받은 통합 처리 프로필은 연결하는 즉시 릴레이를 쓴다」)을 적는다. 주소 + 토큰을 따로 넣는 칸은 첫 판에 두지 않았다(링크 하나로 충분하고 `device create` 는 공개 주소가 있으면 링크를 보인다).
- **연결 뒤:** 주소와 「연결 확인」(누를 때, 그리고 화면을 연 때 한 번 — D-74 「업스트림 상태(그 화면을 연 때의 `/v1/info` 한 번)」, 규칙 11). 실패는 `RelayCheckFailure::code` 로 문구를 고르고(`token_other_server`·`token_unreadable` 은 「다시 연결」, D-93. `secret_name_reserved` 는 「다른 이름」, D-94), 묶음을 읽지 못하는 릴레이(`reads_this_bundle` 거짓)면 「릴레이 이미지를 올린다」 경고. 「통합 처리 사용」 스위치(`pipeline.mode`, 칸 쓰기 `set_integrated` — 켜기는 쓰는 릴레이가 없으면 `no_relay`, 끄기는 키를 지운다)와 자기 방식이 통합 처리인 프로필 목록(부작용 ①). 전송 표시(`relay_disclosure` 를 기기 설정으로: 나가는 것과 릴레이 호스트, 연결 확인 뒤면 자체 서버 수·클라우드 회사 이름·업스트림 줄과 「릴레이의 자기 신고」). 「다른 링크로 다시 연결」. 「연결 해제」(화면 안 확인 한 번).
- **해제 안내(D-74 「대가」 기기 목록 둘):** 「연결 해제」 카드에 「릴레이를 해제하면 이 기기의 토큰을 지운다」, 「서버의 토큰은 남는다 — 잃은 기기는 서버 운영자가 관리자 콘솔이나 `talkloft-server device revoke <계정 ID> <기기 ID>` 로 해제한다」([통합 서버](server.md) 「명령」), 동기화에 연결했으면 「동기화 화면의 기기 목록에서도 해제한다」를 적는다. 동기화와 같은 기기 토큰을 쓰는 릴레이면 그 둘 대신 「서버에서 기기를 해제하면 동기화와 릴레이가 함께 끊긴다」를 적는다. 그런 릴레이가 연결 확인에서 토큰을 거절하면 「새 연결 링크」가 아니라 「서버 운영자에게 릴레이가 켜져 있는지 묻거나, 동기화를 끊고 다시 연결하세요」를 보인다. 「동기화」 화면의 기기 목록에도 같은 내용과 「따로 띄운 릴레이는 그 서버에서도 해제한다」를 적는다. 게이트웨이로 쓰는 제공자가 있으면 「끊으면 키가 없어진다」.
- **동기화 서버의 릴레이([D-91](../../adr/d-91-unified-server-admin-console.md) 「앱의 연결」):** 명령은 `sync.rs` 의 `sync_relay_offer`·`sync_use_relay`·`sync_shared_relays`·`sync_relay_in_use` 이고 흐름은 `relay.rs` 에 있다. 동기화 연결 흐름의 몫 고르기 단계와 「릴레이」 화면의 「동기화 서버의 릴레이 사용」 단추만 서버에 묻는다(규칙 11). 단추는 동기화에 연결했고 그 릴레이를 쓰는 중(`sync_relay_in_use`)이 아닐 때 보인다. 토큰이나 기록을 읽지 못할 때도 보인다. 보일지 정하는 데에는 네트워크를 쓰지 않는다. 제안에는 동기화로 받은 「통합 처리」 프로필이 연결하자마자 릴레이를 쓴다는 문장을 함께 둔다(연결 흐름). 둘 다 전송 표시를 보이고, 사람이 「다음」이나 「사용」을 눌러야 잇는다(규칙 6). ID 는 링크 연결과 같다. 연결 흐름은 묻는 중임을 보이고, 릴레이 없음 밖의 실패면 「릴레이」 화면에서 다시 할 수 있다고 알린다(「다음」은 막지 않는다). 잇지 못해도 동기화 연결은 남는다. 그 자리에 있던 릴레이의 주소 origin 이 다르거나 이 기기 토큰이 아닌 토큰이 있었으면, 성공이든 설정을 바꾼 실패든 「옛 릴레이 운영자에게 기기 해제를 부탁한다」를 보인다.
- **동기화 끊기:** `sync_disconnect` 는 `disconnect_synced` 를 먼저 부른다. 확인 창은 함께 끊기는 릴레이의 목록과 키를 잃을 제공자(이나 읽지 못한 까닭)가 올 때까지 「연결 해제」를 잠그고 그것을 알린다. 릴레이를 끊지 못하면 동기화를 둔 채 까닭과 「동기화만 연결 해제」를 보인다(그러면 릴레이 토큰이 이 기기에 남을 수 있다). 릴레이를 끊은 뒤 동기화 끊기가 실패하면 이미 끊은 릴레이를 함께 알린다. 막힌 때와 실패한 때에도 이미 키를 잃은 제공자를 알린다.
- **연결 실패 가운데 셋**은 문구와 할 일이 다르다: `KeyRequired`(그 제공자의 키를 바꾼다), `NotApplied`(설정 오류를 고치고 다시 연결한다, host 가 준 까닭을 함께 보인다), `TokenNotStored`(다시 연결한다). 뒤의 둘은 설정이 이미 바뀐 뒤라 화면을 다시 읽는다. 키를 지운 제공자(`keys_removed`)는 성공이든 실패든 알린다.
- **릴레이 주소 쓰기:** 이미 다른 주소가 있으면 누른 뒤 「지금 주소(X)를 릴레이 게이트웨이(Y)로 바꾸고 키도 바꿔요. 앞 주소는 되돌릴 수 없어요」를 보이고 한 번 더 받는다(주소가 없거나 이미 게이트웨이면 바로 쓴다). `llm.providers.local` 이 `openai_compatible` 이 아니면(가져온 `anthropic` 등) 주소·키만이 아니라 제공자를 게이트웨이로 통째로 쓴다. 기본 설정 「음성 인식」 탭의 「내 서버」 칸과 「정리」 탭의 자체 서버 칸에 둔다([설정](config.md) 「설정 화면: 음성 인식(STT) 방식」·「정리 방식(LLM)」).
- **프로필 「처리 방식」:** 프로필 「받아쓰기」 탭 맨 위(「기본 설정 사용」·단계별·통합 처리, [설정](config.md) 「설정 화면: 프로필」).
- 시험(`relay/tests.rs`): 루프백 임의 포트에 띄운 실제 릴레이 라우터(`talkloft-relay` 의 시험용 토큰 표, wiremock 업스트림)로 연결 → 화면 값 → 연결 확인(업스트림 둘, 묶음 읽음) → 틀린 토큰으로 다시 연결 → `unauthorized` → 끊기 → `unknown_relay`. 그 밖에 링크 거절 코드, 통합 처리 켜기·끄기와 끊기의 `steps`, 프로필 처리 방식과 「단계별로 처리」 표시, 「릴레이 주소 사용」 두 칸.

### 데스크톱 받아쓰기(작업 E 음성)

`apps/desktop/src-tauri/src/dictation/` 가 ffi 와 같은 host 함수로 통합 처리 길을 잇는다.

- **고르기:** 받아쓰기 방식(명령 방식 아님)이고 `LlmSource::integrated`(기본은 `Assembly::integrated_pipeline`)가 값을 주면 `start_integrated` 로 연다. 만들지 못하면 `warn` 한 줄 뒤 단계별이다. `retry_last` 도 같은 고르기로 남은 녹음에 새 세션을 연다(맥락 없음). 미리보기 패널의 음성 수정(D-92)은 패널의 글을 바꾸는 작업이라 단계별이다.
- **기기 STT 가 없어도 녹음한다.** 통합 처리면 이 기기 STT 체인을 만들지 못해도(모델 없음) 빈 체인으로 녹음한다 — 폴백할 곳이 없어 그 발화는 실패한다(ffi 와 같다).
- **준비 운전:** 통합 처리면 기기는 `warm` 을 부르지 않는다(릴레이가 세션을 열 때 한다).
- **정리와 기록:** 릴레이가 처리한 발화는 기기에서 정리하지 않고 바로 입력한다. 기록 전에 `record_integrated_prompt` 를 부른다(묶음은 실제로 실은 것).
- **폴백:** core 가 한다. 기기 쪽은 글을 한 번만 넣는다(core 가 결과 하나를 낸다). `fallback_<분류>` 면 알림 `Notice::RelayFallback { reason, inserted }` — 들어갔으면 「릴레이에 닿지 않아 이 기기에서 처리했어요」(경고 색), 받아쓰지 못했으면 「… 이 기기에서 처리했지만 받아쓰지 못했어요」(오류 색). 다른 알림(클립보드에만 등)이 있으면 그것이 먼저다. 맥락을 빼서 넘어간 것과 취소는 알리지 않는다. 계정의 한도 때문이면 이 알림 대신 「한도를 넘었을 때 앱」의 것이다. 사유 문구는 `RelayFallbackReason`(`timeout`·`unavailable`·`auth`·`invalid_output`)마다 ko/en.
- **알약:** 녹음 중 `warming` 이면 조각 줄이 「모델 불러오는 중」(`PillState::Recording.warming`), 키를 뗀 뒤는 「릴레이에서 처리 중」·준비 운전 중이면 「모델 불러오는 중」(`PillStage::Relay { loading_model }`, 진행선 1단계). 폴백하면 기기 정리 단계(2단계)로 잇는다([플로팅 UI](floating-ui.md) 「상태와 화면」).

#### 선택 텍스트 맥락

단계별에서는 선택 텍스트가 정리 때(키를 뗀 뒤) 나가므로 녹음 중 `Backspace` 로 뺄 수 있다. 통합 처리는 묶음을 세션을 열 때 한 번 싣고 그 뒤 고칠 길이 없다. 그래서:

- **세션 열기를 선택이 정해질 때까지 미룬다.** 앱 쪽 래퍼(`RelayOpen`)가 `open` 에서 녹음 시작의 읽기(접근성은 즉시)와 복사 키 대체(`SELECTION_WAIT` 1초까지)를 기다린 뒤 그때의 맥락으로 묶음을 다시 만들어 싣는다. 미루는 동안 조각은 core 녹음 세션이 메모리에 쌓아 두었다가 열린 뒤 차례로 올린다.
- **열린 뒤 `Backspace` 로 빼면** 그 발화의 릴레이 세션을 버리고 단계별로 처음부터 한다(`abandon_integrated`, `fallback_context_removed`) — 결과에서 맥락이 빠진다. 「맥락을 실었다」와 「뺐다」는 `SelectionSlot` 의 같은 잠금 안에서 정해져 엇갈리지 않는다.
- **대가:** `Backspace` 전에 선택 텍스트가 이미 사용자의 릴레이로 갔다. 릴레이는 내용을 디스크·로그에 남기지 않고(「신뢰 경계」) 버린 세션은 메모리에서 지운다. 알약의 첫 공유 안내(D-20)는 통합 처리면 「선택 텍스트를 받아쓰는 동안 릴레이(<ID>)에 보내요 · Backspace 로 결과에서 빼기」다(`PillSelection.relay`, 단계별은 「정리할 때 …에 보내요」).
- `fallback_context_removed` 는 `stt_params_json` 안 값이라 기록 동기화(D-71 작업 D)에 그 JSON 칸째 실린다(종단간 암호화, 내용 없음). 그 값을 읽어 갈래를 나누는 코드는 없다.

### Android ffi(작업 F)

- `DictationSession` 은 시작할 때 `Assembly::integrated_pipeline` 이 있으면 `start_integrated` 로 연다(폴백 체인은 원격 STT, 없으면 빈 체인). 그래서 통합 처리 릴레이만 있는 기기도 받아쓰기를 시작하고(`no_stt` 아님), 릴레이에 닿지 않으면 그 발화는 `fallback_no_provider` 로 실패한다. 결과 `relayOutcome` 이 `stt_params_json.pipeline.outcome` 과 같은 값이다. 기록 전에 `Trace::set_integrated_prompt(&device_cleaner(..))` 를 부른다.
- 연결은 `connect_relay(id, uri)`(위 「연결과 끊기」의 host 흐름. 토큰은 `SecretStore` 의 `relay-<id>`, 설정에는 참조와 `pipeline.relay`, `pipeline.mode` 는 그대로), 끊기는 `disconnect_relay`, 연결 확인은 `check_relay`, 전송 표시는 `pipeline_disclosure`. 자세한 것은 [Android FFI](ffi.md) 「릴레이」.

### CLI

- `talkloft relay check <id> [--json] [--data-dir]`: 설정 DB 를 읽기 전용으로 읽고 그 릴레이에 `/v1/info` 를 한 번 묻는다. 사람용은 릴레이 판·프로토콜·묶음 스키마와 업스트림마다 역할·호스트·`own_server`/클라우드 회사·`retention`·상태, 묶음을 읽지 못하는 릴레이면 경고 한 줄. `--json` 은 `{ relay, ok, reads_bundle?, info?, error? { code, message } }` 이다. 실패하면 종료 코드 1.
- `talkloft eval --pipeline <id>`: 모든 발화를 그 릴레이로 앱과 같은 통합 처리(`RecordingSession::start_integrated`, host 의 묶음·시간 제한·토큰)로 돌린다. 프로필의 `pipeline.mode` 와 상관없이 그 릴레이다. STT 캐시를 읽지도 쓰지도 않고, 릴레이가 실패한 발화는 앱처럼 기기 단계별로 처음부터 한다(이 기기 STT 모델은 그때 처음 올린다). 기록(`items.jsonl`)의 `run.pipeline` 이 `{ relay, outcome: ok | fallback_<분류> | cancelled, prompt_version_id, device_prompt_version_id }`(`prompt_version_id` 는 릴레이가 돌려준 판, `device_prompt_version_id` 는 기기가 같은 설정으로 조립한 판으로 앱 기록 열과 같은 출처다. 둘이 다르면 판이 어긋난 것이다), `run.stt.provider` 가 `relay:<id>`, `run.llm` 은 릴레이 트레이스에서 옮긴다(출력 검사 보고서는 와이어에 없어 `guard` 가 비고, 판정은 `outcome`·`reason` 으로 본다). 실행 정보(`--json` 출력의 `pipeline.relay`. 캐시를 쓰지 않으므로 `pipeline.cache` 는 비어 있다)와 `summary.md` 의 「통합 처리」 줄에 릴레이 ID 가 남는다. `--llm`·출력 검사 기준 덮어쓰기·`--audio-codec opus:…` 와는 함께 쓰지 않는다(릴레이가 자기 체인·앱 기본 기준·자기 Opus 업로드로 처리한다).

### 동등 시험

`crates/host/tests/relay_parity.rs` 가 D-72 「결과가 같은지」의 결정적 단계 꼴로 본다. 같은 가짜 업스트림(wiremock: STT 는 합성 시험 픽스처 `eval/fixtures/synthetic-manifest.yaml`(매니페스트 형식, [D-83](../../adr/d-83-private-eval-manifest.md))의 `verbatim`, LLM 은 `expected`, 세 발화에 하나는 정답을 네 번 되풀이해 출력 검사에 걸리게, 시험 사전에 픽스처 몇 발화에 걸리는 치환 `Next.js`→`NextJS`·`pnpm`→`PNPM` 을 더해 치환 단계도 견주게)을 (1) 기기 단계별(데스크톱 받아쓰기와 같은 STT 체인 → 치환 → `Cleaner::new` 정리)과 (2) 루프백 임의 포트에 띄운 실제 릴레이(통합 서버, 임시 데이터 폴더)를 거친 통합 처리(host 의 `integrated_pipeline`)로 돌려 **최종 글·`prompt_version_id`(릴레이가 돌려준 것과 기기가 기록에 쓰는 것)·출력 검사 판정**과 업스트림이 받은 STT 요청 칸(오디오 밖)·LLM 요청 본문이 같은지 본다. 조각은 하나(VAD 없음)다. 매니페스트 50발화에서 통과 32·걸림 14·정리 안 함 4(짧은 발화)였고(2026-11-26), 치환이 LLM 요청에 걸린 발화는 4개였다(2026-11-28). 실패 메시지에는 발화 ID 와 칸 이름만 싣는다.

## 릴레이 서버

라이브러리 `talkloft-relay`(`apps/relay`, axum)다. 실행 파일·주소·역할·배포는 [통합 서버](server.md)가 원본이다. talkloft 크레이트는 `core`·`llm`·`config`·`relay-proto`·`opus` 만 쓰고 store·sync·host·runtime·engine·platform 을 모른다(`scripts/check-forbidden-deps.sh`. store 는 core 가 기록 타입 때문에 끌어오므로 「직접 의존하지 않는다」만 본다). 통합 처리는 앱과 같은 core 코드다: `StreamingTranscriber`(앞 조각 문맥, 실패한 칸 건너뛰기, 앞 문맥 되풀이 지우기) → `Replacer` → `clean_when_ready`(짧은 발화·정리 끔 건너뛰기, 준비 운전 기다림, 칸마다 출력 검사, 끝에 `raw`). 업스트림 제공자는 앱과 같은 `talkloft_llm::remote_stt_from_config`·`provider_from_config` 로 만든다.

```mermaid
flowchart LR
    dev["기기"] -- "Bearer 토큰" --> auth["인증<br/>(본문 읽기 전)"]
    auth --> pipe["통합 처리 세션<br/>메모리 · 60초"]
    auth --> gw["게이트웨이<br/>/v1/audio · /v1/chat · /v1/models"]
    auth --> info["/v1/info"]
    pipe --> ups["업스트림 묶음<br/>relay.yaml"]
    gw --> ups
    health["상태 확인<br/>30초 · 꺼짐 15초"] --> ups
    auth -.-> db[("server.db<br/>기기 토큰 SHA-256")]
```

### 실행과 관리 명령

[통합 서버](server.md) 「실행」·「명령」이 원본이다. `relay.yaml` 은 데이터 폴더의 `relay/relay.yaml` 이고, `SIGHUP` 이면 다시 읽는다. 읽지 못하면 앞 업스트림을 그대로 쓰고, 이미 열린 세션은 연 때의 묶음을 끝까지 쓴다.

### 토큰 저장소

릴레이는 토큰 저장소를 갖지 않는다. 토큰을 「계정 ID·기기 ID」로 바꾸는 trait `TokenAuth` 를 받고, 통합 서버가 계정 DB 로 구현한다([통합 서버](server.md) 「기기의 종류와 릴레이」). 모르는 토큰은 401 이고, 조회 자체가 실패하면 500 이다.

### 설정 파일 `relay.yaml`

원본 예시는 `apps/server/relay.example.yaml` 이다(릴레이 시험 `the_example_file_parses` 가 읽는다 — 여기에 YAML 을 옮겨 적지 않는다). STT·LLM 순서 목록 하나씩이고 위에서부터 시도한다. 항목 하나는 `id`·`type`·`base_url`·`model` 에 선택으로 `api_key`·`timeout_ms`·`allow_cloud` 등을 둔다.

- 항목은 앱의 `SttProviderConfig`·`LlmProviderConfig` 그대로에 `id`·`allow_cloud` 를 더한 것이다. `api_key` 는 릴레이 몫으로 떼어 `env:<변수>`·`file:<경로>` 만 받는다(`keychain:` 은 「릴레이에는 보안 저장소가 없다」, 평문은 값을 되읊지 않고 거절). 키는 설정을 읽을 때 읽고, 하나라도 읽지 못하면 그 파일을 적용하지 않는다(서버는 뜬다, [통합 서버](server.md) 「실행」).
- 거절하는 것: 모르는 키(오타), `transcribe_cpp`(릴레이는 모델을 돌리지 않는다), 같은 `id` 두 번(STT·LLM 사이에도), `id: raw`, `openai_compatible` 의 `base_url`·STT `model` 없음, 주소의 userinfo·쿼리, `timeout_ms: 0`. 파일이 없거나 비었거나 업스트림이 하나도 없는 것은 거절하지 않는 빈 설정이다 — `/v1/info` 는 빈 목록이고 세션 열기는 503 `no_upstream` 이다. 진단에는 자리(`llm[1].api_key`)와 까닭만 싣는다.
- **클라우드 판정:** 종류가 `anthropic`·`deepgram`·`elevenlabs` 이거나 주소의 호스트가 루프백·사설망 IP(기기 쪽 `relay_url_problem` 과 같은 범위, `localhost` 포함)가 아니면 클라우드이고 `allow_cloud: true` 가 있어야 적용한다. **이름 주소(`http://ollama:11434`, `*.ts.net`)는 가리키는 IP 를 알 수 없어 클라우드로 본다** — 같은 망의 서버면 사설망 IP 를 쓴다(아래 「확인할 것」).
- 시간 제한: STT 칸은 `timeout_ms`, 없으면 10초(앱의 원격 STT 기본값). LLM 칸은 `timeout_ms`, 없으면 2초(앱의 `llm.timeout_ms` 기본값). 발화 예산은 묶음의 `llm.budget_ms` 다.

### 업스트림 상태 확인

| 자리 | 값 |
| --- | --- |
| 대상 | 클라우드가 아닌 업스트림(`/v1/info` 의 `own_server`). 클라우드는 확인하지 않는다(`unchecked`) |
| 확인 | `GET {base_url}/models`, 시간 제한 5초, 리다이렉트 따라가지 않음, 본문 읽지 않음. 응답이 오면(404 포함) `up`, 연결 실패·시간 초과·5xx 면 `down` |
| 간격 | `up`(또는 아직 모름)이면 30초, `down` 이면 15초 |
| 첫 확인 전 | `unchecked` — 건너뛰지 않는다 |
| 로그 | 상태가 바뀔 때만 한 줄(`talkloft_relay::health`, 업스트림 ID·상태) |

세션을 열 때의 상태로 그 세션의 체인을 만든다: `down` 인 칸은 체인에서 빼고 시도 목록에 `skipped_down`(STT 는 조각마다, LLM 은 정리한 때 한 번, 설정 순서 자리에)으로 남긴다. 살아 있는 STT 업스트림이 없으면, 또는 정리하는 프로필(`llm.enabled`)인데 LLM 업스트림을 두었고 모두 `down` 이면 세션 열기가 503 `no_upstream` 이다 — 기기는 조각을 올리기 전에 폴백한다. LLM 업스트림을 하나도 두지 않은 릴레이는 STT·치환만 하고 `raw`(`fallback_no_provider`)로 끝낸다.

### 통합 처리 세션

| 자리 | 값 |
| --- | --- |
| 세션 ID | ULID 26자. 그 세션을 연 계정 ID·기기 ID 만 닿는다 — 다른 기기에는 없는 세션처럼 404 |
| 묶음 | `ConfigBundle.schema` 가 [`BUNDLE_SCHEMA`](설정 DB 스키마 판, 지금 3)보다 크면 400 `schema`, 0 이면 400. 값은 아래 「설정 묶음의 꼴」 |
| 조각 | `talkloft_opus::decode` 로 메모리에서 푼다. 조각 하나에 30초(`MAX_CHUNK_AUDIO_MS`, 기기 조각 상한 12초에 여유)를 넘는 오디오는 413 — 2 MiB 본문 상한만으로는 낮은 비트율에서 수십 분을 풀 수 있다. 푼 PCM 은 전사 큐로 가고 디스크에 쓰지 않는다 |
| 순번 | `n` 이 받은 수보다 작으면 그때의 답을 그대로, 같으면 새 조각, 크면 400 `bad_request` |
| `ChunkAck` | `transcribed` 는 전사를 마친 조각 수(STT 칸이 성공할 때 센다), `warming` 은 이 세션이 기다릴 준비 운전이 아직 돌고 있는가 |
| `finish` | `chunks` 가 받은 수와 다르면 400. 예산은 받은 시각에서 `release_age_ms` 를 뺀 때부터. 한 조각이라도 STT 체인이 모두 실패하면 502 `stt_failed`. 결과를 내면 세션을 지운다 |
| 상한 | 동시에 열린 세션은 기기(계정 ID·기기 ID)마다 4개(`MAX_SESSIONS_PER_DEVICE`)·릴레이 전체 32개(`MAX_SESSIONS`), 넘으면 세션 열기가 429 `too_large`. 세션 하나는 조각 600개(`MAX_CHUNKS_PER_SESSION`)·오디오 총 10분(`MAX_SESSION_AUDIO_MS`), 넘는 조각은 413 `too_large` 이고 받지 않은 것으로 친다(그 뒤 `finish` 는 받은 수로). 아래 「상한의 근거」 |
| 버림 | `finish`·`cancel`, 또는 마지막 요청 뒤 60초(`SESSION_IDLE_SECS`, 5초마다 찾는다). 버리면 세션 취소 토큰을 켜 전사·정리도 멈춘다 |
| 준비 운전 | 세션을 열 때, 정리하는 프로필이고 살아 있는 첫 LLM 칸이 키 없는 `openai_compatible` 이면 그 업스트림에 `warm_up` 을 보낸다(같은 업스트림에 겹쳐 보내지 않음, 시간 제한 없음, 세션이 끝나도 끝까지 둠). 정리는 그것이 끝나기를 기다린다(D-60) |

#### 상한의 근거

모두 판단값이다. 와이어에 「바쁨」 분류가 없어 세션 수 상한도 `too_large` 로 답하고 상태만 429 로 둔다 — 기기는 `error` 로 분류하므로(`Unavailable { detail: "too_large" }`) 어느 쪽이든 그 발화를 단계별로 폴백한다.

| 상한 | 값 | 근거 |
| --- | --- | --- |
| 기기마다 동시 세션 | 4 | 기기는 발화 하나씩 처리하지만 앞 발화의 `finish` 와 다음 녹음, 다시 처리·플레이그라운드 녹음 입력이 겹칠 수 있다. 기기 하나가 세션을 수백 개 열어 메모리를 채우지 못하게 한다(리뷰 지적: 한 토큰으로 열기 500번이 모두 201) |
| 전체 동시 세션 | 32(`TALKLOFT_RELAY_MAX_SESSIONS`) | 세션 하나는 전사 큐에 쌓인 조각 PCM 을 쥔다. 오디오 상한 10분이면 f32 PCM 약 38 MB 라 32개면 가장 나쁜 경우 약 1.2 GB 다. 사람 몇이 쓰는 자기 서버에 넉넉하다 |
| 세션의 오디오 총길이 | 10분 | 받아쓰기 한 발화로 넉넉하다. 기기도 그 발화의 조각 PCM 을 세션 동안 메모리에 둔다(1분에 약 3.8 MB) |
| 세션의 조각 수 | 600 | VAD 는 쉼에서 자르므로 조각이 1초 안팎으로 짧을 수 있다. 10분을 1초 조각으로 채워도 넘지 않는 수다 |

`PipelineOutcome` 은 `status: empty`(받아쓴 글이 비었다), `fallback`(LLM 칸이 모두 실패해 `raw`, `llm_skipped_reason: fallback_<분류>`), 나머지는 `ok`(정책으로 건너뛰었으면 `llm_skipped_reason: short_utterance`·`disabled`)다. 트레이스의 조각 `vocabulary_sent` 는 그 조각을 받아 적은 칸에 실제로 실은 용어 수다.

### 설정 묶음의 꼴

`ConfigBundle.value` 는 `talkloft_config::bundle::Bundle` 이다(기기와 릴레이가 같은 타입·같은 검증 `Bundle::from_json` 을 쓴다. 릴레이의 `talkloft_relay::bundle` 은 와이어 `ConfigBundle` 과 옮기는 `WireBundle` 만 둔다). 기기는 `talkloft_host::relay::bundle` 로 만든다(아래 「기기 쪽 구현」). 모르는 칸은 거부하므로 칸을 더하면 `schema` 를 올린다.

| 칸 | 타입 | 뜻 |
| --- | --- | --- |
| `profile` | `talkloft-config` `Profile` | 그 발화의 프로필(말투·지시문·`skip_llm_max_words`·`llm.enabled`). 프로필이 없으면 `{"id": ""}`. 프로필의 `llm.chain` 같은 제공자 이름은 쓰지 않는다 |
| `dictionary` | `Dictionary` | 그 프로필의 언어 고르기로 합친 사전(사용자 사전 위에 팩 사전, D-76 「팩 항목과 사용자 항목 합치기」). 치환·STT 용어·프롬프트 용어 |
| `language` | `talkloft-config` `packs::LanguageLayer` | 그 발화의 언어 층(주 언어 팩 + 고른 혼용 칸, 3판). 정리 프롬프트의 언어 자리(`Cleaner::with_language`), 치환의 붙는 꼴 방식(`Replacer::with_suffixes`), 트레이스의 팩 판(`stt_params_json.language_pack`). 층을 통째로 실어 릴레이에 없는 팩(가져온 팩)도 같게 정리한다. 2판 묶음에는 없어 내장 기본 층으로 읽는다 |
| `prompts` | `{ rules, styles, examples }` | 프롬프트 사용자 층(`rules.md`·`styles.yaml`·`examples.yaml`). 생략하면 빈 값 |
| `stt.use_vocabulary` | `bool` | 기기 `stt.use_vocabulary`. 켜져 있으면 사전 용어를 STT 에 싣는다(업스트림이 받으면) |
| `llm.budget_ms` | `u32` | 기기 `llm.budget_ms`. 1~120000 |
| `selected_text` | `string?` | 받아쓰기 방식의 선택 텍스트 맥락(D-20). 맥락 용어도 릴레이가 core `selection::context_terms` 로 뽑는다 |

STT 언어는 `OpenSession.utterance.language` 다(기기가 그 프로필의 언어 고르기로 정한 값, `Assembly::stt_settings`). 묶음 스키마 3판(D-76 작업 B)이 `language` 칸을 더하고 `dictionary` 를 합친 사전으로 바꿨다 — 2판 릴레이는 3판 묶음을 400 `schema` 로 거절해 발화마다 단계별로 폴백하고(받아쓰기는 되지만 통합 처리가 아니다, 열기 왕복 하나가 는다), **그래서 앱과 릴레이를 함께 올린다**(`talkloft relay check` 가 묶음을 읽지 못하는 릴레이를 경고한다), 3판 릴레이는 2판 묶음(D-76 B 전 기기)을 내장 기본 층으로 읽는다(그때 기기의 정리 프롬프트가 그 층이었다). 기기의 `device_cleaner` 와 릴레이 세션이 같은 층으로 조립해 판 ID 가 같고, 동등 시험(`crates/host/tests/relay_parity.rs`)은 한 프로필(`messenger`)을 기본과 다른 층(혼용 칸 없음)으로 두고 견준다. 묶음 스키마 판(`BUNDLE_SCHEMA`)은 설정 DB 판을 옮겨 적은 상수이고(config 는 store 를 모른다), 릴레이와 host 의 시험(`the_bundle_schema_is_the_settings_db_schema`)이 둘이 같은지 본다.

### 게이트웨이

인증된 OpenAI 호환 주소다. 앱의 `openai_compatible` 제공자(`base_url` = 릴레이 주소 + `/v1`, `api_key: keychain:relay-<id>`)가 그대로 붙는다(시험 `the_app_provider_works_against_the_gateway`).

| 주소 | 받는 것 → 답 |
| --- | --- |
| `POST /v1/audio/transcriptions` | multipart `file`(16 kHz 모노 16비트 WAV, 앱이 보내는 꼴만), `language`, `prompt`(앞 조각 문맥으로 넘긴다 — 앱이 용어와 문맥을 이미 한 글로 묶었다). 다른 칸(`model` 등)은 버린다 → `{"text"}`. 본문 8 MiB |
| `POST /v1/chat/completions` | `messages`(system·developer 는 이어 붙여 system, user·assistant), `temperature`, `max_tokens`·`max_completion_tokens`(없으면 1024) → OpenAI 꼴 답 하나(`finish_reason: stop`, `usage`). 출력 검사는 하지 않는다(앱이 한다). 빈 응답은 다음 칸으로. 본문 1 MiB |
| `GET /v1/models` | 이름 하나 `relay`. 요청의 `model` 은 보지 않는다 — 어느 모델을 쓸지는 `relay.yaml` 이 정한다 |

꺼진 칸은 건너뛰고 칸마다 그 칸의 시간 제한이다. 살아 있는 칸이 없으면 503 `no_upstream`, 모두 실패하면 전사는 502 `stt_failed`, 정리는 500 `internal` — 앱은 5xx 를 `Unavailable` 로 받아 자기 체인의 다음 칸으로 간다.

### 사용량 재기

릴레이는 이용량과 원가를 trait `UsageSink`(`apps/relay/src/usage.rs`)로 넘기고 저장하지 않는다. 무엇을 세는지는 [통합 서버](server.md) 「사용량」이 원본이다.

- **원가:** 업스트림 제공자를 `MeteredStt`·`MeteredLlm` 으로 감싸 부를 때마다 하나 넘긴다. 체인 안쪽이라 출력 검사가 버린 답도 남는다. 끝을 알리지 않고 버려진 호출(시간 초과·취소)은 버려질 때(`Drop`) 넘긴다.
- **이용량:** 세션이 끝날 때 한 번 넘긴다(`Session::settle`). 게이트웨이는 답을 만들었을 때 넘긴다.
- 받아쓰기의 길에서 부르므로 `UsageSink` 는 디스크를 기다리지 않아야 한다.
- 와이어는 그대로다. 결과의 토큰 칸에 추정값을 넣지 않는다.

### 계정의 한도

한도의 뜻과 정하는 법은 [통합 서버](server.md) 「한도」가 원본이다. 릴레이는 숫자를 `UsageSink::allowance` 로 받고(세션을 열 때와 게이트웨이 요청마다) `apps/relay/src/limits.rs` 가 본다.

- **세션:** 열 때만 본다. 열린 세션은 도중에 한도에 닿아도 끝까지 한다. 정리하지 않는 발화는 토큰 한도를 보지 않는다.
- **게이트웨이:** 요청마다 본다. 전사는 본문을 읽기 전에 거절한다. 같은 기기의 요청을 30초 안에 받아들였거나 그 기기의 통합 처리가 30초 안에 끝났으면 이어지는 발화로 보고 한도를 넘어도 받되, 넘긴 양이 음성 10분, 토큰 5만에 이르면 그만둔다.
- **정리 요청의 크기:** 입력의 추정과 출력의 상한(`max_tokens`)을 더한 값이 남은 토큰과 5만을 넘으면 업스트림을 부르지 않는다. 답을 기다리는 요청의 몫도 센다. 그래서 요청 하나나 겹친 요청들이 한도를 크게 넘기지 못한다.
- **동시 처리:** 열린 세션과 게이트웨이 요청을 계정마다 센다. 넘으면 기기 상한과 같은 429 `too_large` 이고 머리말은 없다.

#### 한도를 넘었을 때 앱

통합 처리와 게이트웨이(릴레이 주소를 쓰는 음성 인식·정리 제공자)가 같다. `Trace::limit_hit` 가 통합 처리, 음성 인식, 정리 순서로 처음 만난 한도를 준다. 기록에는 남기지 않는다.

- **글이 들어갔으면** 한도가 풀릴 때까지 한 번만 알린다. 알린 때는 데이터 폴더의 `limit_notice.json`(host `limit_notice`)에 한도마다 둔다. 한도에 닿기 전에는 파일이 없다.
- **받아쓰지 못했거나 선택 텍스트를 다시 쓰지 못했으면** 늘 그 까닭을 말한다.
- 데스크톱은 `Notice::LimitExceeded { limit, outcome, resets_at }` 이고 풀리는 날은 알약의 힌트 줄이다. 클립보드에만 남긴 것 같은 다른 알림이 있으면 그것이 먼저다. Android 는 결과의 `relayLimit` 이고 알릴지는 Rust 가 정한다.
- 풀리는 때는 받은 때 + `Retry-After` 를 분에 맞춘 것이다. 날짜는 기기의 시간대로 보인다.
- 머리말이 없거나 모르는 한도면 다른 402 와 같다. 한도를 모르는 옛 서버(0.3.0 이하)에서는 달라지는 것이 없다.
- 미리보기 패널의 음성 수정과 플레이그라운드는 한도를 따로 말하지 않는다. LLM 에 닿지 않은 것으로 보인다.

### 본문 상한과 인증 순서

인증 미들웨어가 본문을 읽기 전에 토큰을 본다. 라우터 전체의 본문 상한은 16 KiB(`MAX_SMALL_BODY_BYTES`)이고, 큰 본문을 받는 인증된 주소에만 그 주소의 상한을 건다: 세션 열기 1 MiB(gzip 이면 푼 크기도 1 MiB, 압축 폭탄은 413), 조각 2 MiB, 게이트웨이 전사 8 MiB·정리 1 MiB. 그래서 토큰이 없거나 틀린 요청은 큰 본문을 읽히지 못한다(D-71 B 리뷰의 「인증 전 큰 본문」을 처음부터 막음). 모르는 주소는 본문을 읽지 않고 404 다.

### 로그

요청마다 한 줄(`talkloft_relay::request`): 방법, 경로 틀(`/v1/pipeline/sessions/{id}/chunks/{n}` — 주소 글자 대신), 상태, 요청·응답 크기, 계정·기기 ID, 세션 ID(릴레이가 매기는 꼴일 때만), 조각 순번·수, 결과를 낸 업스트림 ID, 오류 분류, 걸린 시간. 세션마다 열기·끝 두 줄(`talkloft_relay::session`: 세션 ID·계정·기기 ID·살아 있는 칸 수·`warming`·조각 수·상태·걸린 시간). 성공한 `/healthz` 는 남기지 않는다. 표준 출력으로 내고 터미널일 때만 색을 쓴다. 내용 디버그 모드는 없다. 오류 응답의 `message` 도 요청의 내용을 되읊지 않는다(serde 문구 대신 종류와 자리만).

카나리아 시험(`apps/server/tests/relay_log.rs`)이 사전 용어·치환 규칙·지시문·공통 지침·선택 텍스트·받아쓴 글·정리 결과·게이트웨이 본문에 카나리아를 실어 끝까지 돌리고, 모든 수준의 로그·오류 응답 본문·`usage` 명령의 출력·데이터 폴더의 모든 파일·임시 폴더(`TMPDIR`)에 없는지 본다. 로그와 DB 파일에 토큰 글자가, 로그에 기기 이름이 없는지도 본다.

### 배포

이미지·compose·TLS 는 [통합 서버](server.md) 「배포」가 원본이다. D-74 「배포」의 「정적 링크 실행 파일」과 달리 glibc 동적 링크다 — musl 정적 링크는 빌드 대상·인증서 처리를 하나 더 두는 값이 있다.

### 확인할 것 (작업 C)

- 이름 주소 업스트림(compose 서비스 이름, `*.ts.net`)을 클라우드로 보는 것이 실제 배치에서 번거로운지. 번거로우면 「사람이 내 서버라고 적은 이름」(`own_server: true` 같은 키)을 새 결정으로 연다 — 지금 그 키를 두면 `allow_cloud` 의 뜻(사람이 고른 예외)이 흐려진다.
- **이름 주소를 클라우드로 보는 판단의 숨은 대가:** 클라우드 업스트림은 상태 확인을 받지 않는다(`unchecked`). 그래서 이름으로 적은 자체 서버(compose 서비스 이름, `*.ts.net`)는 **꺼져 있어도 체인에서 건너뛰지 않고**(조각마다 그 칸의 시간 제한을 다 쓰고 실패한 뒤 core 가 그 세션의 남은 조각에서 건너뛴다), **모두 꺼져도 세션 열기가 `no_upstream` 을 내지 않는다** — 기기는 조각을 다 올리고 `finish` 에서 `stt_failed` 를 받은 뒤에야 폴백해 꼬리 지연이 길다. `/v1/info` 에도 클라우드로 보여 전송 표시가 실제와 다르다. 지금 동작은 바꾸지 않는다(바꾸려면 새 결정). 피하려면 사설망 IP 로 적는다.
- 게이트웨이 전사가 받는 WAV 꼴이 앱의 것(16 kHz 모노 16비트)뿐이라, 다른 OpenAI 호환 클라이언트(44.1 kHz, mp3)는 400 이다. 필요가 보이면 리샘플링을 더한다.
