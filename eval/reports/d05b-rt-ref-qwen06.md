# 평가 결과 d05b-rt-ref-qwen06

- 모드: realtime
- 매니페스트: eval/manifest.yaml
- 입력: ~/talkloft-eval-audio
- split: dev, 마이크: builtin
- 채점한 발화: 40
- 건너뛴 출력 줄: 0
- 출력 없음: 없음
- STT 제공자(프로필별): ai_coding=ref-qwen06, document=ref-qwen06, messenger=ref-qwen06
- LLM 체인(프로필별): ai_coding=없음, document=없음, messenger=없음
- VAD: silero, pause_ms 400, max_chunk_ms 12000
- 출력 검사 기준(앱 내장값): 길이 비율 minimal 0.5..1.3, casual 0.4..1.4, polished 0.4..1.8, 용어 손실 0.3 초과면 실패, 용어 2글자 이상
- STT 캐시: eval/cache (적중 0개)
- STT 실패: 없음
- 답변·요약 실패 건수와 출력 검사 오탐은 사람이 확인해 센다. 「답변·요약 확인 후보」를 본다.

## 내장 마이크 (builtin, 기준)

### 지표

| 지표 | 값 | 발화 수 | 목표 |
| --- | --- | --- | --- |
| STT CER | 29.1% | 40 | - |
| 최종 CER | 45.2% | 40 | - |
| 영어 용어 정확도 (STT) | 25.0% | 17 | - |
| 영어 용어 정확도 (치환 후) | 29.5% | 17 | - |
| 영어 용어 정확도 (최종) | 29.5% | 17 | 95% 이상 |
| 과잉 복원율 | 0.0% | 3 | 0% |
| 말투 등급 유지율 | 100.0% | 40 | 98% 이상 |
| 종결 어미 유지율 | 60.3% | 39 | 기록 |
| 폴백 비율 | - | 0 | 기록 |
| 출력 검사에 걸린 발화 | - | 0 | 기록 |
| 꼬리 지연 p50 (정상 경로) | 109 ms | 40 | - |
| 꼬리 지연 p90 (정상 경로) | 244 ms | 40 | 2초 이하 |
| 꼬리 지연 p50 (폴백 포함) | 109 ms | 40 | 기록 |
| 꼬리 지연 p90 (폴백 포함) | 244 ms | 40 | 기록 |
| LLM 지연 p50 | - | 0 | - |
| LLM 지연 p90 | - | 0 | - |

### 범주별

| 범주 | 발화 수 | STT CER | 최종 CER | 영어 용어 정확도 (최종) | 과잉 복원율 | 말투 등급 유지율 |
| --- | --- | --- | --- | --- | --- | --- |
| ai_coding_question | 10 | 47.9% | 46.6% | 37.5% | - | 100.0% |
| document | 5 | 13.1% | 32.1% | 0.0% | - | 100.0% |
| loanword | 3 | 2.2% | 2.2% | - | 0.0% | 100.0% |
| long | 2 | 3.1% | 31.6% | - | - | 100.0% |
| messenger | 6 | 15.4% | 19.3% | - | - | 100.0% |
| self_correction | 5 | 24.5% | 102.0% | - | - | 100.0% |
| short | 3 | 50.0% | 50.0% | - | - | 100.0% |
| term_heavy | 6 | 55.7% | 52.3% | 23.5% | - | 100.0% |

### 최종 CER이 높은 발화

| 발화 | 마이크 | 범주 | 최종 CER |
| --- | --- | --- | --- |
| fix-003 | builtin | self_correction | 150.0% |
| fix-005 | builtin | self_correction | 144.4% |
| short-003 | builtin | short | 100.0% |
| fix-001 | builtin | self_correction | 93.1% |
| fix-004 | builtin | self_correction | 85.7% |
| short-002 | builtin | short | 75.0% |
| code-008 | builtin | ai_coding_question | 71.4% |
| code-009 | builtin | ai_coding_question | 71.1% |
| code-006 | builtin | ai_coding_question | 70.7% |
| term-002 | builtin | term_heavy | 65.7% |

### 답변·요약 확인 후보

최종 CER이 30%를 넘은 발화. 실제 답변·요약이었는지 사람이 확인한다.

- code-001 (builtin)
- code-002 (builtin)
- code-003 (builtin)
- code-004 (builtin)
- code-006 (builtin)
- code-008 (builtin)
- code-009 (builtin)
- code-010 (builtin)
- term-001 (builtin)
- term-002 (builtin)
- term-003 (builtin)
- term-004 (builtin)
- term-006 (builtin)
- msg-003 (builtin)
- msg-006 (builtin)
- doc-002 (builtin)
- doc-005 (builtin)
- fix-001 (builtin)
- fix-002 (builtin)
- fix-003 (builtin)
- fix-004 (builtin)
- fix-005 (builtin)
- short-002 (builtin)
- short-003 (builtin)
- long-002 (builtin)
