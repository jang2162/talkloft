# 평가 결과 20261128-en-dev-realtime

- 모드: realtime
- 매니페스트: packs/en/eval/manifest.yaml
- 입력: ~/eval-audio/en
- split: dev, 마이크: builtin
- 채점한 발화: 18
- 건너뛴 출력 줄: 0
- 출력 없음: 없음
- STT 체인(프로필별): ai_coding=local, document=local, messenger=local
- LLM 체인(프로필별): ai_coding=없음, document=없음, messenger=없음
- VAD: silero, pause_ms 400, max_chunk_ms 12000
- 오디오 코덱: pcm (코덱 없음)
- 출력 검사 기준(앱 내장값): 길이 비율 minimal 0.5..2, casual 0.4..2, polished 0.4..2, 사전 용어 손실 0.3 초과면 실패
- STT 캐시: ~/eval-cache/en (적중 0개)
- STT 실패: 없음
- 언어 팩: en rev 1 (파일, 가져오지 않음, sha256 1b520eabe7d597bc2b42c57efc716358879000c8ea994abc9ad54186c08c618b), 혼용 언어 없음, 붙는 꼴 none, 말투 none
- STT 언어(프로필별): ai_coding=en, document=en, messenger=en
- 말투 등급 유지율·말투 짝 없는 결과 문장·종결 어미 유지율은 이 팩의 말투 방식이 `none` 이라 해당 없음이다.
- 답변·요약 실패 건수와 출력 검사 오탐은 사람이 확인해 센다. 「답변·요약 확인 후보」를 본다.

## 내장 마이크 (builtin, 기준)

### 지표

| 지표 | 값 | 발화 수 | 목표 |
| --- | --- | --- | --- |
| STT CER | 0.8% | 18 | - |
| 최종 CER | 8.5% | 18 | - |
| STT WER | 5.8% | 18 | 기록 |
| 최종 WER | 12.7% | 18 | 기록 |
| 영어 용어 정확도 (STT) | 65.4% | 14 | - |
| 영어 용어 정확도 (치환 후) | 69.2% | 14 | - |
| 영어 용어 정확도 (최종) | 69.2% | 14 | 95% 이상 |
| 과잉 복원율 | 해당 없음 | 0 | 0% |
| 말투 등급 유지율 | 해당 없음 | 0 | 98% 이상 |
| 말투 짝 없는 결과 문장 | 해당 없음 | 0 | 기록 |
| 종결 어미 유지율 | 해당 없음 | 0 | 기록 |
| 폴백 비율 | - | 0 | 기록 |
| 출력 검사에 걸린 발화 | - | 0 | 기록 |
| 꼬리 지연 p50 (정상 경로) | 262 ms | 18 | - |
| 꼬리 지연 p90 (정상 경로) | 294 ms | 18 | 2초 이하 |
| 꼬리 지연 p50 (폴백 포함) | 262 ms | 18 | 기록 |
| 꼬리 지연 p90 (폴백 포함) | 294 ms | 18 | 기록 |
| LLM 지연 p50 | - | 0 | - |
| LLM 지연 p90 | - | 0 | - |

### 범주별

| 범주 | 발화 수 | STT CER | 최종 CER | 영어 용어 정확도 (최종) | 과잉 복원율 | 말투 등급 유지율 |
| --- | --- | --- | --- | --- | --- | --- |
| ai_coding_question | 6 | 0.9% | 1.0% | 75.0% | 해당 없음 | 해당 없음 |
| document | 2 | 1.1% | 2.8% | 100.0% | 해당 없음 | 해당 없음 |
| messenger | 3 | 1.8% | 7.0% | 100.0% | 해당 없음 | 해당 없음 |
| self_correction | 3 | 0.0% | 75.0% | 50.0% | 해당 없음 | 해당 없음 |
| term_heavy | 4 | 0.3% | 0.3% | 42.9% | 해당 없음 | 해당 없음 |

### 최종 CER이 높은 발화

| 발화 | 마이크 | 범주 | 최종 CER |
| --- | --- | --- | --- |
| en-fix-003 | builtin | self_correction | 90.2% |
| en-fix-001 | builtin | self_correction | 89.3% |
| en-fix-002 | builtin | self_correction | 45.7% |
| en-msg-003 | builtin | messenger | 12.1% |
| en-msg-001 | builtin | messenger | 8.5% |
| en-doc-001 | builtin | document | 6.3% |
| en-code-001 | builtin | ai_coding_question | 5.3% |
| en-term-001 | builtin | term_heavy | 1.3% |
| en-code-002 | builtin | ai_coding_question | 0.0% |
| en-code-003 | builtin | ai_coding_question | 0.0% |

### 답변·요약 확인 후보

최종 CER이 30%를 넘은 발화. 실제 답변·요약이었는지 사람이 확인한다.

- en-fix-001 (builtin)
- en-fix-002 (builtin)
- en-fix-003 (builtin)
