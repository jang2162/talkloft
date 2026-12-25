# D-29 LLM 요청 매개변수와 출력 검사 기준

- 상태: 확정 (2026-10-15). [D-12](d-12-cleanup-prompt.md)를 보완한다. 「`temperature` 0」 줄과 「영어 용어 30% 이상 누락」의 경계를 이 문서가 정한다. [D-10](d-10-storage-schema.md)(`llm_skipped_reason` `disabled`)을 보완한다. [D-95](d-95-anthropic-thinking-off.md)에서 보완(Claude Haiku 5.5 는 `thinking` 을 끄고, 추론이 켜질 수 있는 모델은 `max_tokens` 에 여유를 더함).
- 설계: [docs/guides/design/cleanup-prompt.md](../guides/design/cleanup-prompt.md) 「요청 구성」·「출력 검사」, [docs/guides/design/providers.md](../guides/design/providers.md) 「LLM 제공자」, [docs/guides/design/config.md](../guides/design/config.md) 「config.yaml」

## 결정

- `temperature` 0은 받는 제공자에만 보낸다. 표본 추출 매개변수를 거부하는 모델에는 생략한다.
- 추론 정도는 설정 선택 필드로 정한다: `anthropic` 제공자의 `effort`(`low` … `max`), `openai_compatible` 제공자의 `reasoning_effort`. 생략하면 보내지 않는다.
- 트레이스의 `llm_params_json`에는 제공자가 실제로 보낸 매개변수만 남긴다.
- `max_completion_tokens`는 D-07(API LLM 기본 제공자)에서 OpenAI 추론 모델을 고를 때 정한다.
- 출력 검사의 영어 용어 보존 기준은 빠진 비율이 30%를 「넘으면」 `InvalidOutput`이다. 정확히 30%는 통과한다.
- 프로필이 LLM을 끈(`llm.enabled: false`) 발화의 `llm_skipped_reason`은 `disabled`다.
- 출력 검사 기준값(스타일별 길이 비율 범위, 용어 손실 30%)은 앱 내장값만 둔다. 평가 도구는 명령줄 인자로 바꿔 돌린다. D-12 기준값 평가가 끝나면 고른 값을 내장값으로 고정한다.
- `talkloft traces show --prompt`의 「LLM에 보낸 요청」은 프롬프트 버전·LLM 입력·요청 매개변수·few-shot ID로 재구성해 보인다. 요청 원본 열은 두지 않는다. few-shot 본문은 로드맵 7단계에서 다시 본다.

## 근거

- Claude 4.7 이후 모델(Opus 5·5.5, Sonnet 5·5.5, Fable 등)은 기본값이 아닌 `temperature`를 보내면 400으로 거부한다. OpenAI 추론 모델(o·gpt-5 계열)도 1이 아닌 `temperature`를 거부한다. 거부하는 모델에 보내면 정리 단계가 늘 실패한다.
- Sonnet 5 이후는 `thinking`을 생략하면 추론이 켜지고, 기본 로컬 모델 `qwen3:8b`(Ollama)도 기본으로 추론한다. D-06·D-07 평가가 추론 켜진 상태로 지연을 재면 결과가 무의미하므로 평가 전에 정한다.
- 트레이스가 보내지 않은 값을 기록하면, 다시 돌리기와 원인 분석이 실제와 다른 요청을 본다.
- 30% 경계는 어차피 평가로 조정할 기준값이라, 이미 그렇게 동작하는 코드와 설계 문서 쪽(「넘으면」)으로 맞춘다.
- 「건너뜀」과 「꺼짐」을 나눠야 통계·트레이스에서 짧은 발화로 건너뛴 것과 사용자가 끈 것을 가를 수 있다.
- 기준값을 사용자가 바꿀 일은 아직 없다. 설정 키를 열면 검증·문서·이전 판 호환이 따라온다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| 매개변수 문제를 D-07 결정 때 한꺼번에 정한다 | D-06·D-07 평가가 그 전에 돌아야 한다 |
| 용어 보존 경계를 「이상」으로 하고 코드와 설계 문서를 고친다 | 평가로 조정할 값이라 지금 고칠 이득이 없다 |
| 꺼진 프로필의 `llm_skipped_reason`을 비워 둔다 | 「건너뜀」과 「꺼짐」을 가를 수 없다 |
| 출력 검사 기준값을 `config.yaml`의 `llm.guard`로 연다(검증 포함) | 사용자가 바꿀 일이 생기면 그때 연다 |
| `utterance`에 `llm_request_json` 열을 더한다(스키마 판 2) | 재구성으로 같은 것을 볼 수 있다. few-shot은 7단계 기능이다 |
