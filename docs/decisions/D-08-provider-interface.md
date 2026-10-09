# D-08 STT·LLM 제공자 인터페이스

- 상태: 검토 중 (2026-10-09)
- 설계: [docs/design/providers.md](../design/providers.md)

## 제안

- STT와 LLM을 각각 `SttProvider`, `LlmProvider` async trait 하나로 둔다. 제공자는 요청 한 건과 결과 한 건만 다룬다.
- VAD 조각 나누기, 앞 조각 문맥 넘기기, 프롬프트 조립, 출력 검사, 폴백은 core 오케스트레이터(`StreamingTranscriber`, `Cleaner`, `SttChain`, `LlmChain`)가 맡는다.
- LLM 구현은 `OpenAiCompatibleLlm`과 `AnthropicLlm` 두 개로 OpenAI, Gemini, Ollama, llama.cpp, LM Studio, OpenRouter를 모두 덮는다.
- LLM 체인 끝에는 항상 `raw`(사전 치환까지 한 원문)가 붙는다. 제공자별 타임아웃과 발화 전체 예산을 함께 둔다.
- LLM 응답은 스트리밍하지 않는다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| 제공자가 스트리밍 세션(녹음 시작~끝)을 직접 다룸 | 원격 API는 조각 단위 요청이 기본이라, 로컬과 원격이 다른 인터페이스가 됨 |
| 여러 LLM 제공자를 묶는 커뮤니티 크레이트 사용 | 필요한 기능이 채팅 완성 하나뿐이고, 타임아웃·취소·오류 분류를 직접 제어해야 함 |
| LLM 응답 스트리밍 | 붙여넣기와 출력 검사 모두 완성된 텍스트가 필요해 이득이 없음 |

## 확인할 것

- `async-trait` 크레이트와 Rust 기본 async trait 중 무엇을 쓸지(`dyn` 호환이 필요해서 지금은 `async-trait`이 단순함).
- `budget_ms` 기본값 4000ms가 성공 기준(키를 뗀 뒤 1~2초)과 맞는지. 폴백이 일어나면 기준을 넘는 것을 허용할지.
