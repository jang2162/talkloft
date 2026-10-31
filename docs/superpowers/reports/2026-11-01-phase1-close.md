# 구현 1단계 마감

- 날짜: 2026-11-01
- 범위: [구현 안내](../../guides/implementation-guide.md) 「1단계 작업과 완료 조건」 14개 작업과 「1단계에서 정할 결정」 6개
- 사용자 결정으로 마감한다. 다음은 로드맵 2단계(용어 처리, [MVP 설계](../../guides/plan/mvp.md) 「단계별 로드맵」)다.

## 마친 것

- 작업 1~14: 판단 기록(이 폴더의 이전 보고)과 [수동 확인 결과](2026-10-31-manual-check-results.md)로 마쳤다. 수동 확인은 49줄 중 18줄 확인, 31줄은 사용자가 넘겼다.
- 평가 세트: 사용자 목소리 50발화(dev 40, holdout 10)를 녹음하고 `verbatim`·`expected`를 채웠다(`eval/manifest.yaml`). 오디오는 저장소 밖에 있다.
- 결정:

| 순서 | 결정 | 결과 |
| --- | --- | --- |
| 1 | STT 모델 | [D-05](../../adr/d-05-stt-model.md) → [D-44](../../adr/d-44-stt-default-qwen3-asr.md): 기본 Qwen3-ASR-1.7B |
| 2 | 조각 나누기 기준 | [D-13](../../adr/d-13-chunking.md): 쉼 400 ms, 최대 조각 12초 |
| 3 | 로컬·API LLM | [D-06](../../adr/d-06-local-llm.md) Gemma 4 E4B, [D-07](../../adr/d-07-api-llm.md) Claude Haiku 5.5 |
| 4 | 출력 검사 기준값 | [D-45](../../adr/d-45-output-guard-thresholds.md): 길이 상한 2.0, 용어 보존은 사전 용어만 |
| 5 | holdout 확인 | 꼬리 지연 p90(정상 경로) 1,557 ms, 체인 폴백·출력 검사 동작 |
| 6 | 기준 사양 | [D-03](../../adr/d-03-hardware.md) → [D-46](../../adr/d-46-hardware-spec.md): macOS 최소 16GB, 권장 24GB |

- 함께 나온 결정: [D-43](../../adr/d-43-qwen-vocabulary-echo.md)(Qwen3-ASR 용어 목록 덤프 지우기), Nemotron 언어 표기 수정(결정 문서 없음, `crates/engine/src/stt.rs`).

## 2단계로 넘기는 것

성공 기준과의 거리가 가장 큰 것부터 적는다. 수치는 고른 조합의 dev 실시간 실행(`eval/reports/final-dev-rt.md`)이다.

| 항목 | 지금 | 목표 | 어디서 |
| --- | --- | --- | --- |
| 영어 용어 정확도(최종) | 56.8% | 95% 이상 | 2단계 용어 처리. STT가 깨뜨린 용어(「텐스트 퀄리」 → TanStack Query)는 사전에 없으면 LLM도 못 되살린다 |
| 말투 등급 유지율 | 72.1% | 98% 이상 | 실제 변화(Haiku가 반말을 합쇼체로)와 채점 부작용(조각 문장을 합치면 짝이 어긋남)이 섞여 있다(D-06 「근거」 정정 문단). 채점을 먼저 고쳐야 수치를 믿을 수 있다 |
| 고쳐 말한 앞말 지우기 | 대부분 남음 | 고친 쪽만 | 3단계 프롬프트 튜닝. Haiku는 이 범주에서 영어 설명을 덧붙여 출력 검사에 걸린다(D-45 「확인할 것」) |
| 출력 검사 누락률 | 재지 못함 | - | 답변을 노린 발화를 늘린 평가 세트(D-45) |

그 밖의 「확인할 것」:

- 16GB Apple Silicon 기기의 지연·메모리 압박과 일괄 처리 전환 조건(D-46, D-13).
- 릴리스 빌드의 STT 워커 메모리(D-46).
- Ollama `gemma4:e4b`가 `reasoning_effort: none`을 받는지와 LM Studio 결과와의 차이(D-06).
- STT `timeout_ms` 값(D-28, D-44).
- OpenAI·Gemini 빠른 소형 등급(D-07), VoiceInk 정리용 모델(D-06).
- transcribe-cpp 0.4로 올릴 때 D-44·D-13 다시 재기.

## 사용자 몫

- 지금 쓰는 앱의 설정은 새 기본값으로 바뀌지 않았다(D-27). 설정 화면에서 STT 모델을 Qwen3-ASR-1.7B로 고르고, 로컬 LLM을 쓰려면 주소를 LM Studio(`http://localhost:1234/v1`) 또는 Ollama로 맞춘다.
