# D-08 STT·LLM 제공자 인터페이스

- 상태: 확정 (2026-10-09). [D-28](d-28-profiles-dictionary-stt-timeout.md)(STT 시간 제한)·[D-30](d-30-recording-pipeline.md)·[D-54](d-54-llm-warm-up-at-recording-start.md)(LLM 준비 운전)·[D-55](d-55-remote-stt-and-stt-chain.md)(원격 STT 제공자와 STT 방식·체인, 「STT는 프로필마다 제공자 하나」를 대체)에서 보완. 「결정」 둘째 항목 가운데 VAD 조각 나누기를 core 오케스트레이터가 맡는다는 부분은 D-30으로 대체됨(조각 나누기는 `talkloft-audio`)
- 설계: [docs/guides/design/providers.md](../guides/design/providers.md)

## 결정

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

## 세부 판단

- trait은 `async-trait` 크레이트로 정의한다. 체인이 `Vec<Arc<dyn LlmProvider>>`처럼 동적 디스패치를 써야 하는데, Rust 기본 async trait은 아직 `dyn`으로 쓰기 불편하다.
- 시간 예산: 제공자별 `timeout_ms` 기본 2000ms, 발화 전체 `budget_ms` 기본 3500ms. 성공 기준(키를 뗀 뒤 1~2초)은 폴백 없는 정상 경로의 p90에 적용한다. 폴백이 일어난 발화는 예산 안에 끝나는 것만 보장하고, 폴백 비율을 따로 측정한다. 기본값은 평가 세트(D-14)로 다시 조정한다.
- 프로필마다 STT·LLM 제공자를 다르게 지정할 수 있다([D-16](d-16-hotkeys-profiles.md)).
