# D-44 기본 STT 모델을 Qwen3-ASR-1.7B로 바꾼다

- 상태: 확정 (2026-10-31). [D-05](d-05-stt-model.md)를 대체한다. D-05 「다시 여는 조건」(LLM 정리 뒤 최종 지표 비교)이 [D-06](d-06-local-llm.md)·[D-07](d-07-api-llm.md) 평가에서 걸렸다. [D-03](d-03-hardware.md) 재검토와 [D-28](d-28-profiles-dictionary-stt-timeout.md)의 STT `timeout_ms` 값이 이 결정을 입력으로 쓴다.
- 설계: [docs/guides/design/models.md](../guides/design/models.md) 「카탈로그」, [docs/guides/design/onboarding.md](../guides/design/onboarding.md) 「STT 모델 추천」, [docs/guides/design/config.md](../guides/design/config.md) 「config.yaml」

## 결정

- 기본 STT 모델은 **Qwen3-ASR-1.7B**(Q8_0)다. 카탈로그 `recommended`의 「기본」이고, 앱 기본 설정의 `stt.default`가 이 모델의 제공자를 가리킨다. 첫 실행 안내가 권장 사양 이상의 기기에 이것을 추천한다.
- **whisper-large-v3-turbo**는 카탈로그에 그대로 두어 고를 수 있게 한다. `recommended`는 비운다.
- whisper-small은 그대로 저사양(`low_spec`)이다.
- 사전 용어 목록은 [D-43](d-43-qwen-vocabulary-echo.md)대로 Qwen3-ASR에 넘긴다.
- 이미 저장된 설정은 바꾸지 않는다([D-27](d-27-settings-store.md)).
- D-05의 나머지(카탈로그에 넣지 않은 모델 넷과 그 이유)는 그대로다.

## 근거

평가 세트 `dev` 40발화. 같은 LLM으로 두 STT의 최종 결과를 비교했다(D-06·D-07 「근거」).

| LLM | STT | 최종 CER | 용어 정확도(최종) | 말투 등급 유지율 | 폴백 비율 |
| --- | --- | --- | --- | --- | --- |
| 없음 | Qwen3-ASR-1.7B | **38.9%** | **29.5%** | 100% | - |
| 없음 | whisper-large-v3-turbo | 41.1% | 25.0% | 100% | - |
| Gemma 4 E4B | Qwen3-ASR-1.7B | **29.7%** | **59.1%** | 81.2% | 5.0% |
| Gemma 4 E4B | whisper-large-v3-turbo | 33.7% | 38.6% | 83.8% | 7.5% |
| Claude Haiku 5.5 | Qwen3-ASR-1.7B | **30.6%** | **59.1%** | 69.6% | 5.0% |
| Claude Haiku 5.5 | whisper-large-v3-turbo | 34.0% | 40.9% | 80.3% | 15.0% |
| Qwen3.5 4B | Qwen3-ASR-1.7B | **34.5%** | **40.9%** | 70.3% | 0.0% |
| Qwen3.5 4B | whisper-large-v3-turbo | 36.2% | 34.1% | 73.0% | 15.0% |
| Qwen3.5 9B | Qwen3-ASR-1.7B | **32.2%** | **50.0%** | 89.3% | 20.0% |
| Qwen3.5 9B | whisper-large-v3-turbo | 39.5% | 29.5% | 100% | 77.5% |

- 다섯 조건 모두에서 Qwen3-ASR-1.7B 쪽의 최종 CER이 1.7~7.3%p 낮고, 용어 정확도(최종)가 4.5~20.5%p 높다. 기본 조합(D-06·D-07의 모델)에서는 최종 CER 3.4~4.0%p, 용어 정확도 18.2~20.5%p 차이다.
- 원인으로 보는 것: Qwen3-ASR은 사전 용어 목록을 받고(D-43) Whisper는 받지 않는다([D-39](d-39-whisper-no-stt-vocabulary.md)). STT 단계에서 맞은 용어가 LLM 정리에서도 남는다.
- D-05가 whisper-large-v3-turbo를 고른 근거(STT 단계 한국어 범주 CER 1.8% 대 6.7%)는 정답 초안이 Whisper 결과였다는 기울기가 섞인 값이고, 사용자가 받는 것은 최종 결과다.
- 말투 등급 유지율은 Qwen3-ASR 쪽이 낮은 조건이 있다. 이 지표는 LLM 입력과 최종 결과를 비교하므로 정답과 무관하다(D-06 「근거」 정정 문단, 2026-11-01). 같은 LLM에서 STT만 바꾼 차이의 원인은 아직 보지 않았다(「확인할 것」).

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| whisper-large-v3-turbo를 기본으로 유지(D-05) | 최종 CER·용어 정확도가 모든 LLM 조건에서 낮다 |
| Whisper에도 용어 목록을 넘김 | D-39에서 `Glossary` 받아쓰기와 한국어 깨짐을 막으려 뺐다 |

## 대가

- 모델이 886 MB에서 2.19 GB로 커진다. 받는 시간과 디스크, 올린 상태의 메모리가 는다. 16GB 기기에서 로컬 LLM(Gemma 4 E4B)과 함께 올리는 여유는 D-03 재검토에서 실측한다.
- STT 단계 한국어 범주 CER은 whisper-large-v3-turbo보다 높다(6.7% 대 1.8%, 기울기 섞임). 숫자를 한글로 쓰는 등 표기 차이가 LLM 정리 없이 쓸 때(`raw` 폴백) 그대로 드러난다.
- 짧은 첫 조각에서 용어 목록을 통째로 받아쓰는 일이 있고, D-43이 실은 용어 3개 이상일 때만 지운다.

## 확인할 것

- D-03 재검토: Qwen3-ASR-1.7B와 Gemma 4 E4B를 함께 올린 메모리.
- D-28: STT 제공자 `timeout_ms` 값을 D-05 「근거」의 Qwen3-ASR-1.7B 지연 측정으로 정한다.
- 같은 LLM에서 Qwen3-ASR 쪽 말투 유지율이 낮은 발화를 보고 원인을 가린다.
- 카탈로그의 `recommended` 값이 이 결정과 맞는지는 `talkloft models list --json`의 `recommended`와 첫 실행 안내의 추천으로 본다.
- transcribe-cpp를 0.4로 올릴 때 이 비교를 다시 잰다.
