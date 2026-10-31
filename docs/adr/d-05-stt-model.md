# D-05 STT 모델

- 상태: 확정 (2026-10-31), [D-44](d-44-stt-default-qwen3-asr.md)로 대체됨(기본 모델을 Qwen3-ASR-1.7B로, 「다시 여는 조건」이 걸림). [D-14](d-14-evaluation.md)의 평가 세트로 정했다. [D-03](d-03-hardware.md) 재검토와 [D-28](d-28-profiles-dictionary-stt-timeout.md)의 STT `timeout_ms` 값이 이 결정을 입력으로 쓴다.
- 설계: [docs/guides/design/models.md](../guides/design/models.md) 「카탈로그」, [docs/guides/design/onboarding.md](../guides/design/onboarding.md) 「STT 모델 추천」, [docs/guides/design/evaluation.md](../guides/design/evaluation.md)

## 결정

- 기본 STT 모델은 **whisper-large-v3-turbo**(Q8_0)다. 카탈로그 `recommended`의 「기본」이고, 첫 실행 안내가 권장 사양 이상의 기기에 이것을 추천한다.
- **Qwen3-ASR-1.7B**(Q8_0)는 카탈로그에 그대로 두어 사용자가 설정에서 고를 수 있게 한다. `recommended`는 비운다. 사전 용어 목록은 [D-43](d-43-qwen-vocabulary-echo.md)대로 넘긴다.
- whisper-small은 그대로 저사양(`low_spec`)이다.
- 이번에 함께 잰 Qwen3-ASR-0.6B, Cohere Transcribe(03-2026), Nemotron 3.5 ASR Streaming 0.6B는 카탈로그에 넣지 않는다. 카탈로그 밖 모델 파일(`model_path`, D-22)로는 계속 쓸 수 있다.
- 다시 여는 조건: D-06·D-07 평가에서 LLM 정리까지 붙인 최종 CER·용어 정확도를 whisper-large-v3-turbo와 Qwen3-ASR-1.7B 두 STT로 비교한다. Qwen3-ASR-1.7B가 최종 지표에서 앞서면 이 결정을 새 ID로 다시 정한다.

## 근거

평가 세트 `dev` 40발화, 맥북 내장 마이크(D-15). LLM 정리는 빼고 STT 단계만 쟀다. 사전 용어는 앱 기본대로 켰다(Whisper는 D-39로 받지 않고, Qwen3-ASR은 D-43으로 받는다. 나머지 셋은 용어 기능이 없다).

| 모델 | 크기(Q8_0) | STT CER | 한국어 범주 CER | 용어 범주 CER | 용어 정확도(STT / 치환 뒤) | STT 꼬리 지연 p50 / p90 |
| --- | --- | --- | --- | --- | --- | --- |
| whisper-large-v3-turbo | 886 MB | **21.2%** | **1.8%** | 47.1% | 10/44 / 11/44 | 370 / 417 ms |
| Qwen3-ASR-1.7B | 2.19 GB | 23.3% | 6.7% | 45.5% | 11/44 / **13/44** | 196 / 440 ms |
| Qwen3-ASR-0.6B | 850 MB | 29.1% | 12.6% | 51.2% | 11/44 / **13/44** | 117 / 246 ms |
| Cohere Transcribe 2B | 2.41 GB | 29.0% | 18.1% | **43.6%** | 10/44 / 10/44 | **120 / 224 ms** |
| Nemotron 3.5 ASR Streaming 0.6B | 751 MB | 37.8% | 17.2% | 65.6% | 0/44 / 0/44 | 446 / 814 ms |

- 다섯 모델 모두 40발화를 STT 실패 없이 받아썼다. 실시간 모드의 STT CER은 fast 모드와 같았다.
- 한국어 범주 CER(메신저·문서·외래어·고쳐 말하기·짧은 말·긴 말 범주)에서 whisper-large-v3-turbo가 가장 낮고 차이가 크다. 용어 범주 CER(AI 코딩·용어 범주)은 모든 모델이 44~66%다. 용어는 STT를 바꿔 풀리지 않고 사전 치환과 LLM 정리가 맡을 몫이다.
- 꼬리 지연은 모든 모델이 목표(p90 2초 이하)를 넉넉히 지킨다. Qwen·Cohere의 중간값이 짧지만 whisper-large-v3-turbo의 p90도 0.4초대다.
- 크기는 [D-03](d-03-hardware.md)의 16GB 기기에서 다른 프로그램과 함께 쓸 여유에 직접 걸린다. whisper-large-v3-turbo가 Qwen3-ASR-1.7B의 약 40%다.
- Nemotron 3.5 ASR Streaming 0.6B는 언어를 자동 감지로 바꿔도 STT CER 39.1%, 용어 0/44였다.
- 정답의 한계: 정답(`verbatim`)의 초안은 whisper-large-v3-turbo의 STT 결과였다. 다섯 모델의 결과를 나란히 띄우고 다른 곳을 표시해 녹음을 다시 들었고 고칠 곳이 없었지만, 초안에서 온 기울기를 완전히 지웠다고 할 수는 없다. 다른 모델이 틀린 것으로 잡힌 곳에는 표기 차이(숫자를 한글로 씀, 필러를 더 받아씀)도 섞여 있다. 이 차이는 LLM 정리 뒤에 줄어들 수 있어 「다시 여는 조건」을 둔다.

다시 재는 법:

- 설정: `talkloft settings export --output <폴더>`로 몫 파일을 만들고, `config.yaml`과 `profiles.yaml`의 `llm.chain`을 모두 `[]`로 비운다(STT만 잰다). 카탈로그 밖 모델은 `stt.providers.<ID>`에 `model_path`로 넣는다. 받은 파일은 `handy-computer/<모델>-gguf` 저장소의 Q8_0이다.
- 실행: `talkloft eval --config-dir <폴더> --stt <제공자 ID> --run-id <이름>`(fast), 같은 인자에 `--realtime`(꼬리 지연). 오디오는 `TALKLOFT_EVAL_AUDIO`, split은 기본(`dev`)이다.
- 표의 STT CER과 용어 정확도는 각 실행의 `summary.md` 「지표」 표 값이다. 이 결정에 쓴 요약은 [`eval/reports/`](../../eval/reports/)의 `d05b-*.md`다.
- 범주별 CER은 `items.jsonl`의 `metrics.stt_cer`의 `edits` 합을 `reference_len` 합으로 나눈 값이다. 한국어 범주는 `category`가 `messenger`·`document`·`loanword`·`self_correction`·`short`·`long`인 발화, 용어 범주는 나머지다.
- STT 꼬리 지연은 실시간 실행 `items.jsonl`의 `run.stt.stt_tail_ms`(STT 완료 발화)를 정렬해 `n × p`번째(0부터, 내림) 값을 읽는다.
- 그 밖 지표(최종 CER, 말투 유지율)는 LLM을 비웠으므로 이 결정에 쓰지 않는다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| Qwen3-ASR-1.7B를 기본으로 | 용어 정확도(치환 뒤 13 대 11/44)와 지연 중간값(196 대 370 ms)은 낫지만 한국어 범주 CER이 6.7% 대 1.8%이고 모델이 2.5배 크다. 최종 단계에서 다시 본다(「다시 여는 조건」) |
| Qwen3-ASR-0.6B | 지연은 짧지만 한국어 범주 CER 12.6% |
| Cohere Transcribe 2B | 지연이 가장 짧고 용어 범주 CER이 가장 낮지만 한국어 범주 CER 18.1%, 모델이 가장 크다 |
| Nemotron 3.5 ASR Streaming 0.6B | 가장 부정확하고 용어를 하나도 맞히지 못했다. 스트리밍 모델이지만 지금 녹음 경로(VAD로 자른 조각을 한 번에 전사, D-30)에서는 그 이점을 쓰지 않는다 |
| Nemotron 3.5 Transcribe 30B-A4B | 한국어 FLEURS CER이 가장 좋고 용어 문맥 프롬프트를 받지만, transcribe.cpp가 지원하지 않고 NVIDIA 기준 환경이 H100 80GB라 로컬 대상이 아니다 |

## 대가

- STT 단계의 영어 용어는 거의 맞지 않는다(10/44). Whisper에는 용어 목록을 넘기지 않으므로(D-39) 사전 치환 규칙과 LLM 정리(D-06·D-07)가 이 몫을 모두 진다.
- 꼬리 지연 중간값이 Qwen3-ASR·Cohere보다 길다(약 0.2초).

## 확인할 것

- D-06·D-07: 두 STT(whisper-large-v3-turbo, Qwen3-ASR-1.7B)로 최종 지표를 비교한다(「다시 여는 조건」). STT 결과는 평가 캐시로 다시 쓰므로 LLM만 바꿔 돌린다.
- D-03 재검토: whisper-large-v3-turbo를 올린 상태의 실제 메모리.
- D-28: STT 제공자 `timeout_ms` 값을 위 지연 측정으로 정한다.
- transcribe-cpp를 0.4로 올릴 때 이 비교를 다시 잰다.
- 카탈로그의 `recommended` 값이 이 결정과 맞는지는 `talkloft models list --json`의 `recommended`와 첫 실행 안내의 추천으로 본다(텍스트 출력에는 `recommended`가 없다). 시험 `recommended_follows_d05`(`talkloft-engine`)가 이 값을 지킨다.
