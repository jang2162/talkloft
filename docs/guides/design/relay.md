# 모델 릴레이와 통합 처리

- 관련 결정: [D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md)(이 문서의 원본 결정), [D-08](../../adr/d-08-provider-interface.md)(제공자 trait), [D-54](../../adr/d-54-llm-warm-up-at-recording-start.md)·[D-60](../../adr/d-60-cleanup-waits-for-the-warm-up.md)(준비 운전), [D-67](../../adr/d-67-drop-weak-chunks.md)(약한 조각), [D-71](../../adr/d-71-self-hosted-sync.md)(동기화와 신뢰 경계), [D-72](../../adr/d-72-android-ffi-boundary.md)(Android 세션 겉면), [D-73](../../adr/d-73-cloud-stt-and-shared-routing.md)(전송 표시의 값)
- 함께 읽을 것: [제공자 인터페이스](providers.md) 「체인과 폴백」, [설정](config.md) 「config.yaml」, [저장소와 크레이트 구조](workspace.md) 「2단계에서 더하는 크레이트」, [로그와 진단 정보](logging.md)
- 지금 코드에 있는 것(D-74 작업 A): core 의 `PipelineProvider`·`PipelineSession` 과 녹음 세션의 통합 처리 길·단계별 폴백, `talkloft-config` 의 `pipeline.*`·프로필 `pipeline.mode`·검증, `talkloft-relay-proto`(와이어 타입·연결 URI). Opus 틀은 `talkloft-opus`(작업 B)다. 릴레이 서버(`apps/relay`, 작업 C), 기기 쪽 HTTP 구현 `RelayPipeline`·host 의 설정 묶음과 고르기(작업 D), 화면(작업 E·F)은 아직 없다.

모델 릴레이(`talkloft-relay`)는 사용자가 띄우는 이 프로젝트의 서버로, GPU 가 없고 모델을 돌리지 않는다. 기기가 보낸 조각 오디오와 그 발화의 설정 묶음을 받아 STT → 사전 치환 → 정리를 core 코드 그대로 서버에서 하고(통합 처리), 인증된 OpenAI 호환 주소로 뒤의 추론 서버 묶음을 라우팅하며(게이트웨이), 업스트림이 살아 있는지 서버 쪽에서 본다. 기기는 녹음·조각 나누기·입력·기록을 그대로 하고, 릴레이가 실패하면 그 발화를 단계별로 처음부터 한다.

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
- **준비 운전 표시:** `RecordingSession::warming()` 이 `watch::Receiver<bool>` 을 준다(단계별 녹음은 `None`). 조각 답의 `warming` 을 따르고, 폴백·끝나면 거짓이다. 알약·Android 녹음 화면이 「모델을 올리는 중」을 보인다(작업 E·F).
- **결과:** `SessionOutput::pipeline` 이 `PipelineRun { relay, result }` 이고 `result` 는 `Integrated(PipelineOutcome)`·`Fallback(ErrorKind)`(처음 실패한 단계의 분류)·`Cancelled` 다. 릴레이가 처리했으면 `transcript` 는 릴레이의 조각 글을 기기의 조각 시각에 맞춰 채운 것이다(앞 조각 문맥도 기기에서 다시 잇는다). `transcript.vocabulary` 는 기기의 용어 목록(맥락 용어 → 사전 용어) 앞에서 마지막 조각이 실은 수만큼이다. `stt_tail_ms` 는 통합 처리에서 키를 뗀 뒤 릴레이 결과가 오기까지다(정리 시간을 포함한다).

### 트레이스

- 릴레이가 처리한 발화는 기기에서 다시 정리하지 않는다: `Trace::run_llm`·`run_llm_when_ready` 는 아무것도 하지 않고, `Trace::outcome` 은 릴레이의 `final_text` 를 입력한다(빈 글이면 `Empty`).
- 사전 치환은 결정적 단계라 기기가 같은 사전으로 다시 한다(`Trace::from_session`). 그 결과가 릴레이의 `replaced_text` 와 다르면 길이 둘만 담은 `warn` 한 줄을 남기고 기기의 치환 기록(`dictionary_hits_json`·`replaced_text`)을 쓴다 — 릴레이와 앱의 core 판이 어긋난 신호다.
- 기록 열: `llm_provider`·`llm_model`·`llm_ms`·토큰·`llm_skipped_reason`·`llm_attempts_json` 은 릴레이 트레이스에서 온다. 릴레이가 `raw` 로 끝냈는데(`status: Fallback`) `llm_skipped_reason` 을 비워 보내면 상태의 까닭(`fallback_<분류>`)으로 채운다. `stt_params_json` 에 `pipeline: { relay, outcome: ok | fallback_<분류> | cancelled }` 를 두고, 릴레이가 처리했으면 그 안에 릴레이의 `stt_failed_attempts` 와 `prompt_version_id` 를 함께 둔다(기록 DB 스키마는 그대로, JSON 칸 안). `prompt_version_id` 열은 기기가 같은 묶음으로 조립해 저장한 프롬프트의 ID 를 부르는 쪽(host, 작업 D)이 채우고, 릴레이의 ID 와 다르면 `warn` 한 줄(두 ID, 내용 없이)을 남긴다.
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

### 연결 URI

`talkloft-relay:<판>:<토큰>:<릴레이 주소>`(예: `talkloft-relay:1:AbCd…:https://relay.home.ts.net`). `ConnectUri::parse`·`to_uri` 가 읽고 쓴다. 토큰은 base64url 글자(`[A-Za-z0-9_-]`) 16~128자이고 `:` 가 없어, 주소를 맨 뒤에 두면 주소 안의 `:` 를 감싸지 않아도 된다. 판이 이 앱보다 새로우면 `NewerVersion` 이다. `https` 가 아닌 주소를 받아도 되는지는 URI 가 아니라 설정 검증이 본다(아래). `token create` 가 글자와 QR 로 한 번 보이고(작업 C), Android 는 QR 로, 데스크톱은 글자 붙여넣기로 읽는다. 토큰은 `SecretStore` 의 `relay-<id>` 에 두고 설정에는 `keychain:relay-<id>` 참조만 둔다(규칙 5).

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
- 기본값은 데스크톱·Android 모두 `steps` 다. Android 는 첫 실행의 「릴레이 연결(QR)」 뒤 같은 화면의 「통합 처리로 받아쓰기」를 사람이 확인해야 `integrated` 를 쓴다(규칙 6, D-75). 앱이 스스로 `integrated` 로 바꾸지 않는다.
- 게이트웨이는 새 키 없이 `openai_compatible` 제공자(`base_url` = 릴레이 주소 + `/v1`, `api_key: keychain:relay-<id>`)로 붙인다.

## 릴레이 서버 (작업 C)

서버 쪽은 작업 C 가 이 절을 채운다. D-74 가 정한 것: 실행 파일 `talkloft-relay`(axum), 토큰 SHA-256 만 두는 SQLite 파일, 관리 하위 명령(`token create --name`·`token list`·`token revoke`), 릴레이 설정 파일 `relay.yaml`(업스트림 STT·LLM 순서 목록, `talkloft-config` 의 제공자 타입, 키는 `env:`·`file:` 만, 사설망 밖·클라우드 종류는 `allow_cloud: true`), 30초마다 자체 서버 업스트림 상태 확인(꺼진 것은 15초마다 다시, 체인에서 `skipped_down`), 준비 운전, 게이트웨이 주소, `/v1/info`, 본문 없는 로그(시각·토큰 이름·세션 ID·조각 수·크기·업스트림 ID·오류 분류·걸린 시간). 받은 조각은 `talkloft_opus::decode(body, max_samples)` 로 풀고 `max_samples` 는 조각 길이 상한(`vad.max_chunk_ms` 에 여유)에서 정한다.
