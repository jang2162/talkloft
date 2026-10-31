# D-07 API LLM 기본 제공자

- 상태: 확정 (2026-10-31). [D-14](d-14-evaluation.md)의 평가 세트로 정했다. 사용자 결정으로 Anthropic만 쟀다.
- 설계: [docs/guides/design/config.md](../guides/design/config.md) 「config.yaml」, [docs/guides/design/cleanup-prompt.md](../guides/design/cleanup-prompt.md), [docs/guides/design/evaluation.md](../guides/design/evaluation.md)

## 결정

- API LLM 기본 제공자는 **Anthropic Claude Haiku 5.5**(`claude-haiku-5-5`)다. 앱 기본 설정의 `llm.providers.anthropic-fast`가 이 모델을 가리킨다.
- `effort: low`를 기본 설정에 명시한다([D-12](d-12-cleanup-prompt.md) 「추론은 끄거나 최소로」, [D-29](d-29-llm-params-guard.md)). `timeout_ms`는 2000 그대로다.
- OpenAI·Gemini는 재지 않았다. 기본 설정의 `openai-fast` 예시는 체인 밖에 그대로 두고 모델 이름 자리표시자도 두며, 그 모델은 잰 뒤 새 ID로 정한다.
- 이미 저장된 설정은 바꾸지 않는다([D-27](d-27-settings-store.md)).

## 근거

평가 세트 `dev` 40발화, [D-06](d-06-local-llm.md)과 같은 조건(사전 용어 켬, STT 두 가지).

| LLM | STT | 최종 CER | 용어 정확도(최종) | 말투 등급 유지율 | 폴백 비율 | 출력 검사에 걸린 발화 | LLM 지연 p50 / p90 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Claude Haiku 5.5 (`effort: low`) | Qwen3-ASR-1.7B | 30.6% | 59.1% | 69.6% | 5.0% | 5.6% | 942 / 1,346 ms |
| Claude Haiku 5.5 (`effort: low`) | whisper-large-v3-turbo | 34.0% | 40.9% | 80.3% | 15.0% | 16.7% | 935 / 1,288 ms |
| Gemma 4 E4B (로컬, D-06) | Qwen3-ASR-1.7B | 29.7% | 59.1% | 81.2% | 5.0% | 2.9% | 730 / 1,342 ms |

- LLM 지연 p90이 시간 제한 2초([D-08](d-08-provider-interface.md)) 안이다.
- 최종 CER·용어 정확도는 로컬 Gemma 4 E4B와 같은 수준이고, 말투 등급 유지율은 더 낮다(반말을 존댓말로 바꾸는 경우).
- 체인 첫 칸에 API를 두는 기존 순서는 유지한다. 품질은 로컬과 같지만, 로컬 서버가 없는 기기에서도 정리가 돌고 기기 메모리를 쓰지 않는다. 순서를 바꿀지는 D-03 재검토와 정리 프롬프트 조정 뒤에 다시 본다.
- 표의 값은 각 실행의 `summary.md` 「지표」 표 값이다. 이 결정에 쓴 요약은 [`eval/reports/`](../../eval/reports/)의 `d07-*.md`다.
- 다시 재는 법은 D-06 「근거」와 같고, 제공자는 `type: anthropic`, `model: claude-haiku-5-5`, `api_key: keychain:anthropic`, `effort: low`다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| OpenAI GPT-5.6 Luna | 재지 않았다(사용자 결정). 공개 측정치는 중간 추론 기준 첫 토큰 약 1.1~1.8초라 가장 낮은 추론으로 따로 재야 한다 |
| Google Gemini 3.5 Flash-Lite | 재지 않았다(사용자 결정) |

## 대가

- 받아쓴 글이 Anthropic으로 나간다(녹음은 보내지 않는다). 체인 첫 칸이라 API 키가 있는 기기에서는 발화마다 나간다.
- 정리 품질은 목표에 못 미친다. D-06 「대가」와 같고, 정리 프롬프트([D-12](d-12-cleanup-prompt.md)) 조정의 몫이다.

## 확인할 것

- OpenAI·Gemini의 빠른 소형 등급을 같은 방법으로 재면 `openai-fast` 자리표시자를 채우는 새 결정을 낸다.
- 말투 등급 유지율이 낮은 까닭은 D-06 「근거」의 정정 문단을 본다(정답과 무관, 실제 변화 4발화와 채점 부작용).
