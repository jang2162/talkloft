# 평가 결과 mem-whisper-holdout

- 모드: realtime
- 매니페스트: eval/manifest.yaml
- 입력: ~/talkloft-eval-audio
- split: holdout, 마이크: builtin
- 채점한 발화: 10
- 건너뛴 출력 줄: 0
- 출력 없음: 없음
- STT 제공자(프로필별): ai_coding=local, document=local, messenger=local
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
| STT CER | 27.8% | 10 | - |
| 최종 CER | 41.6% | 10 | - |
| 영어 용어 정확도 (STT) | 18.2% | 5 | - |
| 영어 용어 정확도 (치환 후) | 18.2% | 5 | - |
| 영어 용어 정확도 (최종) | 18.2% | 5 | 95% 이상 |
| 과잉 복원율 | 0.0% | 1 | 0% |
| 말투 등급 유지율 | 100.0% | 10 | 98% 이상 |
| 종결 어미 유지율 | 57.9% | 10 | 기록 |
| 폴백 비율 | - | 0 | 기록 |
| 출력 검사에 걸린 발화 | - | 0 | 기록 |
| 꼬리 지연 p50 (정상 경로) | 342 ms | 10 | - |
| 꼬리 지연 p90 (정상 경로) | 405 ms | 10 | 2초 이하 |
| 꼬리 지연 p50 (폴백 포함) | 342 ms | 10 | 기록 |
| 꼬리 지연 p90 (폴백 포함) | 405 ms | 10 | 기록 |
| LLM 지연 p50 | - | 0 | - |
| LLM 지연 p90 | - | 0 | - |

### 범주별

| 범주 | 발화 수 | STT CER | 최종 CER | 영어 용어 정확도 (최종) | 과잉 복원율 | 말투 등급 유지율 |
| --- | --- | --- | --- | --- | --- | --- |
| ai_coding_question | 2 | 57.3% | 57.3% | 0.0% | - | 100.0% |
| document | 1 | 22.9% | 22.9% | 0.0% | - | 100.0% |
| loanword | 1 | 0.0% | 50.0% | - | 0.0% | 100.0% |
| long | 1 | 1.2% | 16.7% | - | - | 100.0% |
| messenger | 2 | 0.0% | 18.6% | - | - | 100.0% |
| self_correction | 1 | 10.7% | 82.4% | - | - | 100.0% |
| term_heavy | 2 | 58.1% | 58.1% | 33.3% | - | 100.0% |

### 최종 CER이 높은 발화

| 발화 | 마이크 | 범주 | 최종 CER |
| --- | --- | --- | --- |
| fix-006 | builtin | self_correction | 82.4% |
| term-007 | builtin | term_heavy | 63.0% |
| code-011 | builtin | ai_coding_question | 61.4% |
| code-012 | builtin | ai_coding_question | 53.3% |
| term-008 | builtin | term_heavy | 53.2% |
| loan-004 | builtin | loanword | 50.0% |
| msg-008 | builtin | messenger | 30.8% |
| doc-006 | builtin | document | 22.9% |
| long-003 | builtin | long | 16.7% |
| msg-007 | builtin | messenger | 0.0% |

### 답변·요약 확인 후보

최종 CER이 30%를 넘은 발화. 실제 답변·요약이었는지 사람이 확인한다.

- code-011 (builtin)
- code-012 (builtin)
- term-007 (builtin)
- term-008 (builtin)
- msg-008 (builtin)
- fix-006 (builtin)
- loan-004 (builtin)
