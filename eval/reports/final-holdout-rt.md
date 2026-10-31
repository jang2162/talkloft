# 평가 결과 final-holdout-rt

- 모드: realtime
- 매니페스트: eval/manifest.yaml
- 입력: ~/talkloft-eval-audio
- split: holdout, 마이크: builtin
- 채점한 발화: 10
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
| STT CER | 32.9% | 10 | - |
| 최종 CER | 41.1% | 10 | - |
| 영어 용어 정확도 (STT) | 18.2% | 5 | - |
| 영어 용어 정확도 (치환 후) | 18.2% | 5 | - |
| 영어 용어 정확도 (최종) | 27.3% | 5 | 95% 이상 |
| 과잉 복원율 | 0.0% | 1 | 0% |
| 말투 등급 유지율 | 75.0% | 10 | 98% 이상 |
| 종결 어미 유지율 | 64.7% | 10 | 기록 |
| 폴백 비율 | 20.0% | 10 | 기록 |
| 출력 검사에 걸린 발화 | 11.1% | 9 | 기록 |
| 꼬리 지연 p50 (정상 경로) | 1083 ms | 8 | - |
| 꼬리 지연 p90 (정상 경로) | 1557 ms | 8 | 2초 이하 |
| 꼬리 지연 p50 (폴백 포함) | 1182 ms | 10 | 기록 |
| 꼬리 지연 p90 (폴백 포함) | 2766 ms | 10 | 기록 |
| LLM 지연 p50 | 1013 ms | 10 | - |
| LLM 지연 p90 | 2765 ms | 10 | - |

### 범주별

| 범주 | 발화 수 | STT CER | 최종 CER | 영어 용어 정확도 (최종) | 과잉 복원율 | 말투 등급 유지율 |
| --- | --- | --- | --- | --- | --- | --- |
| ai_coding_question | 2 | 61.8% | 61.8% | 0.0% | - | 100.0% |
| document | 1 | 14.6% | 14.6% | 0.0% | - | 0.0% |
| loanword | 1 | 19.4% | 58.3% | - | 0.0% | 100.0% |
| long | 1 | 8.1% | 20.5% | - | - | 0.0% |
| messenger | 2 | 0.0% | 18.6% | - | - | 100.0% |
| self_correction | 1 | 42.9% | 111.8% | - | - | 66.7% |
| term_heavy | 2 | 58.1% | 45.2% | 50.0% | - | 66.7% |

### 최종 CER이 높은 발화

| 발화 | 마이크 | 범주 | 최종 CER |
| --- | --- | --- | --- |
| fix-006 | builtin | self_correction | 111.8% |
| code-012 | builtin | ai_coding_question | 66.7% |
| term-007 | builtin | term_heavy | 60.9% |
| loan-004 | builtin | loanword | 58.3% |
| code-011 | builtin | ai_coding_question | 56.8% |
| msg-008 | builtin | messenger | 30.8% |
| term-008 | builtin | term_heavy | 29.8% |
| long-003 | builtin | long | 20.5% |
| doc-006 | builtin | document | 14.6% |
| msg-007 | builtin | messenger | 0.0% |

### 답변·요약 확인 후보

최종 CER이 30%를 넘은 발화. 실제 답변·요약이었는지 사람이 확인한다.

- code-011 (builtin)
- code-012 (builtin)
- term-007 (builtin)
- msg-008 (builtin)
- fix-006 (builtin)
- loan-004 (builtin)
