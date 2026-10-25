# D-42 STT 요청에서 버린 필드의 로그 수준

- 상태: 확정 (2026-10-25). [D-39](d-39-whisper-no-stt-vocabulary.md)를 보완한다. D-39 「결정」 첫 항목의 「조각마다 경고 한 줄」과 「대가」 셋째 항목을 이 문서가 대체한다.
- 설계: [docs/guides/design/providers.md](../guides/design/providers.md) 「STT 제공자」

## 결정

- `SttChain`이 제공자가 받지 않는 필드(용어 목록, 문맥 프롬프트)를 요청에서 버릴 때 남기는 줄(`provider ignores vocabulary; dropped`, `provider ignores context prompt; dropped`)은 `debug`다.
- 모델 능력으로 영구히 받지 않는 필드는 그 모델을 올릴 때 `info`로 한 번 남긴다(`model takes no vocabulary or context prompt; requests leave them out`, 받는지 여부를 `vocabulary`·`context_prompt` 필드로). Whisper는 용어 목록을 받지 않으므로(D-39) 올릴 때마다 이 줄이 하나 남는다.
- 모델을 올리기 전이라 능력을 모르는 제공자(앱이 첫 전사 때 모델을 올리는 제공자)가 버리는 것도 `debug`다. STT에 실제로 실은 용어는 트레이스 `stt_params_json`의 `vocabulary_len`·`vocabulary_hash`가 남긴다(마지막으로 성공한 조각 기준, D-39).
- 체인이 걸렀어야 할 필드가 엔진까지 온 경우(`TranscribeCppStt`가 받은 요청에 모델이 받지 않는 필드가 있음)는 그대로 `warn`이다. 정상 경로에서는 나오지 않는 이상이다.

## 근거

- 기본 설정(Whisper, `stt.use_vocabulary: true`)에서는 용어 목록이 있는 한 모든 조각이 이 줄을 남겼다. 정상 동작이 `warn`으로 쌓이면 진짜 경고가 묻히고, 로그를 보는 사람이 고장으로 읽는다.
- 「왜 용어가 STT에 실리지 않나」는 조각마다가 아니라 모델마다 한 번 답하면 된다. 기본 로그 수준(`info`)에서도 그 한 줄로 알 수 있다.
- 능력을 모르는 제공자가 버리는 것은 앱이 모델을 올리는 동안 시작한 발화의 첫 조각에서 생기는 설계된 경로다. 모델을 바꿀 때마다 생기므로 `warn`이면 같은 문제가 되돌아오고, 실제로 실은 것은 트레이스가 이미 남긴다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| `warn`을 유지하고 같은 제공자에서 한 번만 남긴다 | 정상 동작을 경고로 남기는 것은 그대로다. 체인은 발화마다 새로 만들어져 「한 번」의 범위를 잡을 곳도 없다 |
| 모든 버림을 `info`로 남긴다 | 조각마다 쌓이는 것은 그대로다 |
| 능력을 모르는 제공자의 버림만 `warn`으로 남긴다 | 체인은 「모른다」와 「받지 않는다」를 가르지 못한다(`SttCapabilities`는 참·거짓뿐이다). 가르려면 능력 타입을 바꿔야 하는데, 트레이스가 실제로 실은 것을 이미 남긴다 |

## 확인할 것

- 시험이 보증하는 것: 체인이 버리는 줄이 `debug`이고 `warn`이 없는 것(`talkloft-core`의 `dropped_fields_are_logged_at_debug`), 받지 않는 필드가 있는 모델만 올릴 때 `info` 한 줄을 남기는 것(`talkloft-engine`의 `unused_request_fields_are_logged_once_at_load`).
- Qwen3-ASR 모델로 받아쓸 때 이 `info` 줄이 나오지 않는지 앱 로그에서 본다(계열 이름이 `whisper`가 아니면 용어를 받는다).
