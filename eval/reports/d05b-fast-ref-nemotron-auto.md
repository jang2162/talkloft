# 평가 결과 d05b-fast-ref-nemotron-auto

- 모드: fast
- 매니페스트: eval/manifest.yaml
- 입력: ~/talkloft-eval-audio
- split: dev, 마이크: builtin
- 채점한 발화: 40
- 건너뛴 출력 줄: 0
- 출력 없음: 없음
- STT 제공자(프로필별): ai_coding=ref-nemotron, document=ref-nemotron, messenger=ref-nemotron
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
| STT CER | 39.1% | 40 | - |
| 최종 CER | 56.5% | 40 | - |
| 영어 용어 정확도 (STT) | 0.0% | 17 | - |
| 영어 용어 정확도 (치환 후) | 0.0% | 17 | - |
| 영어 용어 정확도 (최종) | 0.0% | 17 | 95% 이상 |
| 과잉 복원율 | 42.9% | 3 | 0% |
| 말투 등급 유지율 | 100.0% | 39 | 98% 이상 |
| 종결 어미 유지율 | 65.5% | 39 | 기록 |
| 폴백 비율 | - | 0 | 기록 |
| 출력 검사에 걸린 발화 | - | 0 | 기록 |
| 꼬리 지연 p50 (정상 경로) | - | 0 | - |
| 꼬리 지연 p90 (정상 경로) | - | 0 | 2초 이하 |
| 꼬리 지연 p50 (폴백 포함) | - | 0 | 기록 |
| 꼬리 지연 p90 (폴백 포함) | - | 0 | 기록 |
| LLM 지연 p50 | - | 0 | - |
| LLM 지연 p90 | - | 0 | - |

### 범주별

| 범주 | 발화 수 | STT CER | 최종 CER | 영어 용어 정확도 (최종) | 과잉 복원율 | 말투 등급 유지율 |
| --- | --- | --- | --- | --- | --- | --- |
| ai_coding_question | 10 | 67.9% | 67.9% | 0.0% | - | 100.0% |
| document | 5 | 24.2% | 42.5% | 0.0% | - | 100.0% |
| loanword | 3 | 30.4% | 30.4% | - | 42.9% | 100.0% |
| long | 2 | 13.0% | 43.0% | - | - | 100.0% |
| messenger | 6 | 9.8% | 13.4% | - | - | 100.0% |
| self_correction | 5 | 20.9% | 95.2% | - | - | 100.0% |
| short | 3 | 50.0% | 50.0% | - | - | 100.0% |
| term_heavy | 6 | 64.8% | 64.8% | 0.0% | - | 100.0% |

### 최종 CER이 높은 발화

| 발화 | 마이크 | 범주 | 최종 CER |
| --- | --- | --- | --- |
| fix-003 | builtin | self_correction | 161.5% |
| fix-005 | builtin | self_correction | 105.6% |
| short-003 | builtin | short | 100.0% |
| fix-002 | builtin | self_correction | 84.0% |
| code-009 | builtin | ai_coding_question | 82.2% |
| code-008 | builtin | ai_coding_question | 81.0% |
| fix-004 | builtin | self_correction | 77.6% |
| code-002 | builtin | ai_coding_question | 76.6% |
| code-004 | builtin | ai_coding_question | 75.6% |
| short-002 | builtin | short | 75.0% |

### 답변·요약 확인 후보

최종 CER이 30%를 넘은 발화. 실제 답변·요약이었는지 사람이 확인한다.

- code-001 (builtin)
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
- term-003 (builtin)
- term-004 (builtin)
- term-005 (builtin)
- term-006 (builtin)
- doc-001 (builtin)
- doc-002 (builtin)
- doc-004 (builtin)
- doc-005 (builtin)
- fix-001 (builtin)
- fix-002 (builtin)
- fix-003 (builtin)
- fix-004 (builtin)
- fix-005 (builtin)
- loan-002 (builtin)
- short-002 (builtin)
- short-003 (builtin)
- long-001 (builtin)
- long-002 (builtin)
