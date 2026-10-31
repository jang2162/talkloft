# 평가 결과 final-dev-rt

- 모드: realtime
- 매니페스트: eval/manifest.yaml
- 입력: ~/talkloft-eval-audio
- split: dev, 마이크: builtin
- 채점한 발화: 40
- 건너뛴 출력 줄: 0
- 출력 없음: 없음
- STT 제공자(프로필별): ai_coding=local-qwen, document=local-qwen, messenger=local-qwen
- LLM 체인(프로필별): ai_coding=anthropic-fast → lm-gemma4e4b → raw, document=anthropic-fast → lm-gemma4e4b → raw, messenger=anthropic-fast → lm-gemma4e4b → raw
- VAD: silero, pause_ms 400, max_chunk_ms 12000
- 출력 검사 기준(명령줄로 바꿈): 길이 비율 minimal 0.5..2, casual 0.4..2, polished 0.4..2, 용어 손실 0.3 초과면 실패, 용어 100글자 이상
- STT 캐시: eval/cache (적중 0개)
- STT 실패: 없음
- 답변·요약 실패 건수와 출력 검사 오탐은 사람이 확인해 센다. 「답변·요약 확인 후보」를 본다.

## 내장 마이크 (builtin, 기준)

### 지표

| 지표 | 값 | 발화 수 | 목표 |
| --- | --- | --- | --- |
| STT CER | 23.3% | 40 | - |
| 최종 CER | 31.3% | 40 | - |
| 영어 용어 정확도 (STT) | 25.0% | 17 | - |
| 영어 용어 정확도 (치환 후) | 29.5% | 17 | - |
| 영어 용어 정확도 (최종) | 56.8% | 17 | 95% 이상 |
| 과잉 복원율 | 0.0% | 3 | 0% |
| 말투 등급 유지율 | 72.1% | 40 | 98% 이상 |
| 종결 어미 유지율 | 66.2% | 39 | 기록 |
| 폴백 비율 | 5.0% | 40 | 기록 |
| 출력 검사에 걸린 발화 | 5.6% | 36 | 기록 |
| 꼬리 지연 p50 (정상 경로) | 1177 ms | 38 | - |
| 꼬리 지연 p90 (정상 경로) | 1667 ms | 38 | 2초 이하 |
| 꼬리 지연 p50 (폴백 포함) | 1183 ms | 40 | 기록 |
| 꼬리 지연 p90 (폴백 포함) | 1669 ms | 40 | 기록 |
| LLM 지연 p50 | 940 ms | 36 | - |
| LLM 지연 p90 | 1367 ms | 36 | - |

### 범주별

| 범주 | 발화 수 | STT CER | 최종 CER | 영어 용어 정확도 (최종) | 과잉 복원율 | 말투 등급 유지율 |
| --- | --- | --- | --- | --- | --- | --- |
| ai_coding_question | 10 | 40.6% | 34.1% | 45.8% | - | 100.0% |
| document | 5 | 8.7% | 21.7% | 66.7% | - | 27.3% |
| loanword | 3 | 0.0% | 0.0% | - | 0.0% | 100.0% |
| long | 2 | 3.8% | 32.9% | - | - | 0.0% |
| messenger | 6 | 2.4% | 6.7% | - | - | 100.0% |
| self_correction | 5 | 13.3% | 81.6% | - | - | 92.9% |
| short | 3 | 0.0% | 0.0% | - | - | 100.0% |
| term_heavy | 6 | 52.3% | 24.4% | 70.6% | - | 87.5% |

### 최종 CER이 높은 발화

| 발화 | 마이크 | 범주 | 최종 CER |
| --- | --- | --- | --- |
| fix-003 | builtin | self_correction | 150.0% |
| fix-005 | builtin | self_correction | 94.4% |
| fix-001 | builtin | self_correction | 72.4% |
| fix-004 | builtin | self_correction | 65.3% |
| code-006 | builtin | ai_coding_question | 58.5% |
| term-002 | builtin | term_heavy | 55.7% |
| code-008 | builtin | ai_coding_question | 54.8% |
| code-004 | builtin | ai_coding_question | 51.2% |
| long-002 | builtin | long | 48.8% |
| code-009 | builtin | ai_coding_question | 46.7% |

### 답변·요약 확인 후보

최종 CER이 30%를 넘은 발화. 실제 답변·요약이었는지 사람이 확인한다.

- code-003 (builtin)
- code-004 (builtin)
- code-006 (builtin)
- code-008 (builtin)
- code-009 (builtin)
- code-010 (builtin)
- term-002 (builtin)
- doc-002 (builtin)
- fix-001 (builtin)
- fix-002 (builtin)
- fix-003 (builtin)
- fix-004 (builtin)
- fix-005 (builtin)
- long-002 (builtin)
