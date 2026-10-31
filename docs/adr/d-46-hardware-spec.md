# D-46 기준 하드웨어 사양: 최소와 권장을 나눈다

- 상태: 확정 (2026-11-01). [D-03](d-03-hardware.md)(임시 확정)을 대체한다. D-03 「재검토 조건」대로 [D-44](d-44-stt-default-qwen3-asr.md)(STT)·[D-06](d-06-local-llm.md)(로컬 LLM)에서 고른 모델의 메모리를 macOS에서 잰 뒤 정했다. 사용자 결정.
- 설계: [docs/guides/design/onboarding.md](../guides/design/onboarding.md) 「STT 모델 추천」, 「정리 방식(LLM)」

## 결정

| 구분 | macOS | 쓰는 구성 |
| --- | --- | --- |
| 최소 사양 | Apple Silicon, 통합 메모리 16GB 이상 | 로컬 STT(Qwen3-ASR-1.7B) + API LLM(Claude Haiku 5.5, D-07) 또는 LLM 없이 |
| 권장 사양 | Apple Silicon, 통합 메모리 24GB 이상 | 로컬 STT + 로컬 LLM(Gemma 4 E4B, D-06) |

- 첫 실행 안내의 STT 추천 기준(16 GiB 이상이면 기본 모델)은 그대로다. 최소 사양이 STT 기준이기 때문이다.
- 첫 실행 안내 「정리 방식(LLM)」에서 로컬 서버를 고르는 기기의 메모리가 24GB 미만이면 「메모리가 권장 사양(24GB)보다 작아 다른 앱이 느려질 수 있다」를 함께 보여 준다. 고르는 것은 막지 않는다.
- Windows 사양은 정하지 않는다. Windows 지원은 [D-40](d-40-defer-windows-support.md)대로 9단계 뒤이고, 그때 같은 방법으로 잰다. D-03의 Windows 줄(VRAM 8GB, RAM 16GB)은 그때까지 참고값이다.

## 근거

2026-11-01, M5 Pro 48GB에서 잰 값. 정점은 `footprint`의 `phys_footprint_peak`이다.

| 구성 요소 | 메모리 | 잰 방법 |
| --- | --- | --- |
| STT 워커, Qwen3-ASR-1.7B Q8_0 | 정점 3.51 GB | `talkloft eval --realtime` dev 40발화 동안 STT 워커 프로세스 |
| STT 워커, whisper-large-v3-turbo Q8_0 (참고) | 정점 1.13 GB | 같은 방법, holdout 10발화 |
| 로컬 LLM, Gemma 4 E4B (LM Studio MLX 4비트·MLP 8비트 혼합) | 6.86 GB | `lms ps`의 올린 크기. Ollama `gemma4:e4b` 받는 크기 6.58 GB |
| 기본 조합(STT + 로컬 LLM) 합계 | 약 10.4 GB | 위 둘의 합, 앱 UI·CLI 본체(수십 MB)는 뺌 |

- 16GB 기기에서 기본 조합을 함께 올리면 macOS와 다른 앱에 5GB 남짓만 남는다. 이 앱의 사용자는 받아쓰는 동안 에디터·브라우저·AI 코딩 도구를 함께 띄우므로 메모리 압박과 스왑이 생길 수 있다고 본다.
- STT와 API LLM만 쓰면 약 3.5 GB라 16GB 기기에서 여유가 있다.
- 지연: 기본 조합(STT Qwen3-ASR-1.7B, 체인 Claude Haiku 5.5 → Gemma 4 E4B)의 꼬리 지연 p90(정상 경로)은 dev 1,667 ms, holdout 1,557 ms로 목표(2초 이하) 안이다(`eval/reports/final-*.md`). 이 기기 기준이다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| 16GB 하나로 유지(D-03) | 로컬 LLM까지 올리면 약 10.4 GB로, D-03의 추정(STT 1~2 GB + LLM 3~6 GB)보다 크다. Gemma 4 E4B가 「4B급 4비트 약 3 GB」 추정의 두 배를 넘는다 |
| 16GB 기기에는 더 작은 로컬 LLM(Qwen3.5 4B, 약 3.4 GB)을 기본으로 | 최종 CER·용어 정확도가 낮고 말투를 자주 바꾼다(D-06). 기기 사양에 따라 기본 모델이 갈리면 평가와 지원이 두 갈래가 된다 |
| 최소 사양을 24GB로 | API LLM이나 LLM 없이 쓰는 16GB 기기를 막을 까닭이 없다 |

## 대가

- 16GB 기기에서 로컬 LLM을 쓰는 사용자는 경고만 받고, 앱이 막지 않는다.
- 측정이 M5 Pro 한 대다. 더 느린 Apple Silicon(최소 사양 기기)의 지연은 재지 않았다.

## 확인할 것

- 16GB Apple Silicon 기기에서 기본 조합의 지연·메모리 압박과, [D-13](d-13-chunking.md)의 일괄 처리 전환 조건을 잰다.
- 릴리스 빌드로 STT 워커 메모리를 다시 잰다(이번 값은 디버그 빌드다. 모델 버퍼가 대부분이라 차이는 작다고 본다).
- Windows 지원 단계에서 같은 표를 Windows로 잰다.
