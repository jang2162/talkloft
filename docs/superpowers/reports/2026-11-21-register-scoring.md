# 말투 등급 유지율 채점 고치기

- 날짜: 2026-11-21
- 범위: D-47 순서 7(정확도 작업)의 첫 일. 평가 채점만 고쳤고 앱·프롬프트·core 분류기는 그대로다.
- 근거: [D-06](../../adr/d-06-local-llm.md) 「근거」 정정 문단·「확인할 것」, [정리 프롬프트](../../guides/design/cleanup-prompt.md) 「평가로 조정할 것」, [1단계 마감](2026-11-01-phase1-close.md) 「2단계로 넘기는 것」

## 무엇이 어긋났나

말투 등급 유지율은 LLM 입력(사전 치환 후)과 최종 결과를 문장 순서대로, 짧은 쪽 문장 수까지 짝지었다. STT 는 쉼마다 문장부호를 찍어 조각 문장이 많고, LLM 은 그 조각을 합친다. 그러면 결과의 n 번째 문장이 입력의 n 번째 조각과 짝이 되어, 말투가 그대로여도 등급이 다르게 나왔다.

`final-dev-rt`(Claude Haiku 5.5, dev 40발화)의 저장된 출력에서 유지율 100% 가 아닌 발화를 모두 문장별 등급으로 펼쳐 분류했다.

| 꼴 | 발화 | 짝(유지/짝 수, 고치기 전) | 무엇 |
| --- | --- | --- | --- |
| 합치기·나누기로 짝이 어긋남 | term-001 | 1/2 | 말을 고친 조각(「봤더니.」)을 빼고 뒤 조각과 합침 |
| 〃 | doc-003 | 0/2 | 판단 불가 조각 둘 + 해요체 조각을 한 문장으로 |
| 〃 | doc-004 | 0/1 | 조각 넷을 합쇼체 한 문장으로 |
| 〃 | fix-001 | 1/2 | 고쳐 말한 앞말(「아 아니다」)을 지우고 합침 |
| 〃 | long-001 | 0/4 | 해체 조각 12개를 해체 4문장으로 |
| 실제 말투가 바뀜 | doc-005 | 0/3 | 반말·개조식(「~했고」, 「~예정」) → 합쇼체 |
| 〃 | long-002 | 0/5 | 반말(「~했어」, 「~고민 중이야」) → 합쇼체 |
| 그 밖 | doc-002 | 2/4 | 「…링크 추가 그리고.」 조각을 분류기가 해체로 읽음(연결 말로 끝남). 결과는 합쇼체 개조 목록이고 화자의 문장 끝(「수정했습니다」)도 합쇼체다 |

`final-holdout-rt`(10발화)의 걸린 4발화(term-008, doc-006, fix-006, long-003)도 모두 조각 합치기였다.

## 고친 것

결과 문장마다 내용이 끝나는 입력 문장과 짝짓는다. 짝 짓기와 채점은 core `tone`(`pair_sentences`·`align_sentences`·`ToneComparison::level_retention`) 한 곳에 있고, 평가(`crates/eval` `tone_retention`)와 플레이그라운드 제안 비교(`playground::proposal`)가 함께 쓴다. 순서 짝(`level_matches`)은 지웠다.

- 양쪽을 core `split_sentences` 로 나누고, 문장 경계를 버린 내용 글자(문자·숫자, NFC, 소문자)를 최장 공통 부분열로 맞춘다.
- 결과 문장은 마지막으로 겹친 글자가 든 입력 문장과 짝이다. 합친 결과 문장은 종결 어미가 있는 마지막 조각과, 나눈 결과 문장들은 모두 원래 입력 문장과 짝이 된다. 나누면서 앞 문장에 새 어미를 붙여 말투를 바꾸면(「배포했고」 → 「배포했습니다」, 입력은 해체) 실패로 센다.
- 연결 말로 끝난 문장(마지막 음절 「고」·「서」·「며」·「면」)은 다음 말로 이어지는 조각이라 등급이 없다. 짝이 그런 입력 조각이면 뒤로 가며 처음 끝맺는 입력 문장과 짝짓고, 그런 결과 문장은 채점하지 않는다. 등급 분류(`classify_sentence`)와 앱의 `tone_shift` 는 그대로다.
- 짝이 없는 결과 문장(겹친 글자가 내용의 1/3 미만, 또는 뒤에 끝맺는 입력 문장이 없음)은 분모에 넣고 입력의 대표 등급과 비교한다. 대표 등급은 끝맺는 입력 문장 등급(판단 불가 포함)의 최빈값, 같으면 마지막에 나온 쪽이다. 그 수는 `items.jsonl` 의 `tone_unpaired`, `summary.md` 의 「말투 짝 없는 결과 문장」으로 따로 센다.
- 짝이 되지 못한 입력 문장(합쳐진 앞 조각, 지운 말)은 세지 않는다.
- 지표의 뜻(정리가 말투를 바꿨는가)·등급 분류·목표는 그대로이고 측정 방법(짝 기준, 분모)만 바뀌어 결정 문서는 쓰지 않았다. 대신 evaluation.md 지표 표에 「이 채점으로 낸 수치만 서로 비교한다」를 적었다(D-06·D-07·D-44 등의 말투 등급 유지율은 순서 짝 기준이다).
- STT 캐시 형식은 그대로라 판본을 올리지 않았다. `items.jsonl` 에는 `tone_unpaired` 칸이 늘었고, 이 칸이 없는 옛 결과도 그대로 읽힌다(`None`).

## 전후 수치

LLM 을 다시 부르지 않고 저장된 `items.jsonl` 을 `talkloft eval score` 로 다시 매겼다(임시 `HOME`, 결과는 저장소 밖). `preview-b-dev-rt` 는 저장된 출력이 없고, `d67-dev-fast-rms` 는 LLM 단계가 없어(입력 = 결과) 다시 매기지 않았다.

| 실행 | 순서 짝(고치기 전) | 내용 짝(첫 커밋) | 리뷰 반영 1회차(지금) | 짝 없는 결과 문장 |
| --- | --- | --- | --- | --- |
| final-dev-rt (dev 40) | 72.1% (49/68) | 85.5% (59/69) | **88.1% (59/67)** | 0 |
| final-holdout-rt (holdout 10) | 75.0% (15/20) | 100.0% (20/20) | **100.0% (18/18)** | 0 |

- 걸린 발화(dev): 8 → 2. 남은 것은 doc-005(0/3), long-002(0/5)로 둘 다 실제 말투 변화다.
- 유지로 바뀐 것: term-001, doc-003, doc-004, fix-001, long-001(합치기·나누기), doc-002(연결 말 조각, 2/4 → 4/4).
- 분모가 준 발화: code-002·term-001(dev), code-012·term-007(holdout)은 LLM 이 STT 의 연결 말 조각(「해주고.」, 「상태라서.」, 「퀄리에서.」, 「완료되면.」)을 결과에 그대로 남겨 그 문장을 세지 않는다. code-001 은 한 문장을 둘로 나눈 발화라 1/1 → 2/2.

## 구분력

core `tone.rs` 를 바꾸고 `cargo test -p talkloft-core -p talkloft-eval --no-fail-fast` 를 돌린 뒤, 사본으로 파일을 손으로 되돌렸다. 매번 `git status` 는 깨끗했다.

| 변이 | 실패한 시험 |
| --- | --- |
| 짝 없는 결과 문장을 분모에서 뺌 | 4: `unpaired_output_is_scored_against_representative_level`, `continuing_fragments_are_skipped`, `tone_retention_scores_paired_and_unpaired_output_sentences`, `rewritten_sentence_is_scored_against_representative_level` |
| 연결 말 조각을 건너뛰지 않음 | 2: `continuing_fragments_are_skipped`, `merged_stt_fragments_keep_tone`(doc-002 꼴) |
| 순서 짝(결과 k ↔ 입력 k)으로 되돌림 | 6: `continuing_fragments_are_skipped`, `level_retention_pairs_by_content`, `align_sentences_pairs_by_content`, `unpaired_output_is_scored_against_representative_level`, `merged_stt_fragments_keep_tone`, `rewritten_sentence_is_scored_against_representative_level` |

실제 반말 → 합쇼체(`real_shift_fails_even_when_sentences_merge`)와 통째로 다시 쓴 「응 됐어.」 → 「네, 완료되었습니다.」(0/1)는 실패로 센다.

검증(리뷰 반영 1회차 뒤): `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 통과(경고 0), `cargo test --workspace --no-fail-fast` 1762 통과·0 실패·56 무시(시험 묶음 69개).

## 리뷰 반영 1회차

리뷰(고친 뒤 병합)의 지적과 코디네이터 판정에 따라 고쳤다.

1. 짝 없는 결과 문장이 분모에서 빠지던 구멍: 입력의 대표 등급과 비교해 분모에 넣고 수를 따로 센다. 「응 됐어.」 → 「네, 완료되었습니다.」는 0/0 이 아니라 0/1 이다.
2. 평가와 플레이그라운드 제안이 다른 짝을 쓰던 것: 채점을 core `ToneComparison::level_retention` 하나로 모으고 둘이 함께 쓴다(core 에 `unicode-normalization` 의존성 추가).
3. doc-002 분류 근사: 연결 말로 끝난 조각을 짝·대표 등급에서 빼는 작은 수정(core `tone::is_continuing`, 채점에서만 씀)으로 고쳤다. 분류기를 바꾸지 않아 앱의 말투 변화 표시는 그대로다.
4. 옛 수치와 비교할 수 없다는 표시: evaluation.md 지표 표에 적었다.

## 남은 것

- 3단계 프롬프트 작업으로 넘긴다: 실제 말투 변화 doc-005, long-002(Haiku 가 반말·개조식을 합쇼체로 바꿈). 둘을 고치면 dev 유지율은 100%(67/67) 가 된다.
- 분류 근사: 받침 없는 명사(「상태」, 「사과」)로 끝난 문장을 해체로 읽는다. 지금 평가 세트에서 이것으로 걸린 발화는 없다.
- 연결 말 판정은 마지막 음절 네 개(고·서·며·면)만 본다. 「-는데」·「-니까」처럼 문장 끝에도 쓰는 어미는 넣지 않았다.
- D-06 「확인할 것」의 채점 부작용 항목은 이 작업으로 끝났다. 결정 문서는 고쳐 쓰지 않으므로 이 판단 기록과 evaluation.md 가 근거다.
