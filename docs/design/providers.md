# 제공자 인터페이스 (D-08)

- 상태: 확정 (2026-10-09)
- 관련 결정: [D-08](../decisions/D-08-provider-interface.md), [D-04](../decisions/D-04-handy-reuse.md)

STT와 LLM은 각각 하나의 trait 뒤에 두고, 제공자는 "요청 한 건을 보내고 결과 한 건을 받는" 운반만 맡는다. VAD 조각 나누기, 앞 조각 문맥 넘기기, 프롬프트 조립, 폴백 순서는 제공자 밖의 core 오케스트레이터가 맡는다. 그래야 로컬 엔진과 원격 API(2단계)가 같은 파이프라인을 그대로 쓴다.

## 구성 요소

```mermaid
flowchart LR
    subgraph core[core 크레이트]
        session["RecordingSession<br/>녹음·VAD 조각"]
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
    session --> st --> sttc --> tcpp
    st --> dict --> clean --> llmc
    llmc --> oai
    llmc --> ant
    clean --> store
```

| 구성 요소 | 책임 | 하지 않는 일 |
| --- | --- | --- |
| `SttProvider` | PCM 조각 하나를 텍스트로 | 조각 나누기, 문맥 관리, 재시도 |
| `LlmProvider` | 메시지 목록을 보내고 응답 텍스트 하나를 받음 | 프롬프트 조립, 출력 검사, 재시도 |
| `StreamingTranscriber` | VAD 조각을 순서대로 STT에 넣고, 앞 조각 텍스트를 다음 요청의 `prompt`로 넘김 | 제공자 선택 |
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
    pub context_prompt: Option<String>, // 앞 조각까지의 전사 텍스트
}

pub struct SttResult {
    pub text: String,
    pub language: Option<String>,
    pub elapsed: Duration,
    pub model: String,              // 기록용
}

pub struct SttCapabilities {
    pub vocabulary: bool,           // transcribe-cpp VOCABULARY
    pub context_prompt: bool,       // transcribe-cpp CONTEXT_PROMPT
    pub audio_leaves_device: bool,  // 설정 화면의 전송 표시용
}
```

- MVP 구현은 `TranscribeCppStt` 하나다. Handy에서 가져온 `engine_supervisor`의 `transcribe(pcm, RunOptions)`를 블로킹 스레드에서 호출하고, `SttRequest`를 `RunOptions`의 `language`, `vocabulary`, `prompt`로 옮긴다.
- 기능이 없는 모델이면 해당 필드를 버리고 경고 로그만 남긴다(예: 문맥 프롬프트를 받지 않는 모델).
- 2단계의 `OpenAiCompatibleStt`는 `/v1/audio/transcriptions`에 `language`, `prompt`를 그대로 보낸다. 같은 trait이라 오케스트레이터는 바뀌지 않는다.
- transcribe-cpp의 네이티브 스트리밍(`Stream::feed`)은 스트리밍 전용 모델용이라 쓰지 않는다. Whisper·Qwen3-ASR은 조각 단위 `run`으로 처리한다.

## LLM 제공자

```rust
#[async_trait]
pub trait LlmProvider: Send + Sync {
    fn id(&self) -> &str;
    fn capabilities(&self) -> LlmCapabilities;
    async fn complete(&self, req: LlmRequest, cancel: CancelToken) -> Result<LlmResult, ProviderError>;
}

pub struct LlmRequest {
    pub system: String,
    pub messages: Vec<ChatMessage>, // few-shot 예시 쌍 + 마지막 user 메시지
    pub temperature: f32,
    pub max_output_tokens: u32,
}

pub struct LlmResult {
    pub text: String,
    pub model: String,
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
    pub elapsed: Duration,
}
```

| 구현 | 대상 | 비고 |
| --- | --- | --- |
| `OpenAiCompatibleLlm` | OpenAI, Gemini(OpenAI 호환), Ollama, llama.cpp 서버, LM Studio, OpenRouter | `base_url`, `model`, 선택적 API 키 |
| `AnthropicLlm` | Anthropic Messages API | `system`을 별도 필드로 전송 |

- 응답은 스트리밍하지 않는다. 붙여넣기는 완성된 텍스트 하나만 쓰고, 출력 검사도 전체 텍스트가 있어야 한다.
- 추론(reasoning) 기능이 있는 모델은 끄거나 최소로 설정한다. 지연 목표 1~2초와 맞지 않는다.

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
| `Unavailable` | 연결 실패, HTTP 5xx, 429 | 다음 제공자. 같은 발화 안에서 재시도하지 않음 |
| `Auth` | HTTP 401·403, 키 없음 | 다음 제공자 + 사용자에게 한 번 알림 |
| `InvalidOutput` | 빈 응답, 출력 검사 실패(D-12) | 다음 제공자 |
| `Cancelled` | 취소 단축키 | 즉시 중단, 아무것도 입력하지 않음 |

- 타임아웃은 두 단계다. 제공자별 `timeout_ms`(기본 2000ms)와, 키를 뗀 뒤부터 잰 발화 전체 예산 `budget_ms`(기본 3500ms). 예산이 남지 않으면 남은 제공자를 건너뛰고 `raw`로 간다.
- 성공 기준(키를 뗀 뒤 1~2초)은 폴백 없이 첫 제공자가 처리한 경우에 적용한다(평가 지표는 p90). 폴백이 일어난 발화는 `budget_ms`를 넘지 않는 것만 보장하고, 폴백 비율을 따로 측정한다.
- STT 체인 실패는 MVP에서 로컬 엔진 하나뿐이라, `engine_supervisor`의 GPU → CPU 재시도가 사실상 폴백이다. 그래도 실패하면 오류 알림만 하고 입력하지 않는다.
- 어떤 제공자가 처리했는지와 폴백 사유는 기록(D-10)에 남긴다.

## 동시성과 취소

- core는 tokio 위에서 돈다. 로컬 STT는 엔진 워커 프로세스가 하나라 조각을 순서대로 처리하는 큐 하나로 충분하다.
- 녹음 세션마다 `CancelToken` 하나를 만들어 STT 큐, LLM 호출, 붙여넣기 대기까지 전달한다. transcribe-cpp의 `CancelToken`과 HTTP 요청 취소에 연결한다.
- 제공자 객체는 설정을 다시 읽을 때 새로 만들고 `Arc`로 교체한다. 진행 중인 발화는 시작할 때의 제공자를 끝까지 쓴다.
- 프로필마다 STT 제공자가 다를 수 있다. 로컬 엔진은 모델 하나만 올려 두므로, 모델 교체 정책은 [단축키와 프로필](hotkeys-profiles.md#프로필마다-다른-stt-모델을-쓸-때)을 따른다.

## 2단계에서 바뀌는 것

- `OpenAiCompatibleStt`, 클라우드 STT, 모델 릴레이 제공자를 추가한다. trait은 그대로 둔다.
- 통합 처리 모드(릴레이가 STT·LLM을 모두 처리)는 STT·LLM 체인 대신 `PipelineProvider` 하나로 대체하는 별도 경로로 둔다.
- UniFFI로는 trait이 아니라 세션 단위 API(녹음 시작, 오디오 공급, 종료, 결과 이벤트)만 노출한다.
