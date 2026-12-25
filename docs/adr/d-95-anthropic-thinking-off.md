# D-95 Claude Haiku 5.5 정리는 추론을 끈다

- 상태: 확정 (2026-12-20). 코디네이터 판단이고 사용자가 바꿀 수 있다. [D-29](d-29-llm-params-guard.md)·[D-35](d-35-eval-reasoning-cut-recording.md)를 보완한다. 추론을 설정의 `effort` 로만 줄이고 `thinking` 은 보내지 않던 것을, 끌 수 있다고 확인한 모델에서 끄는 것으로 바꾼다.
- 설계: [docs/guides/design/providers.md](../guides/design/providers.md) 「LLM 제공자」, [docs/guides/design/cleanup-prompt.md](../guides/design/cleanup-prompt.md) 「요청 구성」

사용자 기록에서 짧은 발화의 정리가 `truncated` 로 실패했다. Claude Haiku 5.5(D-07 의 기본 API 모델)는 요청에 `thinking` 이 없으면 추론을 켜고, 추론 토큰도 `max_tokens` 에 든다. 앱의 `max_tokens` 는 답 길이만 보고 「입력 추정의 2배 + 64」로 잡으므로, 추론이 이를 다 쓰면 답이 나오기 전에 끊긴다.

| 기록 | 받아쓴 길이 | 출력 토큰 | 걸린 시간 |
| --- | --- | --- | --- |
| 성공한 정리의 예 | 76자 | 77 | |
| `truncated` 4건 | 51~80자 | 상한 214~298 을 다 씀 | 1.6~1.8초 |

4건 가운데 하나는 `effort: low` 였다. 다시 볼 때는 기록의 `llm_attempts_json` 에서 `truncated` 를 찾고 `llm_params_json` 의 `max_tokens` 와 견준다.

## 결정

1. **Haiku 5.5 에는 `thinking: {"type":"disabled"}` 를 보낸다.** `effort` 가 없거나 `low`·`medium`·`high` 일 때다. `max_tokens` 는 그대로 둔다. 이 모델은 `xhigh`·`max` 와 함께 끄면 400 을 내므로 그때는 보내지 않는다.
2. **추론이 켜질 수 있는 요청에는 `max_tokens` 에 1024 를 더한다.** 위에서 끄지 않았고 `temperature` 를 받지 않는 모델이다. `xhigh`·`max` 의 Haiku 5.5, Opus 5.5, Sonnet 5.5, 이름을 모르는 새 모델이 든다. 요청하지 않으면 추론하지 않는 모델(Haiku 4.5 등)의 요청은 바꾸지 않는다.
3. **모델은 이름으로 판정하고, 확인한 모델만 끈다.** 판정은 `temperature` 와 같이 `crates/llm/src/sampling.rs` 한 곳이 한다. 끌 수 없는 모델에 보내면 400 이라 정리가 늘 실패한다.
4. **설정은 바꾸지 않는다.** 저장된 `effort` 를 그대로 보낸다. 설정 키도 더하지 않는다. `effort: xhigh` 로 적은 사람의 추론은 켜진 채다.
5. 트레이스의 `llm_params_json` 에는 보낸 `thinking` 과 여유를 더한 `max_tokens` 가 남는다(D-29).

## 근거

- D-12 는 「추론 기능은 끄거나 최소로 한다」고 정했다. 받아쓴 문장을 다듬는 일이고 지연 목표가 1~2초다.
- Haiku 5.5 의 기본값(추론 켜짐, effort `medium`), 추론 토큰이 `max_tokens` 에 드는 것, `disabled` 를 받는 effort 는 Anthropic 문서의 [Thinking](https://platform.claude.com/docs/en/build-with-claude/thinking) 「Configuring thinking」 표와 [Effort](https://platform.claude.com/docs/en/build-with-claude/effort) 「Recommended effort levels」에 있다. 모델을 더할 때도 여기서 확인한다.

## 검토한 대안

| 대안 | 고르지 않은 까닭 |
| --- | --- |
| `max_tokens` 만 올린다 | 잘리기까지 이미 1.6~1.8초가 걸렸다. 더 길게 추론하면 2초 시간 제한(`timeout_ms`)에 걸려 실패의 이름만 바뀐다 |
| `effort` 로만 줄인다 | `effort: low` 에서도 잘렸다. 낮은 effort 는 추론을 줄일 뿐 없애지 않는다 |
| Opus 5·Sonnet 5 도 끈다 | `disabled` 를 받지만 이 앱에서 잘린 기록이 없고 재지 않았다. 여유만 더한다 |
| Sonnet 5.5 에 `between_tools` 를 보낸다 | 위와 같다. 그 모델을 기본으로 고를 때 다시 본다 |

## 대가

- 추론이 켜진 모델은 `max_tokens` 가 답 길이의 상한 노릇을 덜 한다. 답이 길어지면 앞보다 최대 1024 토큰을 더 쓴다. 길이는 core 의 출력 검사가 거른다.
- 여유가 있어도 추론이 켜진 모델은 2초 시간 제한에 걸릴 수 있다. 그 제공자의 `timeout_ms` 를 늘려야 한다.

## 확인할 것

- D-07 의 품질·지연은 추론이 켜진 `effort: low` 로 잰 값이다. 추론을 끈 값은 재지 않았다. 정확도 작업을 다시 열 때 D-07 과 같은 방법으로 잰다.
- 실제 API 로 짧은 발화를 정리해 `truncated` 가 사라졌는지 본다. 시험은 가짜 서버로 요청 본문만 본다.
