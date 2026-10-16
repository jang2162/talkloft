# D-30 VAD 조각 나누기의 자리, 로컬 STT 취소, 무음·끊긴 녹음

- 상태: 확정 (2026-10-15). [D-08](d-08-provider-interface.md)을 보완하고, D-08 「결정」 둘째 항목 가운데 VAD 조각 나누기를 core 오케스트레이터가 맡는다는 부분을 대체한다. [D-10](d-10-storage-schema.md)(`utterance.status` `empty`)을 보완한다. [D-35](d-35-eval-reasoning-cut-recording.md)에서 보완(끊긴 녹음은 알리지 않음)
- 설계: [docs/guides/design/providers.md](../guides/design/providers.md), [docs/guides/design/models.md](../guides/design/models.md) 「올리기와 준비 운전」, [docs/guides/design/storage.md](../guides/design/storage.md) 「`utterance`」

## 결정

- VAD 조각 나누기(쉼·최대 길이)는 `talkloft-audio`가 하고, `AudioSource`가 녹음 하나를 순서 있는 조각 스트림으로 낸다. core는 조각을 받아 전사와 앞 조각 문맥 이어 붙이기를 맡는다.
- 로컬 STT 취소는 엔진 워커를 끝낸다. 세션 취소와 체인의 칸 시간 제한 모두 그렇다. 다음 전사를 위해 모델을 다시 올린 뒤 준비 운전을 한다.
- 무음 발화(전사 결과가 빔)는 입력하지 않고 `utterance.status`를 `empty`로 기록한다.
- 녹음 중 오디오 입력이 끊기면, 전사에 성공한 조각이 하나 이상일 때 그 텍스트로 처리(사전 치환, LLM 정리, 입력)를 이어 간다. 한 조각이라도 STT가 실패하면 지금처럼 발화 전체를 입력하지 않는다.

## 근거

- core trait `AudioSource`는 이미 「VAD로 자른 조각」을 낸다. 조각 나누기를 core로 올리면 Handy 코드가 core로 갈라져 들어간다. 평가(`talkloft eval --realtime`)는 runtime이 audio를 넣어 주면 앱과 같은 코드를 쓴다.
- 멈춘 GPU 커널은 협조적 취소로 멈추지 못하므로 워커를 끝내는 길은 어차피 필요하다. 다시 올린 직후 첫 전사는 느리다(whisper-small Metal에서 0.3~0.9초, 큰 모델은 더 길다). 처음 올릴 때와 같은 준비 운전으로 그 몫을 다음 발화 앞으로 당긴다.
- 무음 발화를 `failed`로 기록하면 실패 통계에 섞인다.
- 오디오가 끊긴 발화에서 사용자는 이미 말했고 앞 조각 텍스트가 있다. 버리는 것보다 남기는 쪽이 규칙 10(어떤 실패에도 무언가는 입력되거나 클립보드에 남는다)에 가깝다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| `ChunkSegmenter`와 VAD trait을 core로 올린다 | 순수 Rust라 가능하지만 Handy 코드가 core로 갈라져 들어간다 |
| 협조적 취소를 먼저(프로토콜 취소 신호 → 워커 안 transcribe-cpp `CancelToken`) 하고, 기한 안에 안 끝나면 워커를 끝낸다 | Handy 코드에서 갈라지는 변경이다. 필요한지는 D-13 평가에서 시간 제한 빈도와 다시 올리는 시간을 재서 본다 |
| 무음 발화를 기록하지 않는다 | 사용자가 단축키를 누른 사실과 걸린 시간이 남지 않는다 |
| 무음 발화를 `failed`로 둔다 | 실패 통계에 섞인다 |
| 오디오가 끊기면 앞 조각까지 버린다 | 위 근거 넷째 |

## 확인할 것

- D-13 평가에서 로컬 STT 시간 제한이 얼마나 자주 걸리는지와 다시 올리는 시간. 잦거나 길면 협조적 취소를 다시 검토한다.
