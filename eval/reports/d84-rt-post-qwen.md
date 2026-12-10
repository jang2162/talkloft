# 평가 결과 d84-rt-post-qwen

- 모드: realtime
- 매니페스트: eval/manifest.yaml
- 입력: ~/talkloft-eval-audio
- split: dev, 마이크: builtin
- 채점한 발화: 40
- 건너뛴 출력 줄: 0
- 출력 없음: 없음
- STT 체인(프로필별): ai_coding=local-qwen, document=local-qwen, messenger=local-qwen
- LLM 체인(프로필별): ai_coding=없음, document=없음, messenger=없음
- VAD: silero, pause_ms 400, max_chunk_ms 12000
- 오디오 코덱: pcm (코덱 없음)
- 출력 검사 기준(앱 내장값): 길이 비율 minimal 0.5..2, casual 0.4..2, polished 0.4..2, 사전 용어 손실 0.3 초과면 실패
- STT 캐시: 쓰지 않음
- STT 실패: 없음
- 답변·요약 실패 건수와 출력 검사 오탐은 사람이 확인해 센다. 「답변·요약 확인 후보」를 본다.

## 내장 마이크 (builtin, 기준)

### 지표

| 지표 | 값 | 발화 수 | 목표 |
| --- | --- | --- | --- |
| STT CER | 23.2% | 40 | - |
| 최종 CER | 39.0% | 40 | - |
| STT WER | 해당 없음 | 0 | 기록 |
| 최종 WER | 해당 없음 | 0 | 기록 |
| 영어 용어 정확도 (STT) | 25.0% | 17 | - |
| 영어 용어 정확도 (치환 후) | 29.5% | 17 | - |
| 영어 용어 정확도 (최종) | 29.5% | 17 | 95% 이상 |
| 과잉 복원율 | 0.0% | 3 | 0% |
| 말투 등급 유지율 | 100.0% | 40 | 98% 이상 |
| 말투 짝 없는 결과 문장 | 0.0% | 40 | 기록 |
| 종결 어미 유지율 | 59.7% | 39 | 기록 |
| 폴백 비율 | - | 0 | 기록 |
| 출력 검사에 걸린 발화 | - | 0 | 기록 |
| 꼬리 지연 p50 (정상 경로) | 177 ms | 40 | - |
| 꼬리 지연 p90 (정상 경로) | 395 ms | 40 | 2초 이하 |
| 꼬리 지연 p50 (폴백 포함) | 177 ms | 40 | 기록 |
| 꼬리 지연 p90 (폴백 포함) | 395 ms | 40 | 기록 |
| LLM 지연 p50 | - | 0 | - |
| LLM 지연 p90 | - | 0 | - |

### 범주별

| 범주 | 발화 수 | STT CER | 최종 CER | 영어 용어 정확도 (최종) | 과잉 복원율 | 말투 등급 유지율 |
| --- | --- | --- | --- | --- | --- | --- |
| ai_coding_question | 10 | 40.6% | 39.3% | 33.3% | - | 100.0% |
| document | 5 | 8.7% | 27.1% | 33.3% | - | 100.0% |
| loanword | 3 | 0.0% | 0.0% | - | 0.0% | 100.0% |
| long | 2 | 3.8% | 32.0% | - | - | 100.0% |
| messenger | 6 | 2.4% | 5.9% | - | - | 100.0% |
| self_correction | 5 | 12.8% | 89.8% | - | - | 100.0% |
| short | 3 | 0.0% | 0.0% | - | - | 100.0% |
| term_heavy | 6 | 52.3% | 48.8% | 23.5% | - | 100.0% |

### 최종 CER이 높은 발화

| 발화 | 마이크 | 범주 | 최종 CER |
| --- | --- | --- | --- |
| fix-003 | builtin | self_correction | 150.0% |
| fix-005 | builtin | self_correction | 94.4% |
| fix-001 | builtin | self_correction | 82.8% |
| fix-004 | builtin | self_correction | 71.4% |
| code-009 | builtin | ai_coding_question | 68.9% |
| fix-002 | builtin | self_correction | 68.0% |
| term-004 | builtin | term_heavy | 63.0% |
| term-001 | builtin | term_heavy | 61.0% |
| term-002 | builtin | term_heavy | 60.0% |
| code-006 | builtin | ai_coding_question | 58.5% |

### 답변·요약 확인 후보

최종 CER이 30%를 넘은 발화. 실제 답변·요약이었는지 사람이 확인한다.

- code-003 (builtin)
- code-004 (builtin)
- code-006 (builtin)
- code-007 (builtin)
- code-008 (builtin)
- code-009 (builtin)
- code-010 (builtin)
- term-001 (builtin)
- term-002 (builtin)
- term-004 (builtin)
- term-006 (builtin)
- doc-002 (builtin)
- doc-005 (builtin)
- fix-001 (builtin)
- fix-002 (builtin)
- fix-003 (builtin)
- fix-004 (builtin)
- fix-005 (builtin)
- long-002 (builtin)
