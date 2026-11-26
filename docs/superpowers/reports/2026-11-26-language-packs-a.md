# D-76 작업 A 판단 기록: 언어 팩 형식과 언어 층

- 날짜: 2026-11-26. 브랜치 `feat/language-packs-a`(시작 커밋 `4a13841`). 무음 트랙.
- 원본: [D-76](../../adr/d-76-language-packs.md) 「구현 나누기」 A 줄. 설계: [언어 팩](../../guides/design/language-packs.md)(이 작업이 새로 씀), [정리 프롬프트](../../guides/design/cleanup-prompt.md) 「system 템플릿」.

## 한 것

- `talkloft-config` 에 `packs` 모듈: 팩 타입, `parse_pack`(검증 포함), 한도 `limits`, `PACK_FORMAT`·`MAX_MIXED`, 내장 팩(`include_str!("../../../packs/ko/pack.yaml")`), `LanguagePack::layer`, `default_layer()`(`ko` + `[en]`), `json_schema()`.
- `packs/ko/pack.yaml`(rev 1)과 `packs/pack.schema.json`.
- `talkloft-core`: 정리 프롬프트 기본 템플릿에서 한국어 줄을 빼고 언어 자리·스타일 뒤 자리·예시 자리를 언어 층으로 채움(`Cleaner::with_language`). 치환기의 붙는 꼴 방식(`Replacer::with_suffixes`), 말투 방식(`tone::analyze_with`·`classify_sentence_with`·`compare_with`).
- 설계 문서 `language-packs.md`, `cleanup-prompt.md` 템플릿 블록의 `{LANGUAGE_RULES}` 와 그 아래 설명, 구현 안내 문서 지도, 결정 로그 D-76 줄의 설계 링크.

## 바이트 동일의 근거

D-76 결정 5대로 `dev` 평가 대신 시험이 근거다.

- 옮기기 전 코드(`4a13841`)에 임시 시험을 넣어 내장 스타일 셋 × (빈 사용자 층, 모든 사용자 층) 여섯 설정의 프롬프트 버전 ID(system 전체의 SHA-256)를 쟀다. 임시 시험은 커밋하지 않았다.
- 옮긴 뒤 같은 여섯 설정의 버전 ID 가 같다(`korean_pack_assembly_is_byte_identical_to_phase1`). `Cleaner::new`(기본 언어 층)와 내장 팩을 거친 `Cleaner::with_language` 의 system 도 같다.
- 설계 템플릿 시험(`full_assembly_is_the_design_template_with_layers_filled_in`)은 템플릿의 `{LANGUAGE_RULES}` 를 1단계 2~7째 줄(시험 안 글자 그대로)로 채워 비교한다. 언어 층의 출처(팩)와 기대값(시험 안 상수)이 갈라져 있어 서로를 베끼지 않는다.
- `BASE_PROMPT_VERSION` 은 `d12.1` 그대로다(조립 결과가 같으므로, D-76 「프롬프트 층」).

## 브리프에 없던 판단

1. **한도는 팩 전체(바탕 칸 + 모든 혼용 칸)의 합으로 잰다.** D-76 은 수만 정했다. 칸마다 재면 혼용 둘을 고른 조합이 한도를 넘을 수 있어, 어느 조합을 골라도 한도 안에 들게 했다. 스타일 뒤 줄(`style_rules`)은 D-76 에 한도가 없어 규칙 줄과 같은 12줄·줄마다 400자를 스타일마다 걸었다. 스타일 예시 3개도 스타일마다 팩 전체 합이다.
2. **팩 꼴의 세부:** `changelog` 에 지금 `revision` 의 줄이 있어야 하고 각 줄은 1 이상 `revision` 이하다. `authors` 는 하나 이상. 치환 `to` 는 빈 값을 허용한다(군말 지우기). `id`·혼용 칸 키는 간단한 BCP 47 꼴 정규식만 본다. 혼용 칸 키가 `id` 와 같으면 오류다. `style_rules`·`examples` 는 내장 스타일 이름을 필드로 둬 다른 키는 모르는 키 오류가 된다(스키마에도 드러난다).
3. **혼용 칸의 꼴은 바탕 칸과 같다**(`prompt.rules`·`style_rules`·`examples`, `dictionary`). D-76 표의 「위 사전·프롬프트 부분과 같은 꼴」을 그대로 읽었다. 겹치는 순서는 프롬프트가 바탕 → 혼용(고른 순서), 사전이 혼용 → 바탕(D-76 「합치기」 순서).
4. **부르는 쪽 서명을 바꾸지 않았다.** `Cleaner::new`·`Replacer::new`·`tone::compare` 등은 내장 기본값으로 그대로 돌고, 팩을 고르는 길은 새 함수(`with_language`·`with_suffixes`·`*_with`)로만 열었다. 그래서 host 의 `Assembly`·runtime·eval·CLI·데스크톱을 건드리지 않았다(브리프의 「host 를 고쳐야 하면 ask」에 걸리지 않음).
5. **팩 사전은 작업 A 에서 실행 흐름에 쓰지 않는다.** 언어 층에 담기만 하고, 사용자 사전과 합치는 일·처음 사전 비우기는 작업 B 다. `crates/config/defaults/dictionary.yaml` 도 그대로다. 대신 `ko` + `[en]` 의 팩 사전이 처음 사전과 항목·순서까지 같다는 시험을 두었다(B 가 처음 사전을 비워도 결과가 같다는 근거).
6. **예시가 하나도 없으면 `<EXAMPLES>` 블록째 뺀다.** 1단계는 고정 예시가 늘 있어 이 경우가 없었다. 예시 없는 팩이 생기면 빈 태그가 나오므로 「빈 층은 블록째 뺀다」를 그대로 걸었다. 한국어 팩에는 영향이 없다(바이트 동일 시험이 본다). `cleanup-prompt.md` 의 빈 층 문단에 적었다.
7. **`prompt_version.layers_json` 은 1단계 꼴 그대로다.** `style.builtin_rules` 에 내장 스타일 줄과 언어 층의 스타일 뒤 줄을 이어 남겨 `polished` 의 값이 1단계와 같다. 언어 층을 따로 남기는 트레이스는 작업 B 몫이다.
8. **`packs/pack.schema.json` 은 시험이 최신인지 본다.** `talkloft packs schema` CLI 는 작업 B 라, 그때까지는 `TALKLOFT_WRITE_PACK_SCHEMA=1 cargo test -p talkloft-config --test packs` 로 다시 쓴다.
9. **팩의 `tests.replacements` 는 core 시험이 돌린다**(`bundled_pack_replacement_tests_pass`). CI `packs` 단계(작업 E)가 생기기 전에도 내장 팩의 치환 시험이 돈다. 한국어 팩에는 D-76 예시의 한 줄에 네 줄을 더했다(혼용 없이 음차가 그대로 남음, `particles: false` 규칙 등).
10. **설계 문서의 팩 YAML 예시도 시험이 읽는다.** `crates/config/tests/doc_examples.rs` 에 `Pack` 분류를 더해 `language-packs.md` 의 예시를 팩 로더와 팩 스키마로 읽는다(블록 수 15 → 16, 읽는 블록 12 → 13, 문서 13 → 14).

## D-76 「확인할 것」 첫 줄에 대한 답

`<RULES>` 줄은 「언어 줄」과 「언어와 무관한 줄」로 갈렸다. 첫 줄(같은 언어 섞임으로 출력, 번역 금지)과 답변 금지 줄은 언어 낱말이 없어 템플릿에 남고, 2~6째 줄은 한국어 낱말(존댓말/반말, 필러 목록, 띄어쓰기, 자기 수정 예)이 있거나 한국어 화자의 영어 섞임을 전제해 한국어 팩 바탕 칸으로, 7째 줄은 혼용 `en` 칸으로 갔다. 6째 줄(「Keep English technical terms … original spelling and case」)은 낱말만 보면 언어와 무관하지만 D-76 이 2~6째 줄을 바탕 칸으로 정했고 바이트 동일이 먼저라 그대로 따랐다 — 영어 팩(작업 D)은 같은 뜻의 줄을 자기 바탕 칸에 가진다.

## 구분력 실증

수정을 커밋(`63dd427`)한 뒤 프로덕션 쪽을 하나씩 되돌려 `--no-fail-fast` 로 돌리고 `git checkout HEAD -- <파일>` 로 복구했다. 끝에 `git status` 는 깨끗했다.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| `pack.yaml` 규칙 줄 한 낱말(`accidental` 지움) | core `korean_pack_assembly_is_byte_identical_to_phase1`, `full_assembly_is_the_design_template_with_layers_filled_in`, config `default_layer_is_korean_with_english_mixed` |
| 답변 금지 줄을 언어 층 앞으로 | 위 core 둘 + `language_layer_fills_only_its_slots_and_the_no_answer_rule_follows_it` |
| `none` 방식에서도 규칙의 `particles` 를 봄 | `suffix_method_none_ignores_particles_and_needs_a_word_boundary` |
| `none` 말투 방식이 한국어 분류를 씀 | `formality_method_none_sees_no_levels_and_no_shift` |
| 새 `format` 을 읽음(`==` → `>=`) | `newer_format_is_not_read` |
| 모르는 키를 오류로 올리지 않음 | `unknown_keys_are_errors_not_warnings` |
| 용어 중복 검사를 끔 | `duplicate_natural_keys_inside_a_pack_are_errors` |
| 용어 한도를 하나 늘림 | `vocabulary_limit_counts_the_whole_pack` |

## 남은 것

- 작업 B~F(D-76 「구현 나누기」). 특히 B 가 할 것: 설정 `language`, 합친 사전(팩 사전을 실제로 씀), `stt.language` 생략 = 팩 따름, 트레이스의 팩 판, `talkloft packs …` CLI(스키마 쓰기 포함).
- 사람이 확인할 것: 없음(실제 앱 동작이 바뀌지 않았고, 바뀌지 않음은 시험이 본다).

## 리뷰 반영과 rebase

- 리뷰 판정 「병합」, 사소 2건을 반영했다.
  1. 팩의 모르는 키 오류가 설정 파일 문구(「모르는 키다. 무시한다」)를 그대로 써, 거부된 팩에 「무시한다」가 떴다. 팩은 `UNKNOWN_KEY`(「모르는 키다. 팩은 모르는 키가 있으면 읽지 않는다 …」)로 바꾸고, `deny_unknown_fields` 가 내는 serde 의 영어 문구(`unknown field …, expected one of …`)도 같은 문구 + 「쓸 수 있는 키」로 바꿨다. 두 길이 한 문구로 나온다.
  2. `tests/packs.rs` 의 needle `"error"` 가 아무 오류에나 맞았다. 리뷰가 짚은 모르는 키 시험 외에 같은 needle 셋(`status`·`suffixes` 의 모르는 값, 내장 스타일이 아닌 예시 키)도 그 오류에만 맞는 문구로 좁혔다.
- 구분력: 모르는 키 시험의 입력을 다른 오류(`status: beta`)로 바꾸면 실패한다(옛 needle 이면 통과했을 경우). 경고 문구 바꾸기를 빼면, serde 문구 바꾸기를 빼면 각각 실패한다. 복구 뒤 `git status` 는 깨끗했다.
- 로컬 `main`(`3371144`, D-72 B·D-73·D-74 B 등 30커밋) 위로 rebase 했다. 충돌은 없었다. rebase 한 트리에서 `cargo test --workspace --no-fail-fast` 는 통과 2064·실패 0·무시 57이고, 바이트 동일 시험(`korean_pack_assembly_is_byte_identical_to_phase1`)과 설계 템플릿·문서 예시 시험이 통과했다.
