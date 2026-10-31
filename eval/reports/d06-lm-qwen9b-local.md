# 평가 결과 d06-lm-qwen9b-local

- 모드: fast
- 매니페스트: eval/manifest.yaml
- 입력: ~/talkloft-eval-audio
- split: dev, 마이크: builtin
- 채점한 발화: 40
- 건너뛴 출력 줄: 0
- 출력 없음: 없음
- STT 제공자(프로필별): ai_coding=local, document=local, messenger=local
- LLM 체인(프로필별): ai_coding=lm-qwen9b → raw, document=lm-qwen9b → raw, messenger=lm-qwen9b → raw
- VAD: silero, pause_ms 400, max_chunk_ms 12000
- 출력 검사 기준(앱 내장값): 길이 비율 minimal 0.5..1.3, casual 0.4..1.4, polished 0.4..1.8, 용어 손실 0.3 초과면 실패, 용어 2글자 이상
- STT 캐시: eval/cache (적중 40개)
- STT 실패: 없음
- 답변·요약 실패 건수와 출력 검사 오탐은 사람이 확인해 센다. 「답변·요약 확인 후보」를 본다.

## 내장 마이크 (builtin, 기준)

### 지표

| 지표 | 값 | 발화 수 | 목표 |
| --- | --- | --- | --- |
| STT CER | 21.2% | 40 | - |
| 최종 CER | 39.5% | 40 | - |
| 영어 용어 정확도 (STT) | 22.7% | 17 | - |
| 영어 용어 정확도 (치환 후) | 25.0% | 17 | - |
| 영어 용어 정확도 (최종) | 29.5% | 17 | 95% 이상 |
| 과잉 복원율 | 0.0% | 3 | 0% |
| 말투 등급 유지율 | 100.0% | 40 | 98% 이상 |
| 종결 어미 유지율 | 63.8% | 39 | 기록 |
| 폴백 비율 | 77.5% | 40 | 기록 |
| 출력 검사에 걸린 발화 | 0.0% | 5 | 기록 |
| 꼬리 지연 p50 (정상 경로) | - | 0 | - |
| 꼬리 지연 p90 (정상 경로) | - | 0 | 2초 이하 |
| 꼬리 지연 p50 (폴백 포함) | - | 0 | 기록 |
| 꼬리 지연 p90 (폴백 포함) | - | 0 | 기록 |
| LLM 지연 p50 | 2001 ms | 36 | - |
| LLM 지연 p90 | 2002 ms | 36 | - |

### 범주별

| 범주 | 발화 수 | STT CER | 최종 CER | 영어 용어 정확도 (최종) | 과잉 복원율 | 말투 등급 유지율 |
| --- | --- | --- | --- | --- | --- | --- |
| ai_coding_question | 10 | 49.1% | 41.9% | 33.3% | - | 100.0% |
| document | 5 | 5.2% | 33.0% | 0.0% | - | 100.0% |
| loanword | 3 | 0.0% | 0.0% | - | 0.0% | 100.0% |
| long | 2 | 0.0% | 32.0% | - | - | 100.0% |
| messenger | 6 | 0.0% | 5.0% | - | - | 100.0% |
| self_correction | 5 | 0.5% | 86.4% | - | - | 100.0% |
| short | 3 | 25.0% | 25.0% | - | - | 100.0% |
| term_heavy | 6 | 44.3% | 44.3% | 29.4% | - | 100.0% |

### 최종 CER이 높은 발화

| 발화 | 마이크 | 범주 | 최종 CER |
| --- | --- | --- | --- |
| fix-003 | builtin | self_correction | 126.9% |
| fix-005 | builtin | self_correction | 100.0% |
| fix-001 | builtin | self_correction | 79.3% |
| fix-004 | builtin | self_correction | 75.5% |
| short-002 | builtin | short | 75.0% |
| code-008 | builtin | ai_coding_question | 69.0% |
| code-009 | builtin | ai_coding_question | 68.9% |
| fix-002 | builtin | self_correction | 64.0% |
| term-006 | builtin | term_heavy | 61.8% |
| term-004 | builtin | term_heavy | 60.9% |

### 답변·요약 확인 후보

최종 CER이 30%를 넘은 발화. 실제 답변·요약이었는지 사람이 확인한다.

- code-002 (builtin)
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
- doc-001 (builtin)
- doc-002 (builtin)
- fix-001 (builtin)
- fix-002 (builtin)
- fix-003 (builtin)
- fix-004 (builtin)
- fix-005 (builtin)
- short-002 (builtin)
- long-002 (builtin)
