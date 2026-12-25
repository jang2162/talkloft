# D-35 평가 설정의 추론 매개변수, 끊긴 녹음의 알림

- 상태: 확정 (2026-10-17). [D-12](d-12-cleanup-prompt.md)·[D-14](d-14-evaluation.md)·[D-30](d-30-recording-pipeline.md)을 보완한다. [D-95](d-95-anthropic-thinking-off.md)에서 보완(Claude Haiku 5.5 의 추론은 앱이 끔. 평가 설정에 `effort` 를 적는 것은 그대로).
- 설계: [docs/guides/design/evaluation.md](../guides/design/evaluation.md) 「채점 도구」, [`eval/README.md`](../../eval/README.md) 「실행」, [docs/guides/design/providers.md](../guides/design/providers.md) 「체인과 폴백」

## 결정

- LLM 지연과 결과를 재는 평가 설정(D-06·D-07)에는 쓰는 제공자의 추론 매개변수를 명시한다: `anthropic` 은 `effort`, `openai_compatible` 은 `reasoning_effort` 를 그 모델이 받는 가장 낮은 값으로 적는다. 앱의 기본 설정은 바꾸지 않는다(생략하면 보내지 않는다는 D-29 그대로).
- 녹음 중 오디오가 끊겨 성공한 조각으로 입력할 때(D-30) 사용자에게 따로 알리지 않는다. 끊긴 것은 트레이스 `stt_params_json.audio_error` 에만 남는다.

## 근거

- 기본 설정 그대로면 Claude 5 계열은 모델 기본 effort 로 추론하고, 기본 로컬 모델 `qwen3:8b` 도 기본으로 추론한다. 그 상태로 지연을 재면 D-12 「추론 기능은 끄거나 최소로 한다」의 전제와 어긋나 D-06·D-07 비교가 무의미해진다. 평가 설정에 명시하면 코드에 모델별 `thinking` 분기를 두지 않고 전제를 지킬 수 있다.
- 끊긴 녹음은 드물고, 받은 조각은 이미 입력된다. 알림 문구와 알약 상태 변경은 실제로 자주 생기는지 본 뒤에 정한다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| 끌 수 있는 모델에는 `thinking` 을 끈다 | 모델마다 끄는 방법과 가능 여부가 달라(끌 수 없는 모델도 있다) 갱신 자리가 늘어난다. 평가 설정 명시로 같은 목적을 이룬다 |
| 끊긴 녹음을 입력한 뒤 「녹음이 중간에 끊겨 거기까지 입력했어요」를 알리고, 끊긴 순간 알약을 바꾼다 | 위 근거 둘째 |
