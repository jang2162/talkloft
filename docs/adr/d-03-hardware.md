# D-03 기준 하드웨어 사양

- 상태: 임시 확정 (2026-10-09), [D-46](d-46-hardware-spec.md)으로 대체됨(최소 16GB·권장 24GB, Windows는 D-40 단계에서). STT 모델(D-05)과 로컬 LLM 모델(D-06)이 정해진 뒤 다시 본다.

## 결정

| OS | 최소 사양 |
| --- | --- |
| macOS | Apple Silicon, 통합 메모리 16GB 이상 |
| Windows | NVIDIA GPU VRAM 8GB 이상, 시스템 RAM 16GB 이상 |

## 근거

- 메모리 추정: STT 1~2GB(whisper-large-v3-turbo Q8_0 약 0.9GB, Qwen3-ASR-1.7B Q8_0 약 2.2GB) + 로컬 LLM 4B 4비트 약 3GB, 8B 4비트 약 5~6GB.
- 16GB 맥에서 STT와 8B LLM을 함께 올려도 다른 작업에 쓸 메모리가 남는다.
- Windows는 STT와 LLM을 모두 GPU에 올리는 경우를 기준으로 VRAM 8GB로 잡았다.

## 재검토 조건

- D-05·D-06에서 고른 모델의 실제 메모리 사용량과 지연을 두 OS에서 측정한 뒤, 최소 사양과 권장 사양을 나눌지 정한다.
- 로컬 LLM 없이 API만 쓰는 구성의 최소 사양(STT만 로컬)도 그때 함께 적는다.
