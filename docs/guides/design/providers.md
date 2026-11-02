# 제공자 인터페이스 (D-08)

- 상태: 확정 (2026-10-09)
- 관련 결정: [D-08](../../adr/d-08-provider-interface.md), [D-30](../../adr/d-30-recording-pipeline.md), [D-28](../../adr/d-28-profiles-dictionary-stt-timeout.md), [D-29](../../adr/d-29-llm-params-guard.md), [D-04](../../adr/d-04-handy-reuse.md)

STT와 LLM은 각각 하나의 trait 뒤에 두고, 제공자는 "요청 한 건을 보내고 결과 한 건을 받는" 운반만 맡는다. VAD 조각 나누기(쉼·최대 길이)는 `talkloft-audio`가 하고, `AudioSource`가 녹음 하나를 순서 있는 조각 스트림으로 낸다(D-30). 앞 조각 문맥 넘기기, 프롬프트 조립, 폴백 순서는 제공자 밖의 core 오케스트레이터가 맡는다. 그래야 로컬 엔진과 원격 API(2단계)가 같은 파이프라인을 그대로 쓴다.

## 구성 요소

```mermaid
flowchart LR
    subgraph audio[audio 크레이트]
        src["AudioSource<br/>녹음 · VAD 조각 나누기"]
    end
    subgraph core[core 크레이트]
        session["RecordingSession<br/>조각 받기"]
        st["StreamingTranscriber<br/>조각 큐 · 문맥 이어 붙이기"]
        sttc["SttChain<br/>제공자 순서·타임아웃"]
        dict["Replacer<br/>사전 치환"]
        clean["Cleaner<br/>프롬프트 조립·출력 검사"]
        llmc["LlmChain<br/>제공자 순서·타임아웃"]
        store["HistoryStore<br/>SQLite"]
    end
    subgraph prov[제공자 구현]
        tcpp["TranscribeCppStt<br/>engine_supervisor 경유"]
        oai["OpenAiCompatibleLlm<br/>OpenAI·Gemini·Ollama·llama.cpp"]
        ant["AnthropicLlm"]
    end
    src --> session --> st --> sttc --> tcpp
    st --> dict --> clean --> llmc
    llmc --> oai
    llmc --> ant
    clean --> store
```

| 구성 요소 | 책임 | 하지 않는 일 |
| --- | --- | --- |
| `SttProvider` | PCM 조각 하나를 텍스트로 | 조각 나누기, 문맥 관리, 재시도 |
| `LlmProvider` | 메시지 목록을 보내고 응답 텍스트 하나를 받음 | 프롬프트 조립, 출력 검사, 재시도 |
| `StreamingTranscriber` | VAD 조각을 순서대로 STT에 넣고, 앞 조각 텍스트를 다음 요청의 `prompt`로 넘김. 조각 텍스트는 앞뒤 공백을 떼고 빈 것은 빼고 공백 하나로 잇는다. `context_prompt`는 지금까지 이은 전체다(길이 제한 없음, 첫 조각은 없음) | 제공자 선택 |
| `SttChain`, `LlmChain` | 설정의 제공자 순서대로 시도, 타임아웃과 오류 분류, 폴백 | 요청 내용 변경 |
| `Cleaner` | 프로필·사전·few-shot으로 LLM 요청 조립, 출력 검사(D-12) | 네트워크 호출 |

## STT 제공자

```rust
#[async_trait]
pub trait SttProvider: Send + Sync {
    fn id(&self) -> &str;
    fn capabilities(&self) -> SttCapabilities;
    async fn transcribe(&self, req: SttRequest, cancel: CancelToken) -> Result<SttResult, ProviderError>;
}

pub struct SttRequest {
    pub pcm: Arc<[f32]>,            // 16 kHz mono
    pub language: Option<String>,   // "ko" 고정 또는 None(자동 감지)
    pub vocabulary: Vec<String>,    // 우선순위 순 용어 목록
    pub context_prompt: Option<Sensitive<String>>, // 앞 조각까지의 전사 텍스트
}

pub struct SttResult {
    pub text: Sensitive<String>,
    pub language: Option<String>,
    pub elapsed: Duration,
    pub model: String,              // 기록용. 카탈로그 모델이면 카탈로그 id
    pub revision: Option<String>,   // 모델 파일의 고정 리비전
    pub quant: Option<String>,      // 양자화, 소문자(q8_0)
    pub sha256_prefix: Option<String>, // 검증한 모델 파일 sha256 앞 12자(소문자)
    pub device: Option<String>,     // 실제로 처리한 장치 "gpu" | "cpu"
    pub vocabulary_echo_removed: bool, // 받아쓴 용어 목록 덤프를 text 에서 지웠는가(D-43)
}

pub struct SttCapabilities {
    pub vocabulary: bool,           // transcribe-cpp VOCABULARY. Whisper는 거짓(D-39)
    pub context_prompt: bool,       // transcribe-cpp CONTEXT_PROMPT
    pub audio_leaves_device: bool,  // 설정 화면의 전송 표시용
}
```

- MVP 구현은 `TranscribeCppStt` 하나다. Handy에서 가져온 `engine_supervisor`의 `transcribe(pcm, RunOptions)`를 블로킹 스레드에서 호출하고, `SttRequest`를 `RunOptions`의 `language`, `vocabulary`, `prompt`로 옮긴다.
- 언어는 모델이 알린 표기로 옮긴다. transcribe.cpp는 요청의 언어를 모델이 알린 언어 목록과 글자 그대로 맞춰 보고, 없으면 전사를 거부한다(`unsupported language`). nemotron-3.5-asr-streaming처럼 `ko-KR`로 알리는 모델에 `ko`를 그대로 보내면 모든 조각이 실패한다. 그래서 목록에 그대로 없으면 주 언어(`-`·`_` 앞)가 같은 첫 항목으로 바꿔 넘긴다. 그런 항목도 없으면 받은 값을 그대로 넘겨 엔진이 거부하게 한다 — 그 언어를 받지 않는 모델을 자동 감지로 돌리지 않는다. 트레이스·결과의 언어는 요청의 값(`ko`)이다.
- 받아쓴 내용·프롬프트·응답 필드는 `Sensitive<String>`이다(D-24). 제공자 구현만 `expose()`로 꺼낸다.
- 기능이 없는 모델이면 해당 필드를 버린다(예: 문맥 프롬프트를 받지 않는 모델). 버리는 것은 `SttChain`이 제공자마다 하고(조각마다 `debug` 한 줄), 제공자 구현은 받은 필드를 그대로 쓴다. 모델이 영구히 받지 않는 필드는 `TranscribeCppStt`가 모델을 올릴 때 `info`로 한 번 남긴다(D-42). 체인이 걸렀어야 할 필드가 엔진까지 오면 `warn`이다. 체인 결과(`SttOutput::Provider`)에는 그 제공자에게 실제로 실은 용어 목록이 함께 온다(트레이스용).
- Whisper 계열(transcribe.cpp 계열 이름 `whisper`)은 엔진이 용어를 받는다고 해도 `TranscribeCppStt`가 `vocabulary`를 거짓으로 알린다. transcribe.cpp가 용어를 ` Glossary: …`로 앞 문맥 자리에 넣어 Whisper가 그 낱말을 받아쓰거나 한국어 발화를 다른 언어로 내기 때문이다(D-39). 문맥 프롬프트는 넘긴다. 다른 계열은 엔진이 알린 그대로다.
- Qwen3-ASR 계열(`qwen3_asr`)에는 용어 목록을 넘긴다. 평가에서 용어 정확도 이득이 있었다(D-43). transcribe.cpp는 용어를 공백 하나로 이어 시스템 메시지에 넣는데, 모델이 그 문자열을 받아쓴 텍스트 맨 앞에 그대로 내는 일이 있다. `TranscribeCppStt`는 그 요청에 실은 용어가 3개 이상(빈 용어는 세지 않는다)이고 조각 텍스트가 그 용어 목록을 그 꼴 그대로(앞 공백과 낱말 사이 공백의 개수·종류만 달라도 되고, 바로 뒤는 끝·공백·문장 부호) 맨 앞에 담으면 그 부분과 뒤따르는 공백·문장 부호를 지우고 `SttResult::vocabulary_echo_removed`를 참으로 알린다. 지운 뒤 비면 빈 조각이다. 일부 용어만 나온 것과 용어가 2개 이하인 사전의 덤프는 지우지 않는다. 지운 조각마다 `debug` 한 줄을 남기고(D-42), 지운 조각 수는 트레이스 `stt_params_json`의 `vocabulary_echo_chunks`에 남는다. 다음 조각의 문맥 프롬프트는 지운 뒤의 텍스트다.
- `SttResult`의 `revision`·`quant`·`sha256_prefix`는 카탈로그 모델일 때만 있다(`model_path` 모델은 `None`). `device`는 `device: auto`에서 GPU 실패 → CPU 재시도를 거쳤으면 `cpu`다. 이 값들은 트레이스의 `stt_params_json`에 남는다([모델](models.md) 「기록과 재현」).
- 2단계의 `OpenAiCompatibleStt`는 `/v1/audio/transcriptions`에 `language`, `prompt`를 그대로 보낸다. 같은 trait이라 오케스트레이터는 바뀌지 않는다.
- transcribe-cpp의 네이티브 스트리밍(`Stream::feed`)은 스트리밍 전용 모델용이라 쓰지 않는다. Whisper·Qwen3-ASR은 조각 단위 `run`으로 처리한다.

## 오디오 입력

```rust
#[async_trait]
pub trait AudioSource: Send + Sync {
    fn input_device(&self) -> Option<String>;   // 녹음에 쓰는 장치 이름(utterance.input_device)
    async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError>;
    fn stop(&self);                             // 키를 뗐거나 취소. 여러 번 불러도 된다
}

pub struct AudioChunk {
    pub pcm: Arc<[f32]>,            // 16 kHz mono
    pub start_ms: u64,              // 녹음 시작부터 잰 밀리초
    pub end_ms: u64,
}
```

- 객체 하나가 녹음 하나다. 녹음을 시작하는 쪽이 새로 만들어 `RecordingSession`에 넘긴다.
- 메서드가 `&self`인 것은 세션이 `next_chunk`를 기다리는 동안 다른 작업에서 `stop`을 부를 수 있어야 해서다.
- `stop` 뒤에는 아직 자르지 않은 꼬리를 마지막 조각으로 내고, 그다음부터 `Ok(None)`을 낸다. 녹음기를 멈추다 실패하거나 녹음 중에 입력 스트림이 끊겼으면(장치를 뽑음) 꼬리 조각 다음에 `AudioError::Stream`을 한 번 내고 `Ok(None)`으로 끝난다. 끊긴 녹음은 D-30대로 다룬다.
- `AudioError`는 `Device`(장치가 없거나 열 수 없음, 권한 거부 포함)와 `Stream`(녹음 중 스트림이 끊김)이다. 설명에는 장치 이름·OS 오류 코드 같은 메타데이터만 넣는다.
- 구현은 `talkloft-audio`의 `RecordingSource`(cpal 녹음)다. VAD로 쉼을 찾아 조각을 자르는 것(`ChunkSegmenter`)도 이 안에서 한다. 정지(`stop`)는 녹음기가 남은 소리를 비우는 동안 부른 스레드를 막을 수 있어(정상 수 ms. 장치가 빠져 오디오 백엔드가 스트림 오류를 알리면 기다리지 않고, 알리지 않은 채 콜백만 멈추면 최대 2초) async 작업 안에서는 `spawn_blocking`으로 부른다. `stop` 없이 버리면 녹음을 취소한다.

녹음 세션은 끝내지 않고 버리면 취소한다. 키를 뗀 시각은 부르는 쪽이 `finish_at` 으로 넘긴다. 세션 취소 신호는 `SessionOutput.cancel` 로 트레이스까지 가서, 녹음이 끝난 뒤 온 취소도 입력하지 않게 한다. 이미 입력한 뒤 온 취소는 기록의 `final_text` 를 지우지 않는다.

## LLM 제공자

```rust
#[async_trait]
pub trait LlmProvider: Send + Sync {
    fn id(&self) -> &str;
    fn capabilities(&self) -> LlmCapabilities;
    /// `complete`가 요청 본문에 실을 매개변수(내용·`model` 제외). 요청을 보내지 않을 것이면(키 없음 등) None
    fn request_params(&self, req: &LlmRequest) -> Option<serde_json::Value>;
    async fn complete(&self, req: LlmRequest, cancel: CancelToken) -> Result<LlmResult, ProviderError>;
    /// 준비 운전(D-54). 기본 구현은 아무것도 보내지 않는다
    async fn warm_up(&self, cancel: CancelToken) -> Result<(), ProviderError> { Ok(()) }
}

pub struct LlmRequest {
    pub system: Sensitive<String>,
    pub messages: Vec<ChatMessage>, // few-shot 예시 쌍 + 마지막 user 메시지
    pub temperature: f32,
    pub max_output_tokens: u32,
}

pub struct ChatMessage {
    pub role: ChatRole,             // User | Assistant. system은 LlmRequest.system으로 따로 보낸다
    pub content: Sensitive<String>,
}

pub struct LlmResult {
    pub text: Sensitive<String>,
    pub model: String,              // 응답에 모델 이름이 없으면 설정의 모델 이름
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
    pub elapsed: Duration,
}

pub struct LlmCapabilities {
    pub text_leaves_device: bool,   // 설정 화면의 전송 표시용
}
```

| 구현 | 대상 | 비고 |
| --- | --- | --- |
| `OpenAiCompatibleLlm` | OpenAI, Gemini(OpenAI 호환), Ollama, llama.cpp 서버, LM Studio, OpenRouter | `POST {base_url}/chat/completions`, `model`, 선택적 API 키(없으면 `Authorization`을 보내지 않음). system은 첫 메시지. 출력 상한은 `max_tokens`로 보낸다(로컬 서버가 모두 받는 이름) |
| `AnthropicLlm` | Anthropic Messages API | `POST {base_url}/messages`, `x-api-key`, `anthropic-version: 2023-06-01`. `system`을 별도 필드로 전송. 응답의 `text` 블록만 잇고 `thinking` 등 다른 블록은 버린다. 요청에 `thinking`은 싣지 않는다. 키가 없으면 요청을 보내지 않고 `Auth` |

- 응답은 스트리밍하지 않는다. 붙여넣기는 완성된 텍스트 하나만 쓰고, 출력 검사도 전체 텍스트가 있어야 한다.
- `text_leaves_device`: `AnthropicLlm`은 늘 `true`, `OpenAiCompatibleLlm`은 `base_url`의 호스트가 `localhost`나 루프백 IP일 때만 `false`다(같은 망의 다른 기기는 `true`).
- 리다이렉트를 따라가지 않는다(키·내용이 설정하지 않은 주소로 가지 않게, 규칙 11). 루프백 주소로 보내는 요청은 환경 변수 프록시(`HTTP_PROXY` 등)를 거치지 않는다. 원격 주소는 환경 변수 프록시를 따른다.
- 오류 응답 본문은 읽지 않는다. `detail`에는 고정 문자열과 HTTP 상태 코드만 넣는다.
- 성공 응답 본문은 1 MiB까지만 읽는다. 넘으면 그 자리에서 읽기를 멈추고 `InvalidOutput`(`response too large`)이다. 고장 난 서버가 체인 타임아웃까지 메모리를 채우지 못하게 한다.
- 제공자 안에는 HTTP 타임아웃을 두지 않는다. 체인이 `timeout_ms`·`budget_ms`로 요청을 버린다. 체인 없이 제공자를 직접 부르는 코드에는 타임아웃이 없다.
- 응답의 종료 사유는 허용 목록으로 본다. OpenAI 호환은 `stop`이나 사유 없음, Anthropic은 `end_turn`·`stop_sequence`나 사유 없음만 성공이다. 출력 한도에서 잘림(`length`, `max_tokens`, `model_context_window_exceeded`)은 `truncated`, 그 밖(`content_filter`, `refusal`, `tool_calls`, `pause_turn`, 모르는 값)은 내용이 있어도 `InvalidOutput`이다. 잘리거나 걸러진 텍스트를 붙여넣으면 말한 내용이 사라지기 때문이다.
- 추론(reasoning) 기능이 있는 모델은 끄거나 최소로 설정한다. 지연 목표 1~2초와 맞지 않는다. 추론은 제공자 설정으로만 줄인다: `AnthropicLlm`은 설정의 `effort`를 `output_config.effort`로, `OpenAiCompatibleLlm`은 `reasoning_effort`를 그대로 싣고, 설정에 없으면 싣지 않는다(D-29). `thinking`은 보내지 않는다. 끄는 방법이 모델마다 다르고 끌 수 없는 모델도 있어서다.
- `temperature`는 받는 모델에만 보낸다. 표본 추출 매개변수를 거부하는 모델(Claude 4.7 이후, OpenAI 추론 모델 o·gpt-5 계열)에는 싣지 않는다. 판정은 `crates/llm/src/sampling.rs`가 모델 이름으로 한다. Anthropic은 `temperature`를 받는 모델의 목록, OpenAI 호환은 거부하는 모델의 규칙이고, 목록은 그 한 곳에서 고친다. 목록이 낡으면 Anthropic 쪽은 결정성만 잃고, OpenAI 쪽은 400으로 그 칸이 `Unavailable`이 되며 트레이스에 보낸 값이 남는다.
- 제공자는 `request_params`로 요청 본문에 실을 매개변수를 내고, 트레이스의 `llm_params_json`이 그것을 칸마다 남긴다([플레이그라운드](playground.md) 「저장소 변경 (D-10 확장)」). `complete`는 이 값과 같은 매개변수를 보내야 하므로 구현은 본문과 이 값을 한 함수에서 만든다.

## 준비 운전 (D-54)

LM Studio·Ollama 같은 자체 서버는 쓰지 않는 모델을 내린다(TTL). 내려 간 뒤 첫 정리 요청은 모델을 올리느라 수 초(관찰 8.4초) 걸려 제공자별 시간 제한(2초)에 끊기고 원문이 입력된다. 그래서 녹음을 시작할 때 그 발화가 부를 자체 서버에 짧은 요청을 먼저 보내, 말하는 동안 모델을 올린다([D-54](../../adr/d-54-llm-warm-up-at-recording-start.md)).

- 대상: 이번 발화의 정리 체인(아래 「체인과 폴백」과 같은 체인: 프로필의 `llm.chain`, 없으면 `llm.chain`) 맨 앞 칸이 `openai_compatible`이고 `api_key`가 없을 때 그 제공자 하나. 맨 앞이 API(`anthropic`, 키 있는 `openai_compatible`)거나 프로필 정리가 꺼졌거나(`llm.enabled: false`) 체인이 비었으면 보내지 않는다. 판정은 runtime `Assembly::warm_up_target`이다.
- 요청: `OpenAiCompatibleLlm::warm_up`이 `POST {base_url}/chat/completions`에 정리 요청과 같은 `model`, 고정 내용(`Hi`)의 user 메시지 하나, `max_tokens: 1`, `stream: false`를 보낸다. `temperature`·`reasoning_effort`는 싣지 않는다. 받아쓴 내용·사전·프롬프트가 없다. 응답은 성공 상태이고 JSON인지만 보고 버린다. 키가 있으면 `Authorization`을 싣지만 runtime은 키 없는 제공자에만 부른다. `AnthropicLlm`은 trait 기본 구현이라 보내지 않는다.
- runtime `Assembly::warm_llm(profile)`이 따로 띄우고 결과를 기다리지 않는다. 시간 제한은 30초(`WARM_UP_LIMIT`)이고 정리 요청의 `timeout_ms`·`budget_ms`·체인과 섞지 않는다. 녹음을 취소해도 끝까지 둔다. 같은 제공자의 준비 운전이 돌고 있으면 겹쳐 보내지 않는다(구성 하나 안에서).
- 트레이스·발화 기록에 남기지 않는다. 로그는 `debug` 한 줄(제공자 ID, 끝남·실패·시간 초과, 실패면 오류 분류, 걸린 시간)이다.
- 녹음을 시작하지 못했으면(`NotStarted`) 보내지 않는다. 녹음 시작에서 부르는 자리는 데스크톱 앱의 받아쓰기 시작이다. 아직 붙지 않았다 — 지금은 어디서도 `warm_llm`을 부르지 않고, 음성 트랙에서 붙인다([D-54](../../adr/d-54-llm-warm-up-at-recording-start.md) 「확인할 것」).

## 체인과 폴백

LLM은 설정에 적힌 제공자 순서(`chain`)대로 시도한다. STT는 MVP에서 프로필마다 제공자 하나(`stt.provider`, 기본값 `stt.default`)만 쓰고, 체인은 2단계에서 원격 STT가 생길 때 같은 방식으로 둔다. LLM 체인 끝에는 항상 `raw`(사전 치환까지만 한 원문)가 붙어 있어, 어떤 경우에도 무언가는 입력된다.

```mermaid
sequenceDiagram
    participant C as LlmChain
    participant A as anthropic-fast
    participant L as local
    C->>A: complete (타임아웃 2초)
    A--xC: Timeout
    C->>L: complete (남은 예산 안에서)
    L-->>C: 텍스트
    C->>C: 출력 검사 통과 → 입력
    Note over C: 실패하면 raw로 폴백하고 사유를 기록
```

| 오류 분류 | 예 | 체인 동작 |
| --- | --- | --- |
| `Timeout` | 제공자별 타임아웃 초과 | 다음 제공자 |
| `Unavailable` | 연결 실패, HTTP 5xx, 429, 그 밖의 3xx·4xx(401·403 제외, 리다이렉트는 따라가지 않음), 엔진 워커 중단 | 다음 제공자. 같은 발화 안에서 재시도하지 않음 |
| `Auth` | HTTP 401·403, 키 없음 | 다음 제공자 + 사용자에게 한 번 알림 |
| `InvalidOutput` | 빈 응답(공백뿐 포함), 모양이 다른 응답, 1 MiB를 넘는 응답, 출력 한도에서 잘린 응답, 비정상 종료 사유, 출력 검사 실패(D-12) | 다음 제공자 |
| `Cancelled` | 취소 단축키. 제공자가 스스로 `Cancelled`를 낸 경우도 같다 | 즉시 중단, 아무것도 입력하지 않음 |

- 오류 설명(`detail`)에는 상태 코드·종료 코드·출력 검사 항목과 수치 같은 메타데이터만 넣는다. 요청·응답 본문과 API 키는 넣지 않는다(D-24). 이 값은 로그와 `llm_attempts_json`에 그대로 남는다.

- 타임아웃은 두 단계다. 제공자별 `timeout_ms`(기본 2000ms)와, 키를 뗀 뒤부터 잰 발화 전체 예산 `budget_ms`(기본 3500ms). 칸마다 둘 중 이른 마감을 쓴다. 예산이 남지 않으면(정확히 0 포함) 남은 제공자를 부르지 않고 `raw`로 간다. 건너뛴 제공자도 시도 목록에 `skipped_budget`으로 남는다.
- 「키를 뗀 시각」은 단축키 스레드가 뗌을 받은 순간이고, 앱이 `RecordingSession::finish_at` 으로 넘긴다. 앱은 키 이벤트를 받자마자 불러야 예산이 정확하다.
- `retry_last`(다시 처리)의 예산은 다시 전사가 끝난 때부터 잰다. 누른 시각부터 재면 긴 녹음은 다시 전사만으로 예산을 다 써 정리를 받지 못한다. 다시 처리는 대개 정리를 다시 받으려고 누른다. 지연 기록(`latency_ms`)의 기준은 누른 시각 그대로다.
- 폴백 사유(`llm_skipped_reason`)는 예산이 끝나 부르지 못한 칸이 남았으면 `fallback_budget`, 체인이 비었으면 `fallback_no_provider`, 아니면 마지막으로 시도한 제공자의 오류 분류(`fallback_<분류>`)다.
- 성공 기준(키를 뗀 뒤 1~2초)은 폴백 없이 첫 제공자가 처리한 경우에 적용한다(평가 지표는 p90). 폴백이 일어난 발화는 `budget_ms`를 넘지 않는 것만 보장하고, 폴백 비율을 따로 측정한다.
- STT 체인 실패는 MVP에서 로컬 엔진 하나뿐이라, `engine_supervisor`의 GPU → CPU 재시도가 사실상 폴백이다. 그래도 실패하면 오류 알림만 하고 입력하지 않는다.
- STT 칸의 시간 제한은 제공자별 `stt.providers.<id>.timeout_ms`이고, 없으면 runtime 기본값 60초다([설정](config.md) 「config.yaml」, D-28). 시간 제한은 앱의 받아쓰기 흐름이 녹음을 시작할 때의 설정으로 붙인다. STT에는 발화 예산이 없다. 넘기면 그 칸은 `Timeout`이다. 로컬 엔진이면 워커를 끝낸다(아래 「동시성과 취소」).
- 한 조각이라도 STT가 실패하면 발화 전체를 입력하지 않는다. 녹음 중 오디오 입력이 끊기면(`AudioError`), 그때까지 전사에 성공한 조각이 하나 이상이면 그 텍스트로 처리(사전 치환, LLM 정리, 입력)를 이어 간다. 조각이 하나도 나오기 전에 끊기면 실패다. 성공한 조각의 텍스트가 모두 비면 이어 간 결과가 무음이라 `empty`다(D-30). 끊긴 것은 트레이스 `stt_params_json.audio_error`에만 남고, 사용자에게 따로 알리지 않는다(D-35). 입력 상태(`status`)는 입력 결과를 따른다.
- 전사 결과가 비면(무음) 입력하지 않고 기록의 `status`를 `empty`로 남긴다.
- 어떤 제공자가 처리했는지와 폴백 사유는 기록(D-10)에 남긴다.

## 동시성과 취소

- core는 tokio 위에서 돈다. 로컬 STT는 엔진 워커 프로세스가 하나라 조각을 순서대로 처리하는 큐 하나로 충분하다.
- 녹음 세션마다 `CancelToken` 하나를 만들어 STT 큐, LLM 호출, 붙여넣기 대기까지 전달한다. LLM은 HTTP 요청을 버린다.
- 로컬 STT 취소는 엔진 워커를 끝낸다(D-30). 세션 취소와 체인의 칸 시간 제한 모두 그렇다. 멈춘 GPU 커널은 협조적 취소로 멈추지 못하기 때문이다. 다음 전사를 위해 모델을 다시 올리고, 처음 올릴 때와 같은 준비 운전을 한다([모델 관리](models.md) 「올리기와 준비 운전」). 협조적 취소(워커 안 transcribe-cpp `CancelToken`)는 들이지 않는다. 평가에서 STT 시간 제한이 한 번도 걸리지 않았다([D-13](../../adr/d-13-chunking.md)). 실제 사용에서 `Timeout`이 나오면 다시 본다.
- 붙여넣기 약속을 게시하기 직전부터 붙여넣기 키를 보낼 때까지(수 ms) 온 취소는 무시하고 붙여넣기를 마친다(D-31). 게시 뒤에도 취소를 보고 바로 복원하려면 Windows 클립보드 펌프 스레드에 「바로 복원」 경로가 새로 필요하다.
- 체인은 칸마다 세션 토큰의 자식 토큰을 제공자에게 넘기고, 그 칸이 끝나면(성공·실패·타임아웃·예산 초과·취소 모두) 자식 토큰을 켠다. 그래서 블로킹 제공자는 그 토큰을 보면 타임아웃·예산 초과도 받는다. 자식만 켜지므로 세션과 다음 칸에는 영향이 없다. 체인은 제공자가 취소를 무시해도 기다리지 않고 끊는다.
- 제공자 객체는 설정을 다시 읽을 때 새로 만들고 `Arc`로 교체한다. 진행 중인 발화는 시작할 때의 제공자를 끝까지 쓴다.
- API 키는 체인(`llm.chain`, 프로필 `llm.chain`·`llm.command_chain`)에 든 제공자의 것만 시작·다시 읽기 때 읽는다(macOS는 쓰지 않을 항목 때문에 키체인 허락을 묻지 않게). 키를 못 얻은 제공자도 키 없이 만들어 두고 호출 때 `Auth`로 넘어가며, 앱은 시작·다시 읽기 결과의 키 문제 목록으로 한 번 알린다. 빈 키는 없는 것으로 본다. 체인에 없는 제공자는 이름으로 부를 때(평가 도구 등) 그때 만든다.
- 프로필마다 STT 제공자가 다를 수 있다. 로컬 엔진은 모델 하나만 올려 두므로, 모델 교체 정책은 [단축키와 프로필](hotkeys-profiles.md#프로필마다-다른-stt-모델을-쓸-때)을 따른다.

## 2단계에서 바뀌는 것

- `OpenAiCompatibleStt`, 클라우드 STT, 모델 릴레이 제공자를 추가한다. trait은 그대로 둔다.
- 통합 처리 모드(릴레이가 STT·LLM을 모두 처리)는 STT·LLM 체인 대신 `PipelineProvider` 하나로 대체하는 별도 경로로 둔다.
- UniFFI로는 trait이 아니라 세션 단위 API(녹음 시작, 오디오 공급, 종료, 결과 이벤트)만 노출한다.
