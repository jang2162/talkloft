# 제공자 인터페이스 (D-08)

- 상태: 확정 (2026-10-09)
- 관련 결정: [D-08](../../adr/d-08-provider-interface.md), [D-30](../../adr/d-30-recording-pipeline.md), [D-28](../../adr/d-28-profiles-dictionary-stt-timeout.md), [D-29](../../adr/d-29-llm-params-guard.md), [D-04](../../adr/d-04-handy-reuse.md), [D-54](../../adr/d-54-llm-warm-up-at-recording-start.md), [D-55](../../adr/d-55-remote-stt-and-stt-chain.md), [D-73](../../adr/d-73-cloud-stt-and-shared-routing.md), [D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md)

STT와 LLM은 각각 하나의 trait 뒤에 두고, 제공자는 "요청 한 건을 보내고 결과 한 건을 받는" 운반만 맡는다. VAD 조각 나누기(쉼·최대 길이)는 `talkloft-audio`가 하고, `AudioSource`가 녹음 하나를 순서 있는 조각 스트림으로 낸다(D-30). 앞 조각 문맥 넘기기, 프롬프트 조립, 폴백 순서는 제공자 밖의 core 오케스트레이터가 맡는다. 그래야 로컬 엔진과 원격 서버가 같은 파이프라인을 그대로 쓴다.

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
        ostt["OpenAiCompatibleStt<br/>OpenAI 전사 API 형식 서버"]
        oai["OpenAiCompatibleLlm<br/>OpenAI·Gemini·Ollama·llama.cpp"]
        ant["AnthropicLlm"]
    end
    src --> session --> st --> sttc --> tcpp
    sttc --> ostt
    st --> dict --> clean --> llmc
    llmc --> oai
    llmc --> ant
    clean --> store
```

| 구성 요소 | 책임 | 하지 않는 일 |
| --- | --- | --- |
| `SttProvider` | PCM 조각 하나를 텍스트로 | 조각 나누기, 문맥 관리, 재시도 |
| `LlmProvider` | 메시지 목록을 보내고 응답 텍스트 하나를 받음 | 프롬프트 조립, 출력 검사, 재시도 |
| `StreamingTranscriber` | VAD 조각을 순서대로 STT에 넣고, 앞 조각 텍스트를 다음 요청의 `prompt`로 넘김. 조각 텍스트는 앞뒤 공백을 떼고 빈 것은 빼고 공백 하나로 잇는다. `context_prompt`는 지금까지 이은 전체다(길이 제한 없음, 첫 조각은 없음). 받아쓴 조각이 그 문맥의 끝을 그대로 되풀이하고(글자·숫자만 소문자로 비교) 그 조각 소리 길이로는 말할 수 없는 빠르기(초당 15단위 넘게: 한글 음절·숫자는 1, 로마자는 세 글자에 1)면 빈 조각으로 둔다 — 두 조건을 모두 만족할 때만이다. 거의 무음인 짧은 조각(키 소리 등)에 앞 텍스트를 주면 모델이 그 텍스트를 다시 내기 때문이다. 비운 조각 수는 트레이스 `stt_params_json`의 `context_echo_chunks`, 로그는 `debug` 한 줄(내용 없음)이다([D-61](../../adr/d-61-preview-reclean-and-respeak.md)). 조각 나누기가 약한 조각으로 판정한 조각(`AudioChunk::weak`)은 STT에 보내지 않고 문맥도 만들지 않으며, 시각·까닭(`quiet`)·가장 큰 RMS만 트레이스 `stt_params_json`의 `weak_chunks`에 남긴다. 조각 번호(`chunks_json`, `failed_attempts`의 `chunk`)는 STT에 보낸 조각만 센다([D-67](../../adr/d-67-drop-weak-chunks.md)) | 제공자 선택 |
| `SttChain`, `LlmChain` | 설정의 제공자 순서대로 시도, 타임아웃과 오류 분류, 폴백. STT는 발화 안에서 실패한 칸을 건너뛴다(아래 「체인과 폴백」) | 요청 내용 변경 |
| `Cleaner` | 프로필·사전·few-shot으로 LLM 요청 조립, 출력 검사(D-12) | 네트워크 호출 |
| `PipelineProvider` (2단계, D-74) | 통합 처리: 세션을 열 때 그 발화의 설정 묶음을 보내고, VAD 조각을 차례로 보내고, 키를 떼면 결과 하나(글 셋·상태·트레이스)를 받음 | 조각 나누기, 폴백(실패하면 core 가 그 발화를 단계별 체인으로 처음부터), 기록 쓰기 |

## STT 제공자

```rust
#[async_trait]
pub trait SttProvider: Send + Sync {
    fn id(&self) -> &str;
    fn capabilities(&self) -> SttCapabilities;
    async fn transcribe(&self, req: SttRequest, cancel: CancelToken) -> Result<SttResult, ProviderError>;
    /// 이 요청을 보내면 그 용어 중 앞에서부터 실제로 실을 수. None 이면 전부(D-55). 기본 구현은 None
    fn vocabulary_sent(&self, req: &SttRequest) -> Option<usize> { None }
}

pub struct SttRequest {
    pub pcm: Arc<[f32]>,            // 16 kHz mono
    pub language: Option<String>,   // "ko" 고정 또는 None(자동 감지)
    pub vocabulary: Vec<String>,    // 우선순위 순 용어 목록
    pub context_terms: usize,       // vocabulary 의 앞 몇 개가 선택 텍스트 용어인가(D-20·D-65). vocabulary 를 비우면 0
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
    pub vocabulary: bool,           // transcribe-cpp VOCABULARY(Whisper는 거짓, D-39). 원격은 설정의 vocabulary
    pub context_prompt: bool,       // transcribe-cpp CONTEXT_PROMPT. 원격은 참
    pub audio_leaves_device: bool,  // 설정 화면의 전송 표시용. 원격은 base_url 이 루프백이 아니면 참
}
```

- 구현은 넷이다. 이 기기 모델은 `TranscribeCppStt`, 원격은 `OpenAiCompatibleStt`(OpenAI 전사 API 형식, 아래 「원격 STT 제공자」)·`DeepgramStt`·`ElevenLabsStt`(아래 「클라우드 STT 제공자」)다. `TranscribeCppStt`는 Handy에서 가져온 `engine_supervisor`의 `transcribe(pcm, RunOptions)`를 블로킹 스레드에서 호출하고, `SttRequest`를 `RunOptions`의 `language`, `vocabulary`, `prompt`로 옮긴다.
- 언어는 모델이 알린 표기로 옮긴다. transcribe.cpp는 요청의 언어를 모델이 알린 언어 목록과 글자 그대로 맞춰 보고, 없으면 전사를 거부한다(`unsupported language`). nemotron-3.5-asr-streaming처럼 `ko-KR`로 알리는 모델에 `ko`를 그대로 보내면 모든 조각이 실패한다. 그래서 목록에 그대로 없으면 주 언어(`-`·`_` 앞)가 같은 첫 항목으로 바꿔 넘긴다. 그런 항목도 없으면 받은 값을 그대로 넘겨 엔진이 거부하게 한다 — 그 언어를 받지 않는 모델을 자동 감지로 돌리지 않는다. 트레이스·결과의 언어는 요청의 값(`ko`)이다.
- 받아쓴 내용·프롬프트·응답 필드는 `Sensitive<String>`이다(D-24). 제공자 구현만 `expose()`로 꺼낸다.
- 기능이 없는 모델이면 해당 필드를 버린다(예: 문맥 프롬프트를 받지 않는 모델). 버리는 것은 `SttChain`이 제공자마다 하고(조각마다 `debug` 한 줄), 제공자 구현은 받은 필드를 그대로 쓴다. 모델이 영구히 받지 않는 필드는 `TranscribeCppStt`가 모델을 올릴 때 `info`로 한 번 남긴다(D-42). 체인이 걸렀어야 할 필드가 엔진까지 오면 `warn`이다. 체인 결과(`SttOutput::Provider`)에는 그 제공자에게 실제로 실은 용어 목록이 함께 온다(트레이스용). 제공자가 길이 때문에 앞의 일부만 싣는다면 `SttProvider::vocabulary_sent`로 그 수를 알리고, 체인은 요청을 보내기 전에 물어 그만큼만 남긴다(D-55). 실을 수는 요청만으로 정해지므로 결과가 아니라 요청에 묻는다(받아쓰기 시험의 가짜 STT가 `SttResult`를 구조체 리터럴로 만들어, 결과에 칸을 더하면 음성 트랙 몫의 시험을 고쳐야 한다).
- Whisper 계열(transcribe.cpp 계열 이름 `whisper`)은 엔진이 용어를 받는다고 해도 `TranscribeCppStt`가 `vocabulary`를 거짓으로 알린다. transcribe.cpp가 용어를 ` Glossary: …`로 앞 문맥 자리에 넣어 Whisper가 그 낱말을 받아쓰거나 한국어 발화를 다른 언어로 내기 때문이다(D-39). 문맥 프롬프트는 넘긴다. 다른 계열은 엔진이 알린 그대로다.
- Qwen3-ASR 계열(`qwen3_asr`)에는 용어 목록을 넘긴다. 평가에서 용어 정확도 이득이 있었다(D-43). transcribe.cpp는 용어를 공백 하나로 이어 시스템 메시지에 넣는데, 모델이 그 목록을 받아쓴 텍스트 맨 앞에 내는 일이 있다(덤프). 목록 앞에 선택 텍스트 용어(D-20 맥락 방식)가 있으면 모델이 그 영어 낱말을 음차하고(`alpha` → 「알파」) 쉼표로 잇기도 한다. `TranscribeCppStt`는 조각 텍스트 맨 앞이 다음 두 꼴 중 하나면 그 부분과 뒤따르는 공백·문장 부호를 지우고 `SttResult::vocabulary_echo_removed`를 참으로 알린다(D-43·D-65).
    - 꼴 1: 실은 용어 전부(선택 용어 포함, 빈 용어는 빼고)가 3개 이상이고, 그 목록을 순서·철자·대소문자 그대로 공백(종류·개수 무관)으로 이은 것이다.
    - 꼴 2: 요청의 `context_terms`만큼(빈 용어는 세지 않는다) 아무 낱말(공백·쉼표가 아닌 글자가 이어진 것)이 오고, 그 뒤에 사전 용어(나머지 용어)가 실은 순서·철자·대소문자 그대로 다 나온다. 낱말 사이는 공백(종류·개수 무관)과 쉼표가 하나 이상 이어진 것이다. 사전 용어(빈 용어는 빼고)가 3개 이상일 때만 지우고, 선택 용어는 세지 않는다.
    - 두 꼴 모두 앞 공백은 허용하고, 덤프 바로 뒤는 끝·공백·문장 부호(`.` `,` `!` `?` `。` `、`)여야 한다(`Tauri앱`은 지우지 않는다).
    - 지운 뒤 비면 빈 조각이다. 사전 용어 일부만 나온 것, 순서·대소문자가 다른 것, 선택 용어 자리 수가 다른 것, 텍스트 가운데의 것은 지우지 않는다. 지운 조각마다 `debug` 한 줄을 남기고(D-42), 지운 조각 수는 트레이스 `stt_params_json`의 `vocabulary_echo_chunks`에 남는다. 다음 조각의 문맥 프롬프트는 지운 뒤의 텍스트다.
- `SttResult`의 `revision`·`quant`·`sha256_prefix`는 카탈로그 모델일 때만 있다(`model_path` 모델은 `None`). `device`는 `device: auto`에서 GPU 실패 → CPU 재시도를 거쳤으면 `cpu`다. 이 값들은 트레이스의 `stt_params_json`에 남는다([모델](models.md) 「기록과 재현」).
- transcribe-cpp의 네이티브 스트리밍(`Stream::feed`)은 스트리밍 전용 모델용이라 쓰지 않는다. Whisper·Qwen3-ASR은 조각 단위 `run`으로 처리한다.

## 원격 STT 제공자 (D-55)

`OpenAiCompatibleStt`는 OpenAI 전사 API 형식을 쓰는 서버(OpenAI, whisper.cpp `whisper-server`, faster-whisper 기반 서버 등)에 조각마다 요청 하나를 보낸다. 같은 trait이라 오케스트레이터는 그대로다. HTTP 클라이언트·오류 분류를 `OpenAiCompatibleLlm`과 같이 쓰므로 `talkloft-llm` 크레이트에 둔다. 설정은 [설정](config.md) 「config.yaml」의 `stt.providers.<id>`(`type: openai_compatible`)다.

| 항목 | 내용 |
| --- | --- |
| 요청 | `POST {base_url}/audio/transcriptions`, `multipart/form-data` |
| `file` | 조각 PCM(16 kHz 모노 f32)을 메모리에서 16비트 PCM WAV(헤더 44바이트 + 샘플, `[-1, 1]`로 자른 뒤 변환)로 만든 것. 파일 이름 `audio.wav`, `audio/wav`. 디스크에 쓰지 않는다(규칙 4) |
| `model` | 설정의 `model` 그대로 |
| `language` | 요청의 언어가 있을 때만(자동 감지면 싣지 않는다) |
| `prompt` | 아래 조립 결과가 비지 않았을 때만 |
| `response_format` | `json` |
| 응답 | `text` 문자열이 있는 JSON 객체. 다른 모양은 `InvalidOutput`(`malformed response`). 빈 `text`는 무음 조각(LLM과 달리 오류가 아니다) |
| 키 | `api_key` 참조가 없으면 `Authorization`을 싣지 않는다. 있으면 `Bearer <키>`. 참조가 있는데 키를 얻지 못했으면 보내지 않고 `Auth`(`missing api key`) |
| 결과 | `model`은 설정의 `model`. `revision`·`quant`·`sha256_prefix`·`device`는 `None` |

- 리다이렉트를 따라가지 않고, 오류 응답 본문을 읽지 않고, 성공 본문은 1 MiB까지 읽고, 루프백 주소는 환경 변수 프록시를 거치지 않는다(키가 릴레이 토큰이면 사설망 `http` 주소도, 아래 「LLM 제공자」의 프록시 규칙). 오류 분류는 아래 「체인과 폴백」 표 그대로다(413 등 표에 없는 4xx는 `Unavailable`).
- 연결 시간 제한 3초를 둔다(넘으면 `Unavailable`, `connect failed`). 꺼진 사설망 상대에게 연결이 응답 없이 걸려도 칸의 시간 제한 전체를 기다리지 않게 한다. 요청 전체의 시간 제한은 두지 않는다(체인이 `timeout_ms`로 버린다).
- 능력: `vocabulary`는 설정의 `vocabulary`(생략하면 거짓, D-55: Whisper 계열 서버에서 용어가 짧은 한국어 발화를 영어로 깨뜨렸다), `context_prompt`는 참, `audio_leaves_device`는 `base_url`이 루프백이 아니면 참(LLM의 `text_leaves_device`와 같은 판정).
- 제공자는 로그를 남기지 않는다. 체인이 칸마다 제공자 ID·오류 분류(HTTP 상태 포함)·걸린 시간을 남긴다. 주소·`prompt`·응답 텍스트는 남기지 않는다.

### `prompt` 조립

OpenAI 전사 API의 `prompt`는 문자열 하나다. 용어 목록과 앞 조각 문맥을 한 문자열로 싣는다.

```text
prompt = 용어 부분 + (둘 다 있으면 ". ") + 문맥 부분
용어 부분 = 요청의 용어(빈 것 제외)를 순서대로 ", "로 이은 것. 100자(VOCAB_PROMPT_CHARS)를 넘기지 않는 데까지 앞에서부터 통째로
문맥 부분 = context_prompt 의 끝 120자(CONTEXT_PROMPT_CHARS). 자른 자리가 낱말 가운데면 그 낱말을 뺀다. 공백이 없으면 글자 경계에서 자른다
```

- 용어 부분은 제공자가 용어를 받을 때(`vocabulary: true`)만 있다. 생략하거나 `false`면 체인이 요청의 용어를 비워(능력이 거짓) 문맥 부분만 싣는다.
- 글자 수는 `chars().count()`다. 둘을 더해도 223자를 넘지 않는다.
- Whisper 계열 서버와 OpenAI는 `prompt`의 뒤쪽 224토큰 남짓만 쓰고 앞을 버린다(faster-whisper는 `max_length // 2 - 1` 토큰). 토크나이저를 모르므로 글자 수로 미리 잘라 서버의 자르기가 걸리지 않게 하고, 그래도 걸리면 용어가 먼저 빠지도록 문맥을 뒤에 둔다. 문맥을 뒤에 두면 소리 바로 앞에 앞 조각의 끝이 온다(Whisper의 `prompt`는 「앞 텍스트」 자리다).
- 머리말(`Glossary:` 등)을 붙이지 않는다. transcribe.cpp가 붙인 머리말을 Whisper가 그대로 받아썼다(D-39).
- 실은 용어 수를 `SttProvider::vocabulary_sent`로 알린다(용어 부분에 다 들어갔으면 `None`). 같은 조립 함수로 세므로 실제로 보낸 `prompt`와 갈리지 않는다.
- 결과 텍스트가 이번 요청의 용어 부분(실은 용어 3개 이상)을 그 꼴 그대로 맨 앞에 담으면 그 부분과 뒤따르는 공백·문장 부호를 지우고 `vocabulary_echo_removed`를 참으로 알린다. 그 꼴은 실은 용어 전부(선택 텍스트 용어 포함)를 순서·철자·대소문자 그대로 `,`와 공백 하나 이상으로 이은 것이다. 앞 공백, 용어 안 낱말 사이 공백과 쉼표 뒤 공백의 개수·종류만 달라도 되고, 바로 뒤는 끝·공백·문장 부호여야 한다. `context_terms`는 쓰지 않는다(선택 용어 자리를 아무 낱말로 받는 것은 `TranscribeCppStt`만 한다).
- 조립 판이 바뀌면(구분자·길이·순서) 평가 캐시 키의 엔진 칸(`openai_compatible prompt-v1`)의 판을 올린다([평가](evaluation.md) 「채점 도구」).

## 클라우드 STT 제공자 (D-73)

`DeepgramStt`(`type: deepgram`, Deepgram Nova-3)와 `ElevenLabsStt`(`type: elevenlabs`, ElevenLabs Scribe)는 그 회사의 동기 REST API 에 조각마다 요청 하나를 보낸다. `OpenAiCompatibleStt` 와 같은 `talkloft-llm` 크레이트(`stt` 모듈: `openai`·`deepgram`·`elevenlabs`·`wav`·`terms`)에 두고 `http.rs` 를 같이 쓴다. 설정은 [설정](config.md) 「config.yaml」의 `stt.providers.<id>` 다.

| 항목 | Deepgram | ElevenLabs |
| --- | --- | --- |
| 주소 | `POST {base_url}/listen`(생략하면 `https://api.deepgram.com/v1`) | `POST {base_url}/speech-to-text`(생략하면 `https://api.elevenlabs.io/v1`) |
| 오디오 | 본문 = 16비트 PCM WAV(`OpenAiCompatibleStt` 와 같은 바이트), `Content-Type: audio/wav` | multipart `file` = 머리 없는 16비트 PCM, `file_format=pcm_s16le_16` |
| 모델 | 쿼리 `model`(생략하면 `nova-3`) | `model_id`(생략하면 `scribe_v2`) |
| 언어 | 쿼리 `language`. 자동 감지면 `detect_language=true` | `language_code`(있을 때만) |
| 용어 | `keyterm` 쿼리를 용어마다 반복(퍼센트 인코딩) | `keyterms` 를 용어마다 한 칸씩 |
| 고정 값 | `smart_format=true`, `punctuate=true`, `mip_opt_out=true`(학습 제외, 늘) | `zero_retention: true` 면 쿼리 `enable_logging=false`(무보존, 기업 요금제만) |
| 키 | `Authorization: Token <키>` | `xi-api-key: <키>` |
| 응답 | `results.channels[0].alternatives[0].transcript` 문자열 | 최상위 `text` 문자열 |

- 오디오는 메모리에서만 만든다(규칙 4). Opus 압축 업로드는 하지 않는다(D-74 몫). 응답이 그 꼴이 아니면 `InvalidOutput`(`malformed response`), 빈 글은 무음 조각이다.
- 언어: 요청의 언어가 있으면 그것을, 제공자의 `language` 가 있으면 그것을 대신 보낸다(예: Deepgram `multi`).
- 용어: 두 회사 모두 용어가 목록 칸이고 앞 문장(`prompt`) 자리가 없어, 「원격 STT 제공자」의 `prompt` 조립은 쓰지 않는다. 요청의 용어(빈 것 제외, 우선순위 순)를 앞에서부터 싣고 처음으로 한도를 넘는 용어에서 멈춘다(가운데 것을 건너뛰지 않는다). 한도는 Deepgram 50개·합 400자, ElevenLabs 200개·하나에 50자·5낱말(판단값). 실은 수는 `vocabulary_sent` 로 알린다. 용어 목록 덤프 지우기는 하지 않는다(용어가 앞 문장 자리에 들어가지 않는다). 용어 판이 바뀌면 평가 캐시 키의 엔진 칸(`<type> keyterm-v1`)의 판을 올린다.
- 능력: `vocabulary` = 설정의 `vocabulary`(생략하면 거짓, 평가로 다시 정한다), `context_prompt` = 거짓(앞 조각 문맥을 받지 않는다. 체인이 버린다), `audio_leaves_device` = `base_url` 이 루프백이 아니면 참.
- 오류 분류·리다이렉트 금지·오류 본문 안 읽음·성공 본문 1 MiB·연결 3초는 `OpenAiCompatibleStt` 와 같다. `api_key` 는 필수라 키 없이 보내는 길이 없고, 키를 얻지 못했으면 보내지 않고 `Auth`(`missing api key`)다. 키 헤더는 `http.rs` 가 이름·꼴(`Bearer`·`Token`·헤더 이름만)을 받아 sensitive 로 만든다.
- 제공자는 로그를 남기지 않는다(체인이 칸마다 ID·오류 분류·걸린 시간을 남긴다).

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
- 구현은 `talkloft-audio`의 `RecordingSource`(cpal 녹음)다. VAD로 쉼을 찾아 조각을 자르는 것(`ChunkSegmenter`)도 이 안에서 한다. `ChunkSegmenter`는 조각을 낼 때 그 조각의 가장 큰 30 ms RMS(조각 첫 샘플부터 480샘플 창, 끝의 모자란 창도 잼, 1.0이 0 dBFS)를 재고, -60 dBFS 미만이면 약한 조각으로 표시한다(`weak`: 가장 큰 RMS). VAD 확률은 보지 않는다. 녹음·`retry_last`·`replay --from stt`·평가가 모두 이 판정을 거친다([D-67](../../adr/d-67-drop-weak-chunks.md)). 정지(`stop`)는 녹음기가 남은 소리를 비우는 동안 부른 스레드를 막을 수 있어(정상 수 ms. 장치가 빠져 오디오 백엔드가 스트림 오류를 알리면 기다리지 않고, 알리지 않은 채 콜백만 멈추면 최대 2초) async 작업 안에서는 `spawn_blocking`으로 부른다. `stop` 없이 버리면 녹음을 취소한다.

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
    /// `complete`와 같고, 응답에서 읽은 토큰 수를 오류로 끝나도 `meter`에 남긴다(D-99). 기본 구현은 성공한 결과의 값만 담는다
    async fn complete_metered(&self, req: LlmRequest, cancel: CancelToken, meter: &TokenMeter) -> Result<LlmResult, ProviderError>;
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
| `AnthropicLlm` | Anthropic Messages API | `POST {base_url}/messages`, `x-api-key`, `anthropic-version: 2023-06-01`. `system`을 별도 필드로 전송. 응답의 `text` 블록만 잇고 `thinking` 등 다른 블록은 버린다. 요청의 `thinking`은 추론을 끌 때만 싣는다(아래). 키가 없으면 요청을 보내지 않고 `Auth` |

- 응답은 스트리밍하지 않는다. 붙여넣기는 완성된 텍스트 하나만 쓰고, 출력 검사도 전체 텍스트가 있어야 한다.
- `text_leaves_device`: `AnthropicLlm`은 늘 `true`, `OpenAiCompatibleLlm`은 `base_url`의 호스트가 `localhost`나 루프백 IP일 때만 `false`다(같은 망의 다른 기기는 `true`).
- 리다이렉트를 따라가지 않는다(키·내용이 설정하지 않은 주소로 가지 않게, 규칙 11). 루프백 주소로 보내는 요청은 환경 변수 프록시(`HTTP_PROXY` 등)를 거치지 않는다. 키 참조가 릴레이 토큰(`keychain:relay-<id>`, 접두어의 대소문자를 가리지 않음)인 `openai_compatible` 제공자(릴레이 게이트웨이)는 스킴이 `http` 이고 호스트가 루프백·사설망 IP(릴레이 주소 검사 `relay_url_problem` 과 같은 범위)일 때도 거치지 않는다([D-97](../../adr/d-97-gateway-provider-proxy.md)). 판정은 `http::provider_skips_proxy` 이고, 릴레이 토큰인지는 host 가 키 참조의 이름으로 정해 넘긴다(`provider_from_config_with_relay_token`·`remote_stt_from_config_with_relay_token`). 그 밖의 주소는 환경 변수 프록시를 따른다. 이 규칙은 LLM·STT 제공자의 것이고, 통합 처리의 `RelayPipeline`·릴레이 연결 확인은 `http` 주소면 프록시를 거치지 않는다(아래 「2단계에서 바뀌는 것」, [D-96](../../adr/d-96-relay-proxy-bypass.md)).
- 오류 응답 본문은 읽지 않는다. `detail`에는 고정 문자열과 HTTP 상태 코드만 넣는다.
- 성공 응답 본문은 1 MiB까지만 읽는다. 넘으면 그 자리에서 읽기를 멈추고 `InvalidOutput`(`response too large`)이다. 고장 난 서버가 체인 타임아웃까지 메모리를 채우지 못하게 한다.
- 제공자 안에는 HTTP 타임아웃을 두지 않는다. 체인이 `timeout_ms`·`budget_ms`로 요청을 버린다. 체인 없이 제공자를 직접 부르는 코드에는 타임아웃이 없다.
- 잘리거나 걸러진 답도 업스트림은 요금을 매긴다. 두 구현은 종료 사유를 보기 전에 토큰 수를 `TokenMeter`에 담는다. 부르는 쪽이 `TokenMeter`를 쥐므로 future를 버려도 담긴 값이 남는다. 지금 이것을 읽는 쪽은 릴레이뿐이다([통합 서버](server.md) 「사용량」).
- 응답의 종료 사유는 허용 목록으로 본다. OpenAI 호환은 `stop`이나 사유 없음, Anthropic은 `end_turn`·`stop_sequence`나 사유 없음만 성공이다. 출력 한도에서 잘림(`length`, `max_tokens`, `model_context_window_exceeded`)은 `truncated`, 그 밖(`content_filter`, `refusal`, `tool_calls`, `pause_turn`, 모르는 값)은 내용이 있어도 `InvalidOutput`이다. 잘리거나 걸러진 텍스트를 붙여넣으면 말한 내용이 사라지기 때문이다.
- 추론(reasoning) 기능이 있는 모델은 끄거나 최소로 설정한다. 지연 목표 1~2초와 맞지 않는다. 추론은 제공자 설정으로 줄인다: `AnthropicLlm`은 설정의 `effort`를 `output_config.effort`로, `OpenAiCompatibleLlm`은 `reasoning_effort`를 그대로 싣고, 설정에 없으면 싣지 않는다(D-29).
- 예외로 Claude Haiku 5.5는 `effort`가 없거나 `high` 이하면 `thinking: {"type":"disabled"}`로 추론을 끈다([D-95](../../adr/d-95-anthropic-thinking-off.md)). 추론 토큰도 `max_tokens`에 들어, 답 길이만 보고 잡은 상한을 추론이 다 쓰면 짧은 정리가 `truncated`로 실패한다. `xhigh`·`max`에서는 끄면 400이라 보내지 않는다. 끄는 방법은 모델마다 다르고 끌 수 없는 모델도 있어, 끄지 않은 모델 가운데 추론이 켜질 수 있는 것(`temperature`를 받지 않는 모델)은 `max_tokens`에 1024를 더한다. 판정은 아래 `temperature`와 같은 `sampling.rs`다.
- `temperature`는 받는 모델에만 보낸다. 표본 추출 매개변수를 거부하는 모델(Claude 4.7 이후, OpenAI 추론 모델 o·gpt-5 계열)에는 싣지 않는다. 판정은 `crates/llm/src/sampling.rs`가 모델 이름으로 한다. Anthropic은 `temperature`를 받는 모델의 목록, OpenAI 호환은 거부하는 모델의 규칙이고, 목록은 그 한 곳에서 고친다. 목록이 낡으면 Anthropic 쪽은 결정성만 잃고, OpenAI 쪽은 400으로 그 칸이 `Unavailable`이 되며 트레이스에 보낸 값이 남는다.
- 제공자는 `request_params`로 요청 본문에 실을 매개변수를 내고, 트레이스의 `llm_params_json`이 그것을 칸마다 남긴다([플레이그라운드](playground.md) 「저장소 변경 (D-10 확장)」). `complete`는 이 값과 같은 매개변수를 보내야 하므로 구현은 본문과 이 값을 한 함수에서 만든다.

## 준비 운전 (D-54)

LM Studio·Ollama 같은 자체 서버는 쓰지 않는 모델을 내린다(TTL). 내려 간 뒤 첫 정리 요청은 모델을 올리느라 수 초(관찰 8.4초) 걸려 제공자별 시간 제한(2초)에 끊기고 원문이 입력된다. 그래서 녹음을 시작할 때 그 발화가 부를 자체 서버에 짧은 요청을 먼저 보내, 말하는 동안 모델을 올린다([D-54](../../adr/d-54-llm-warm-up-at-recording-start.md)).

- 대상: 이번 발화의 정리 체인(아래 「체인과 폴백」과 같은 체인: 프로필의 `llm.chain`, 없으면 `llm.chain`) 맨 앞 칸이 `openai_compatible`이고 `api_key`가 없을 때 그 제공자 하나. 맨 앞이 API(`anthropic`, 키 있는 `openai_compatible`)거나 프로필 정리가 꺼졌거나(`llm.enabled: false`) 체인이 비었으면 보내지 않는다. 판정은 runtime `Assembly::warm_up_target`이다.
- 요청: `OpenAiCompatibleLlm::warm_up`이 `POST {base_url}/chat/completions`에 정리 요청과 같은 `model`, 고정 내용(`Hi`)의 user 메시지 하나, `max_tokens: 1`, `stream: false`를 보낸다. `temperature`·`reasoning_effort`는 싣지 않는다. 받아쓴 내용·사전·프롬프트가 없다. 응답은 성공 상태이고 JSON인지만 보고 버린다. 키가 있으면 `Authorization`을 싣지만 runtime은 키 없는 제공자에만 부른다. `AnthropicLlm`은 trait 기본 구현이라 보내지 않는다.
- runtime `Assembly::warm_llm(profile)`이 따로 띄우고 결과를 기다리지 않는다. 시간 제한이 없고([D-60](../../adr/d-60-cleanup-waits-for-the-warm-up.md), 연결 시간 제한 3초만 둔다 — 아래) 정리 요청의 `timeout_ms`·`budget_ms`·체인과 섞지 않는다. 녹음을 취소해도 끝까지 두고, 끊기는 것은 그 준비 운전을 기다리던 발화가 취소됐을 때뿐이다(아래). 같은 제공자의 준비 운전이 돌고 있으면 겹쳐 보내지 않는다(구성 하나 안에서).
- 정리는 준비 운전을 기다린다(D-60): 정리 체인 맨 앞 제공자의 준비 운전이 아직 돌고 있으면 정리 요청은 그것이 끝날 때까지(성공이든 실패든) 시간 제한 없이 기다린 뒤 보낸다. 기다린 시간은 그 칸의 `timeout_ms`·발화 예산 `budget_ms`에 넣지 않는다(아래 「체인과 폴백」). 기다리는 동안 알약은 「모델 불러오는 중」이다([플로팅 UI](floating-ui.md) 「상태와 화면」). 정리를 부르지 않는 발화(짧은 발화 등)와 준비 운전이 돌고 있지 않은 발화는 기다리지 않는다. 기다리는 동안 `cancel`은 그 발화를 취소하고, 그 준비 운전 요청도 끊는다 — 멈춘 요청을 놓아 다음 녹음이 새 연결로 다시 시도하게. 준비 운전 요청은 연결 시간 제한 3초를 둔다(`talkloft_llm::CONNECT_TIMEOUT`, D-55 원격 STT와 같다). 꺼진 원격 자체 서버면 곧 실패하고 정리는 평소대로 간다. 연결된 뒤의 응답(모델 올리기)에는 제한이 없어, 연결은 받고 응답하지 않는 서버 앞에서는 `cancel`할 때까지 기다린다. 정리 요청 자체의 클라이언트는 바꾸지 않는다(칸의 `timeout_ms`가 자른다). 자리: runtime `Assembly::warm_up_running`(`WarmUpRunning`), core `Trace::run_llm_when_ready`, 앱 `LlmSource::warming`.
- 준비 운전은 트레이스·발화 기록에 남기지 않는다. 로그는 `debug` 한 줄(제공자 ID, 끝남·실패·끊김, 실패면 오류 분류, 걸린 시간)이다. 정리가 실제로 기다렸으면 `info` `llm waited for warm-up`(발화 ID·기다린 밀리초)이 남는다. 기다릴 준비 운전이 없던 발화에는 남지 않는다.
- 데스크톱 앱 `Dictation::start`가 녹음이 실제로 시작된 뒤(「dictation started」 로그 다음) `LlmSource::warm`으로 이번 프로필을 넘겨 부른다(`ConfiguredLlm` → `Assembly::warm_llm`, 작업 핸들은 버림). 녹음을 시작하지 못했거나(`NotStarted`) 미리보기 패널이 열려 녹음을 거절했으면 부르지 않는다. `retry_last`는 부르지 않는다.

## 체인과 폴백

LLM은 설정에 적힌 제공자 순서(`chain`)대로 시도한다. STT는 발화의 방식(프로필 `stt.mode`, 없으면 기기 `stt.mode`)이 정하는 체인을 쓴다(아래 「STT 방식과 체인」). LLM 체인 끝에는 항상 `raw`(사전 치환까지만 한 원문)가 붙어 있어, 어떤 경우에도 무언가는 입력된다.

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

- 타임아웃은 두 단계다. 제공자별 `timeout_ms`(기본 2000ms)와, 키를 뗀 뒤부터 잰 발화 전체 예산 `budget_ms`(기본 3500ms). 체인 맨 앞 제공자의 준비 운전을 기다린 시간은 둘 다에 넣지 않는다 — 예산은 키를 뗀 시각에 기다린 시간을 더한 때부터 잰다(위 「준비 운전 (D-54)」, D-60). 칸마다 둘 중 이른 마감을 쓴다. 예산이 남지 않으면(정확히 0 포함) 남은 제공자를 부르지 않고 `raw`로 간다. 건너뛴 제공자도 시도 목록에 `skipped_budget`으로 남는다.
- 「키를 뗀 시각」은 단축키 스레드가 뗌을 받은 순간이고, 앱이 `RecordingSession::finish_at` 으로 넘긴다. 앱은 키 이벤트를 받자마자 불러야 예산이 정확하다.
- `retry_last`(다시 처리)의 예산은 다시 전사가 끝난 때부터 잰다. 누른 시각부터 재면 긴 녹음은 다시 전사만으로 예산을 다 써 정리를 받지 못한다. 다시 처리는 대개 정리를 다시 받으려고 누른다. 지연 기록(`latency_ms`)의 기준은 누른 시각 그대로다.
- 폴백 사유(`llm_skipped_reason`)는 예산이 끝나 부르지 못한 칸이 남았으면 `fallback_budget`, 체인이 비었으면 `fallback_no_provider`, 아니면 마지막으로 시도한 제공자의 오류 분류(`fallback_<분류>`)다.
- 성공 기준(키를 뗀 뒤 1~2초)은 폴백 없이 첫 제공자가 처리한 경우에 적용한다(평가 지표는 p90). 폴백이 일어난 발화는 `budget_ms`를 넘지 않는 것만 보장하고, 폴백 비율을 따로 측정한다.
- 이 기기 모델 칸 안에서는 `engine_supervisor`의 GPU → CPU 재시도가 먼저 돈다. 체인의 모든 칸이 실패한 조각이 있으면 오류 알림만 하고 입력하지 않는다(STT 체인 끝에는 `raw`가 없다).
- STT 칸의 시간 제한은 제공자별 `stt.providers.<id>.timeout_ms`이고, 없으면 종류별 runtime 기본값이다: `transcribe_cpp` 60초(D-28), 원격 종류(`openai_compatible`·`deepgram`·`elevenlabs`) 10초(D-55·D-73)([설정](config.md) 「config.yaml」). 시간 제한은 앱의 받아쓰기 흐름이 녹음을 시작할 때의 설정으로 붙인다. STT에는 발화 예산이 없다. 넘기면 그 칸은 `Timeout`이다. 로컬 엔진이면 워커를 끝낸다(아래 「동시성과 취소」).
- 한 조각이라도 STT가 실패하면 발화 전체를 입력하지 않는다. 녹음 중 오디오 입력이 끊기면(`AudioError`), 그때까지 전사에 성공한 조각이 하나 이상이면 그 텍스트로 처리(사전 치환, LLM 정리, 입력)를 이어 간다. 조각이 하나도 나오기 전에 끊기면 실패다. 성공한 조각의 텍스트가 모두 비면 이어 간 결과가 무음이라 `empty`다(D-30). 끊긴 것은 트레이스 `stt_params_json.audio_error`에만 남고, 사용자에게 따로 알리지 않는다(D-35). 입력 상태(`status`)는 입력 결과를 따른다.
- 전사 결과가 비면(무음) 입력하지 않고 기록의 `status`를 `empty`로 남긴다.
- 어떤 제공자가 처리했는지와 폴백 사유는 기록(D-10)에 남긴다. LLM은 `llm_attempts_json`·`llm_skipped_reason`, STT는 조각마다 처리한 제공자·모델(`chunks_json`)과 실패한 시도와 그 조각 번호(`stt_params_json.failed_attempts`의 `chunk`)다. `utterance.stt_provider`·`stt_model`과 모델 출처·실은 용어(`stt_params_json`)는 마지막으로 성공한 조각의 것이다.

### 미리보기 패널의 지시 수정 (D-92)

전체 내용 수정과 선택영역 수정([플로팅 UI](floating-ui.md) 「음성 수정」)은 명령 방식과 같은 제공자를 부른다(프로필 `command_chain` → `chain` → `llm.chain`). 시간 제한만 다르다.

| 설정 | 기본값 | 뜻 |
| --- | --- | --- |
| `llm.edit_timeout_ms` | 15000 | 칸 하나의 제한. 제공자의 `timeout_ms` 는 쓰지 않는다 |
| `llm.edit_budget_ms` | 30000 | 수정 하나의 예산. `llm.budget_ms` 는 쓰지 않는다 |

- 예산은 받아쓰기가 끝난 때부터 잰다. 말이 길어 받아쓰기가 늦어도 고칠 시간이 줄지 않는다.
- 프로필은 지금 글을 만든 정리 결과의 것이다. 다시 정리로 바꿨으면 바꾼 프로필이다. 값은 지금 설정에서 읽고, 그 프로필이 지워졌으면 결과를 만든 때의 구성을 쓴다.
- 체인이 모두 실패해도 `raw` 로 가지 않는다. 글을 그대로 두고 까닭을 보인다.
- 다시 녹음과 커서에 추가는 받아쓰기라 위 「체인과 폴백」의 시간 제한을 쓴다.

⚠ **릴레이를 거치면 릴레이가 먼저 끊을 수 있다.** 제공자가 릴레이의 게이트웨이(`openai_compatible`, `base_url` 이 릴레이의 `/v1`)면 릴레이가 LLM 업스트림마다 자기 `timeout_ms`(없으면 2초)로 요청을 끊는다(`apps/relay/src/gateway.rs` 의 `complete`). 앱의 제한은 릴레이에 전해지지 않아, 긴 글의 수정은 15초가 되기 전에 실패한다. 글은 바뀌지 않는다.

- 피하는 법: 관리자 콘솔의 「시간 제한(ms)」이나 `relay.yaml` 의 그 LLM `timeout_ms` 를 늘린다(예: 15000). 게이트웨이와 통합 처리의 받아쓰기도 그 LLM 이 답하지 않을 때 그만큼 더 기다릴 수 있다.
- 제공자를 앱에서 바로 부르면 이 제한이 없다.

### STT 방식과 체인 (D-55)

발화의 STT 체인은 그 발화의 방식(프로필 `stt.mode`, 없으면 기기 설정 `stt.mode`), 그 발화의 원격(프로필 `stt.remote`, 없으면 기기 설정 `stt.remote`, D-73), 그 발화의 「이 기기 모델」(프로필 `stt.provider`, 없으면 `stt.default`)로 정한다.

| `stt.mode` | 체인 |
| --- | --- |
| `local` (내장 기본값) | `[이 기기 모델]` |
| `remote_first` | `[stt.remote, 이 기기 모델]`. 이 기기 모델을 쓸 수 없으면(받지 않음·검증 안 됨·카탈로그에 없음·파일 없음) `[stt.remote]` |
| `remote_only` | `[stt.remote]` |

```mermaid
sequenceDiagram
    participant T as StreamingTranscriber
    participant R as remote (원격)
    participant L as local (이 기기)
    T->>R: 조각 1 (시간 제한 10초)
    R--xT: Unavailable / Timeout
    T->>L: 조각 1 (처음이면 모델을 올린 뒤)
    L-->>T: 텍스트
    Note over T: 이 발화의 남은 조각은 remote 를 건너뛴다
    T->>L: 조각 2
    L-->>T: 텍스트
```

- 폴백은 조각 단위다. 한 조각에서 칸이 실패하면(`Cancelled` 제외) 그 조각을 다음 칸으로 보낸다. 실패한 칸은 그 발화(녹음 세션 하나)의 남은 조각에서 건너뛴다. 건너뛴 칸은 시도 목록에 넣지 않는다. 다음 발화는 다시 맨 앞부터다. 건너뛰는 기억은 `StreamingTranscriber`가 세션마다 가진다(체인 객체에 두지 않는다 — 평가처럼 체인 하나를 여러 발화가 쓰는 곳에서 새지 않게).
- 다음 조각의 문맥 프롬프트는 어느 칸이 받아썼든 지금까지 이은 텍스트다.
- 경로 이름: 받아쓰기 흐름은 `Assembly::stt_provider_name(profile)`이 낸 문자열 하나를 `SttSource::chain`에 넘기고 프로필은 넘기지 않는다. 그래서 그 문자열이 그 발화의 경로를 담는다(D-55).

    | 방식 | 경로 이름 | 예 |
    | --- | --- | --- |
    | `local` | 이 기기 모델 ID | `local` |
    | `remote_first` | `<원격 ID>><이 기기 모델 ID>` | `remote>local-whisper-large-v3-turbo` |
    | `remote_only` | 원격 ID | `remote` |

    - `Assembly`가 구성을 만들 때 기본(프로필 없음)과 프로필마다 경로 이름을 만들어 두고, `stt_provider_name`은 그것을 빌려 준다(반환 타입 `&str`).
    - 경로 해석(`Assembly::stt_route`)은 그 이름의 STT 제공자가 있으면 그 하나, 없으면 `>`로 나눠 앞이 `openai_compatible`이고 뒤가 `transcribe_cpp` STT 제공자인 자리를 찾는다. 이름만으로 풀리므로 받아쓰기 흐름이 쥔 구성과 해석하는 구성이 달라도 같은 칸이 나온다. 풀리지 않으면(제공자가 사라짐) 「없는 제공자」로 녹음을 시작하지 않는다.
    - 원격 경로 이름이 어떤 STT 제공자 ID와 글자까지 같으면 설정 검증이 오류로 거부한다([설정](config.md) 「config.yaml」 규칙).
    - 경로 이름은 받아쓰기 흐름의 로그 줄(`provider`)에만 나타난다. 트레이스·발화 기록은 칸의 제공자 ID다.
- 체인을 만드는 것은 runtime(경로 해석이 원격 제공자와 이 기기 모델 이름을 내고, 시간 제한은 `Assembly::stt_chain`)과 데스크톱 앱의 `SttSource` 구현(`EngineStt`, 이 기기 칸을 올라가 있는 모델이나 첫 전사 때 올리는 것으로 채운다)이다. 받아쓰기 흐름이 칸마다 시간 제한을 다시 건다(`timed_chain`).
- 그 발화의 경로가 원격을 쓰면 이 기기 모델이 없어도 녹음을 시작한다. 이 기기 칸은 처음 부를 때 모델을 올린다([모델 관리](models.md) 「올리기와 준비 운전」).
- `retry_last`(다시 처리)도 지금 설정의 방식으로 체인을 만든다. 원격을 쓰면 오디오를 다시 보낸다.
- 원격 칸은 원격 종류(`openai_compatible`·`deepgram`·`elevenlabs`) 어느 것이든 된다. 경로 해석의 `>` 앞도 원격 종류다(D-73).
- 공통 코어(D-73): 경로 이름 만들기·경로 해석·칸 풀기(`SttSlots { remote, local }`)·원격 제공자 만들기·키 읽기·시간 제한·원격 연결 확인·전송 표시(`SttDisclosure`)는 `talkloft-host` 에 있다. 데스크톱 `EngineStt` 는 `SttSlots` 의 이 기기 칸만 채운다(올리기·필요할 때 올리기·되돌리기·트레이 준비 상태·플레이그라운드 보유는 셸에 남는다). Android 는 이 기기 칸이 없는 `RemoteSttSource` 를 쓴다: `remote_first` 는 원격만, `local` 은 `NotReady { reason: no_local_stt }` 로 녹음을 시작하지 않는다.
- 원격 둘 이상을 잇는 체인과 서버 상태 확인은 기기가 하지 않는다(규칙 11). 릴레이의 업스트림 묶음이 맡는다 — 기기는 릴레이 게이트웨이 주소를 `openai_compatible` 원격 하나로 쓴다([D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md)).

## 동시성과 취소

- core는 tokio 위에서 돈다. 로컬 STT는 엔진 워커 프로세스가 하나라 조각을 순서대로 처리하는 큐 하나로 충분하다.
- 녹음 세션마다 `CancelToken` 하나를 만들어 STT 큐, LLM 호출, 붙여넣기 대기까지 전달한다. LLM은 HTTP 요청을 버린다.
- 로컬 STT 취소는 엔진 워커를 끝낸다(D-30). 세션 취소와 체인의 칸 시간 제한 모두 그렇다. 멈춘 GPU 커널은 협조적 취소로 멈추지 못하기 때문이다. 다음 전사를 위해 모델을 다시 올리고, 처음 올릴 때와 같은 준비 운전을 한다([모델 관리](models.md) 「올리기와 준비 운전」). 협조적 취소(워커 안 transcribe-cpp `CancelToken`)는 들이지 않는다. 평가에서 STT 시간 제한이 한 번도 걸리지 않았다([D-13](../../adr/d-13-chunking.md)). 실제 사용에서 `Timeout`이 나오면 다시 본다.
- 붙여넣기 약속을 게시하기 직전부터 붙여넣기 키를 보낼 때까지(수 ms) 온 취소는 무시하고 붙여넣기를 마친다(D-31). 게시 뒤에도 취소를 보고 바로 복원하려면 Windows 클립보드 펌프 스레드에 「바로 복원」 경로가 새로 필요하다.
- 체인은 칸마다 세션 토큰의 자식 토큰을 제공자에게 넘기고, 그 칸이 끝나면(성공·실패·타임아웃·예산 초과·취소 모두) 자식 토큰을 켠다. 그래서 블로킹 제공자는 그 토큰을 보면 타임아웃·예산 초과도 받는다. 자식만 켜지므로 세션과 다음 칸에는 영향이 없다. 체인은 제공자가 취소를 무시해도 기다리지 않고 끊는다.
- 제공자 객체는 설정을 다시 읽을 때 새로 만들고 `Arc`로 교체한다. 진행 중인 발화는 시작할 때의 제공자를 끝까지 쓴다.
- API 키는 체인(`llm.chain`, 프로필 `llm.chain`·`llm.command_chain`, 원격을 쓰는 STT 경로(기기 방식과 프로필마다, 꺼진 프로필 포함)가 가리키는 원격 — 프로필 `stt.remote`, 없으면 기기 `stt.remote`(D-73, `ConfigSet::stt_remotes_in_use`))에 든 제공자의 것만 시작·다시 읽기 때 읽는다(macOS는 쓰지 않을 항목 때문에 키체인 허락을 묻지 않게). 키를 못 얻은 제공자도 키 없이 만들어 두고 호출 때 `Auth`로 넘어가며, 앱은 시작·다시 읽기 결과의 키 문제 목록으로 한 번 알린다. 빈 키는 없는 것으로 본다. 체인에 없는 제공자는 이름으로 부를 때(평가 도구 등) 그때 만든다.
- 프로필마다 이 기기 모델이 다를 수 있다. 로컬 엔진은 모델 하나만 올려 두므로, 모델 교체 정책은 [단축키와 프로필](hotkeys-profiles.md#프로필마다-다른-stt-모델을-쓸-때)을 따른다. 원격 칸은 조각 요청이 서로 기다리지 않지만, 조각은 큐 하나에서 순서대로 보낸다(문맥 프롬프트가 앞 조각 결과를 쓴다).

## 2단계에서 바뀌는 것

- 클라우드 STT 는 `deepgram`·`elevenlabs` 를 더했고 프로필마다 원격 서버(`stt.remote`)를 고를 수 있다([D-73](../../adr/d-73-cloud-stt-and-shared-routing.md)). trait은 그대로다.
- 모델 릴레이, 원격 둘 이상을 잇는 라우팅·상태 확인(릴레이 업스트림), Opus 업로드(릴레이만)는 [D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md) 다. 통합 처리는 core `PipelineProvider` 로 STT·LLM 체인 대신 쓰고(구현 `RelayPipeline` 은 `talkloft-llm`), 실패하면(`Timeout`·`Unavailable`·`Auth`·`InvalidOutput`) 그 발화의 메모리 조각을 기기 단계별 체인으로 처음부터 한다. 릴레이 안에서 LLM 만 실패해 `raw` 로 끝난 것은 정상 결과다. 선택 텍스트 명령 방식은 늘 단계별이다. 릴레이 게이트웨이를 `openai_compatible` 로 쓰면 키가 있는 제공자라 준비 운전(D-54)이 기기에서 나가지 않는다. 릴레이의 프록시 규칙은 제공자와 다르다: `RelayPipeline` 과 릴레이 연결 확인은 주소의 스킴이 `http` 이거나 호스트가 루프백이면 프록시를 쓰지 않는다([D-96](../../adr/d-96-relay-proxy-bypass.md), 동기화와 같은 규칙). 게이트웨이를 `openai_compatible` 로 쓰는 요청은 위 LLM 제공자의 규칙을 따른다: 키가 릴레이 토큰이면 루프백과 사설망 `http` 주소에서 프록시를 쓰지 않는다([D-97](../../adr/d-97-gateway-provider-proxy.md)). 설계는 [모델 릴레이와 통합 처리](relay.md).
- UniFFI로는 trait이 아니라 세션 단위 API(녹음 시작, 오디오 공급, 종료, 결과 이벤트)만 노출한다. 겉면은 `talkloft-ffi` 의 `DictationSession` 이다: 호스트가 PCM 을 밀어 넣고(`feed`), 조각 나누기·STT 체인·정리·출력 검사·기록은 데스크톱과 같은 core 경로를 지나 결과 하나를 낸다. Android 첫 판의 STT 는 원격뿐이고(이 기기 칸 없음), 통합 처리(`PipelineProvider`)도 같은 겉면 뒤에서 조립만 바꾼다([D-72](../../adr/d-72-android-ffi-boundary.md)).
