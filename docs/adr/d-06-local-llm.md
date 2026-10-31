# D-06 로컬 LLM 모델

- 상태: 확정 (2026-10-31). [D-14](d-14-evaluation.md)의 평가 세트로 정했다. [D-03](d-03-hardware.md) 재검토가 이 결정을 입력으로 쓴다.
- 설계: [docs/guides/design/config.md](../guides/design/config.md) 「config.yaml」, [docs/guides/design/cleanup-prompt.md](../guides/design/cleanup-prompt.md), [docs/guides/design/evaluation.md](../guides/design/evaluation.md)

## 결정

- 로컬 LLM 기본 모델은 **Gemma 4 E4B**(인스트럭트)다. 앱 기본 설정의 `llm.providers.local`은 Ollama 주소(`http://localhost:11434/v1`)에 모델 `gemma4:e4b`를 가리킨다.
- 추론은 끈다. 기본 설정에 `reasoning_effort: none`을 명시한다([D-12](d-12-cleanup-prompt.md) 「추론은 끄거나 최소로」, [D-29](d-29-llm-params-guard.md)).
- `llm.chain`의 순서(`[anthropic-fast, local]`)는 바꾸지 않는다.
- 이미 저장된 설정은 바꾸지 않는다([D-27](d-27-settings-store.md)). 사용자는 설정 화면에서 고르거나 초기화한다.

## 근거

평가 세트 `dev` 40발화, 맥북 내장 마이크(D-15), M5 Pro 48GB. 서버는 LM Studio(MLX, 4비트), 세 모델 모두 `reasoning_effort: none`. STT는 whisper-large-v3-turbo와 Qwen3-ASR-1.7B 두 가지로 돌렸다(D-05 「다시 여는 조건」). 사전 용어는 앱 기본대로 켰다.

STT Qwen3-ASR-1.7B 기준(괄호는 whisper-large-v3-turbo 기준):

| LLM | 최종 CER | 용어 정확도(최종) | 말투 등급 유지율 | 폴백 비율 | LLM 지연 p50 / p90 |
| --- | --- | --- | --- | --- | --- |
| LLM 없음(비교 기준) | 38.9% (41.1%) | 29.5% (25.0%) | 100% (100%) | - | - |
| **Gemma 4 E4B** | **29.7%** (33.7%) | **59.1%** (38.6%) | 81.2% (83.8%) | 5.0% (7.5%) | 730 / 1,342 ms (722 / 1,136 ms) |
| Qwen3.5 4B | 34.5% (36.2%) | 40.9% (34.1%) | 70.3% (73.0%) | 0.0% (15.0%) | 742 / 1,206 ms (630 / 862 ms) |
| Qwen3.5 9B | 32.2% (39.5%) | 50.0% (29.5%) | 89.3% (100%) | 20.0% (77.5%) | 1,580 / 2,002 ms (2,001 / 2,002 ms) |

- Gemma 4 E4B가 두 STT 모두에서 최종 CER과 용어 정확도가 가장 좋고, LLM 지연 p90이 시간 제한 2초([D-08](d-08-provider-interface.md)) 안이다.
- Qwen3.5 9B는 LLM 지연 p90이 시간 제한에 걸려 원문 폴백이 많다(whisper 쪽 77.5%). 폴백된 발화는 정리되지 않은 원문이라, 말투 유지율 100%는 정리 품질이 아니다.
- Qwen3.5 4B는 반말을 존댓말로 바꾸는 일이 잦다.
- 같은 dev 세트로 잰 API 모델(Claude Haiku 5.5, [D-07](d-07-api-llm.md))과 최종 CER·용어 정확도가 같은 수준이다(30.6%, 59.1%).
- 추론 끄기 확인: 짧은 문장 하나로 `reasoning_effort` 기본값과 `none`을 대조했다. Qwen3.5 4B·9B는 기본값에서 추론 약 1,800~1,900자에 6.6~11.5초, `none`에서 추론 0자에 1초 안팎이었다. Gemma 4 E4B는 둘 다 추론이 없었다.
- 정답의 한계: [D-05](d-05-stt-model.md) 「근거」의 정답 기울기와 같다.
- 말투 등급 유지율은 LLM 입력(사전 치환 후)과 최종 결과를 문장 순서대로 짝지어 비교하므로 정답(`expected`)과 무관하다(2026-11-01 정정, 처음 기록은 「`expected` 초안의 말투 때문에 낮게 잡힐 수 있다」였다). 걸린 발화를 보면 실제 말투 변화(개조식·반말을 해요체·합쇼체로 바꿈)와, LLM이 STT 조각 문장을 합쳐 짝이 어긋난 채점 부작용이 섞여 있다. Gemma 4 E4B·Qwen3-ASR 실행에서 걸린 10발화 중 실제 변화는 2발화(code-008, doc-005), Claude Haiku 5.5는 4발화(doc-005, fix-004, long-001, long-002)다.

다시 재는 법:

- 설정: `talkloft settings export --output <폴더>`로 몫 파일을 만들고, `config.yaml`의 `llm.providers`에 후보를 넣는다(LM Studio는 `type: openai_compatible`, `base_url: http://localhost:1234/v1`, 모델은 LM Studio 모델 ID, `reasoning_effort: none`). LM Studio는 터미널이 아니라 사용자가 직접 띄운다(아래 「확인할 것」).
- 실행: `talkloft eval --config-dir <폴더> --stt <STT 제공자 ID> --llm <LLM 제공자 ID> --run-id <이름>`. 모델은 실행 전에 한 번 올려 두어 첫 발화에 올리기 시간이 섞이지 않게 한다.
- 표의 값은 각 실행의 `summary.md` 「지표」 표 값이다. 이 결정에 쓴 요약은 [`eval/reports/`](../../eval/reports/)의 `d06-*.md`, 비교 기준은 `d05b-fast-local.md`·`d05b-fast-local-qwen.md`다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| Qwen3.5 9B | 정리 품질은 4B보다 낫지만 지연 p90이 시간 제한(2초)에 걸려 폴백이 많다. 크기(4비트 약 6.6 GB)는 Gemma 4 E4B와 비슷해 가르는 이유가 아니다(2026-11-01 정정, 처음 기록은 크기도 이유로 들었다) |
| Qwen3.5 4B | 지연은 짧지만 최종 CER·용어 정확도가 Gemma 4 E4B보다 낮고 말투를 자주 바꾼다 |
| 기존 예시 `qwen3:8b` | 평가하지 않은 설계 예시였다. 같은 계열 최신판(Qwen3.5)을 쟀다 |
| EXAONE 4.5 | 33B로 D-03 기준 기기에 크고, 라이선스가 비상업용이다 |

## 대가

- 모델이 크다. LM Studio(MLX, 4비트·MLP 8비트 혼합)에 올린 크기가 6.86 GB, 디스크 6.4 GB, Ollama `gemma4:e4b` 받는 크기가 6.58 GB다(2026-11-01 측정. 「E4B」는 실효 매개변수라 4B급 4비트 크기 약 3 GB로 짐작한 것과 다르다). 16GB 기기의 메모리는 [D-03](d-03-hardware.md) 재검토에서 본다.
- 로컬 정리 품질은 목표에 못 미친다. 용어 정확도(최종) 59.1%(목표 95% 이상), 말투 등급 유지율 81.2%(목표 98% 이상), 고쳐 말한 발화의 앞말을 지우지 못하는 경우가 있다. API 모델도 같은 자리에서 실패하므로 모델보다 정리 프롬프트([D-12](d-12-cleanup-prompt.md)) 조정의 몫으로 본다.
- 앱 기본 설정은 Ollama를 가리키지만 측정은 LM Studio(MLX)로 했다. 양자화와 실행기가 달라 지연과 결과가 조금 다를 수 있다.

## 확인할 것

- Ollama의 `gemma4:e4b`로 같은 dev 세트를 돌려 LM Studio 결과와 맞는지, Ollama가 `reasoning_effort: none`을 받는지 본다. 받지 않아 요청이 실패하면 기본 설정에서 그 필드를 뺀다(Gemma 4 E4B는 기본값에서도 추론하지 않았다).
- D-03 재검토: STT(Qwen3-ASR-1.7B, [D-44](d-44-stt-default-qwen3-asr.md))와 이 모델을 함께 올린 상태의 실제 메모리.
- 답변·요약 실패 건수는 각 요약의 「답변·요약 확인 후보」를 사람이 보고 센다. 표본에서는 질문에 답한 출력이 보이지 않았다.
- 말투 등급 유지율의 채점 부작용(조각 문장을 합치면 짝이 어긋남)을 평가 도구에서 줄일지 본다([설계](../guides/design/cleanup-prompt.md) 「평가로 조정할 것」).
- LM Studio를 Claude Code 세션 터미널에서 띄우면 MLX 실행기가 「failed to get the Python codec of the filesystem encoding」으로 죽었다. 사용자가 Dock에서 다시 연 LM Studio에서는 정상이었다.
- 후보 밖: VoiceInk의 정리용 모델(`voiceink-refine-v1`)은 재지 않았다.
