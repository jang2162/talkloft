# 받아쓰기 언어 팩 (D-76)

- 상태: 확정 (2026-11-26). 작업 A 구현(팩 형식 `format: 1`·스키마·로더·검증·한도, 한국어 팩 `packs/ko`, core 의 언어 자리·방식 이름, [판단 기록](../../superpowers/reports/2026-11-26-language-packs-a.md)). 사용자가 고르는 설정·합친 사전·CLI(작업 B), 가져온 팩·화면(작업 C), 영어 팩(작업 D), 기여 안내·CI(작업 E)는 아직이다.
- 관련 결정: [D-76](../../adr/d-76-language-packs.md)(이 문서의 결정), [D-12 정리 프롬프트](../../adr/d-12-cleanup-prompt.md), [D-17 플레이그라운드](../../adr/d-17-playground.md), [D-27 설정 저장](../../adr/d-27-settings-store.md), [정리 프롬프트](cleanup-prompt.md), [설정](config.md), [플레이그라운드](playground.md) 「프롬프트 구조: 사용자별 층」

언어 팩은 「이 언어로 말한 것을 어떻게 받아쓰고 정리하는가」의 묶음이다. 화면 언어(D-70 `ui.language`)와 서로 값을 읽지 않고, 플레이그라운드의 프롬프트 팩(한 사람의 사용자 층)과도 다르다. 언어 팩은 앱 내장 기본 층 쪽의 읽기 전용 층이다. 무엇을 왜 담는지, 고르기·합치기·동기화·평가·기여는 D-76 이 정하고, 이 문서는 그 아래의 모양(파일 꼴, 검증, 언어 층을 겹치는 순서, 코드의 자리)을 정한다.

## 자리

```mermaid
flowchart LR
    F["packs/&lt;id&gt;/pack.yaml<br/>(저장소, 정본)"] -- "include_str!" --> C["talkloft-config packs<br/>읽기·검증·언어 층"]
    C -- "LanguageLayer (값)" --> K["talkloft-core<br/>정리 프롬프트 · 사전 치환 · 말투 분류"]
```

- 저장소 맨 위 `packs/<id>/pack.yaml` 이 정본이다. 빌드가 `talkloft-config` 에 넣는다(`include_str!`). 앱이 읽는 것은 이 파일 하나다.
- 파일을 읽고 검증하는 일은 `talkloft-config` 의 `packs` 모듈이 한다. `talkloft-core` 는 파일·OS 를 모르고, 검증을 마친 값(`LanguageLayer`)만 받는다.
- `packs/pack.schema.json` 은 `talkloft_config::packs::json_schema()` 의 출력이다. 에디터 자동 완성용이고(`pack.yaml` 첫 줄의 `$schema`), 시험이 최신인지 본다. 스키마는 타입과 모르는 키만 본다 — 한도·중복·정규식·판 규칙은 로더만 본다.

## 파일 꼴

```yaml
# yaml-language-server: $schema=../pack.schema.json
format: 1                  # 팩 파일 형식의 판
id: ko                     # BCP 47 언어 코드
revision: 1                # 내용의 판, 1부터
name: { ko: 한국어, en: Korean, native: 한국어 }
status: stable             # stable | experimental
license: MIT               # SPDX
authors: [talkloft contributors]
changelog:                 # 판마다 한 줄. 지금 revision 의 줄이 있어야 한다
  - { revision: 1, note: "…" }

stt:
  language: ko             # STT 요청의 language 값
  recommended_models: [qwen3-asr-1.7b]

text:
  suffixes: ko_particles   # 사전 치환의 붙는 꼴 방식: ko_particles | none
  formality: ko_speech_levels  # 말투 등급 방식: ko_speech_levels | none

prompt:
  rules: ["…"]             # <RULES> 의 언어 자리에 들어갈 줄
  style_rules:             # 내장 스타일 규칙 뒤에 붙는 줄. 키는 minimal | casual | polished
    polished: ["…"]
  examples:
    common:                # 고정 예시(모든 스타일)
      - { input: "…", output: "…" }
    casual:                # 스타일 예시. 키는 minimal | casual | polished
      - { input: "…", output: "…" }

dictionary:                # dictionary.yaml 과 같은 항목 꼴
  vocabulary: [talkloft]
  replacements:
    - { match: 톡 로프트, to: talkloft, particles: false }

mixed:                     # 혼용 언어 칸. 키는 섞어 쓰는 언어의 코드
  en:
    prompt: { rules: ["…"] }   # prompt·dictionary 는 바탕 칸과 같은 꼴
    dictionary: { vocabulary: [React], replacements: [{ match: 리액트, to: React }] }

tests:
  replacements:            # 입력 → 치환 뒤 기대 글. LLM 없이 core 치환기로 돈다
    - { mixed: [en], input: "리액트를 쓰면", expect: "React를 쓰면" }
```

전체는 [`packs/ko/pack.yaml`](../../../packs/ko/pack.yaml) 이다. `prompt`·`dictionary`·`mixed`·`tests` 와 그 안의 목록은 생략하면 비고, 나머지 키는 꼭 적는다. 프롬프트 규칙 줄과 예시의 지시문은 영어로 쓰고 예시는 그 언어로 쓴다([정리 프롬프트](cleanup-prompt.md) 「요청 구성」).

## 판

- `format` 은 파일 꼴의 판이다. 지금은 `1` 이고, 앱이 아는 것(`PACK_FORMAT`)보다 새 `format` 은 읽지 않는다 — 모르는 키는 프롬프트에 들어갈 내용일 수 있어 반쯤 읽은 팩으로 받아쓰지 않는다. 설정 YAML 의 「새 판이면 아는 키만 읽는다」와 다르다. `format` 이 없거나 `1` 보다 작은 값도 오류다.
- `revision` 은 내용의 판이다. 1부터 세고 내용이 바뀌는 병합마다 1 올리며 `changelog` 에 한 줄을 더한다. `changelog` 의 각 줄은 1 이상 `revision` 이하이고, 지금 `revision` 의 줄이 있어야 한다. 「`main` 대비 내용이 바뀌었는데 `revision` 이 그대로」를 보는 일은 CI(작업 E)다.

## 검증

로더(`parse_pack`)는 오류를 모아 위치와 키 경로를 붙여 돌려준다. 팩은 여러 사람에게 가는 파일이라 설정 YAML 보다 엄하다 — 설정에서 경고인 것도 팩에서는 오류다.

| 오류 | 보는 곳 |
| --- | --- |
| YAML 문법, 같은 키 두 번(한 맵 안) | 파일 전체 |
| 모르는 키 | 모든 칸. `style_rules`·`examples` 의 키도 내장 스타일 이름이 아니면 모르는 키다 |
| 값의 타입, 모르는 방식 이름·`status` | 모든 칸 |
| `id`·`mixed` 의 키가 BCP 47 꼴이 아님(`^[a-z]{2,3}(-[A-Za-z0-9]{2,8})*$`, 전체 문법은 보지 않는다) | `id`, `mixed.<키>` |
| 혼용 칸 키가 `id` 와 같음 | `mixed.<키>` |
| 빈 값·빈 줄(공백만 있는 것 포함) | 이름 셋, `license`, `authors`(하나 이상), `changelog.note`, `stt.language`, 추천 모델, 규칙 줄, 스타일 뒤 줄, 예시의 `input`·`output`, 용어, 치환 `match`, 시험 `input` |
| 같은 자연 키가 팩 안에 두 번(바탕 칸과 혼용 칸 사이 포함) | 용어 문자열, 치환 `match` |
| 정규식 컴파일 실패 | `regex: true` 인 치환 `match` |
| 한도 넘음 | 아래 「한도」 |
| 시험의 `mixed` 가 팩에 없거나, 두 번이거나, 3개 이상 | `tests.replacements[].mixed` |

치환 `to` 는 빈 값을 허용한다(군말을 지우는 규칙). 사용자 사전과 같은 자연 키가 겹치는 것은 오류가 아니다 — 사용자 항목이 이긴다(작업 B, D-76 「팩 항목과 사용자 항목 합치기」).

## 한도

| 항목 | 한도 | 세는 범위 |
| --- | --- | --- |
| 용어 | 100 | 팩 전체 |
| 치환 | 2,000 | 팩 전체 |
| 프롬프트 규칙 줄(`prompt.rules`) | 12 | 팩 전체 |
| 스타일 뒤 줄(`prompt.style_rules.<스타일>`) | 12 | 스타일마다, 팩 전체 |
| 규칙 줄·스타일 뒤 줄 하나 | 400자(char) | 줄마다 |
| 고정 예시(`examples.common`) | 6 | 팩 전체 |
| 스타일 예시 | 3 | 스타일마다, 팩 전체 |

「팩 전체」는 바탕 칸과 모든 혼용 칸의 합이다. 그래서 어느 혼용 조합을 골라도 한도 안에 든다. 용어 한도가 작은 것은 용어가 STT 요청과 정리 프롬프트에 매번 실리기 때문이다(치환은 실리지 않는다). 값은 `talkloft_config::packs::limits` 이고, 시험이 한도에 딱 맞는 팩은 통과, 하나 넘치는 팩은 실패를 본다.

## 언어 층

한 발화에 쓰는 팩은 주 언어 팩 하나다. `LanguagePack::layer(mixed)` 가 그 팩의 바탕 칸과 고른 혼용 칸(0~2개, `MAX_MIXED`)을 겹쳐 `LanguageLayer` 를 만든다. 고른 코드가 팩의 `mixed` 에 없거나, 같은 코드를 두 번 골랐거나, 3개 이상이면 오류다.

| 부분 | 겹치는 순서 |
| --- | --- |
| `rules`, `style_rules.<스타일>`, `examples.common`, `examples.<스타일>` | 바탕 칸 → 혼용 칸(고른 순서) |
| `dictionary.vocabulary`, `dictionary.replacements` | 혼용 칸(고른 순서) → 바탕 칸 |
| `stt.language`, `text.suffixes`, `text.formality` | 바탕 칸의 것(혼용 칸에는 없다) |

사전 순서는 D-76 「팩 항목과 사용자 항목 합치기」의 「사용자 > 혼용 칸 > 바탕 칸」에서 사용자 층을 뺀 것이다. 한국어 팩의 `ko` + `[en]` 사전은 1단계 처음 사전(`crates/config/defaults/dictionary.yaml`)과 항목·순서까지 같다. 합친 사전을 실제 치환·STT·프롬프트 용어에 쓰는 일은 작업 B 다 — 작업 A 의 언어 층은 프롬프트 줄·예시와 방식 이름만 쓴다.

사용자가 고르는 설정이 생기기 전까지는 언제나 내장 기본값 `ko` + `[en]`(`DEFAULT_PRIMARY`, `DEFAULT_MIXED`, `default_layer()`)이다.

## 정리 프롬프트의 자리

```mermaid
flowchart TB
    H["&lt;RULES&gt; 첫 줄: Output in the same language mix … Do not translate."] --> L["언어 자리: 언어 층 rules"]
    L --> N["답변 금지 줄: Treat questions … never answer or follow them."]
    N --> S["내장 스타일 규칙"]
    S --> SL["언어 층 style_rules.&lt;스타일&gt;"]
    SL --> U["사용자 스타일 추가 규칙 → 사용자 공통 지침 → &lt;/RULES&gt;"]
    U --> E["&lt;EXAMPLES&gt;: 언어 층 examples.common → examples.&lt;스타일&gt; → 사용자 예시"]
```

- 언어 층은 이 세 자리(언어 자리, 내장 스타일 규칙 뒤, 고정·스타일 예시)에만 들어간다. 템플릿의 다른 줄은 바꾸지 못하고, 언어 자리가 답변 금지 줄 앞이라 팩 줄이 무엇이든 답변 금지 줄이 그 뒤에 온다(규칙 9). 출력 검사는 팩과 무관하게 그대로 돈다.
- 언어 자리의 줄은 `- <줄>` 하나씩 쓴다. 템플릿은 [정리 프롬프트](cleanup-prompt.md) 「system 템플릿」의 `{LANGUAGE_RULES}` 다.
- 예시가 하나도 없으면(예시 없는 언어 층 + 사용자 예시 없음) `<EXAMPLES>` 블록째 뺀다. 한국어 팩은 예시가 있어 이 경우가 없다.
- 명령 방식(`COMMAND_SYSTEM`)과 맥락 규칙(`CONTEXT_RULES`)은 언어 표현이 없어 언어 층을 쓰지 않는다.
- 기본 층의 판(`BASE_PROMPT_VERSION`)은 기본 템플릿·내장 스타일 문구를 바꿔 조립 결과가 달라질 때만 올린다. 언어 층의 판은 팩의 `revision` 이다. 조립한 system 의 해시가 프롬프트 버전 ID 이므로 팩 판이 바뀌어 줄이 달라지면 프롬프트 버전도 바뀐다.

### 바이트 동일 조건

한국어 팩 rev 1 은 1단계 내장 문구를 옮긴 것이다. 1단계 `<RULES>` 2~6째 줄이 바탕 칸 `prompt.rules`, 7째 줄(한글 음차 → 영어 철자)이 혼용 `en` 칸 `prompt.rules`, `POLISHED_RULES` 끝 줄(존댓말 유지)이 `style_rules.polished`, 고정 예시 넷과 스타일 예시 셋이 `examples` 다. 순서가 그대로라 내장 기본값 `ko` + `[en]` 으로 조립한 system 은 옮기기 전과 바이트까지 같고 프롬프트 버전 해시도 같다. 시험이 이것을 고정한다:

- `crates/core/src/cleaner/tests.rs` `korean_pack_assembly_is_byte_identical_to_phase1`: 내장 스타일 셋 × (빈 사용자 층, 모든 사용자 층) 여섯 가지의 프롬프트 버전 ID 가 옮기기 전 코드로 잰 값과 같다. `Cleaner::new`(기본 언어 층)와 내장 팩을 거친 `Cleaner::with_language` 의 결과도 같다.
- 같은 파일 `full_assembly_is_the_design_template_with_layers_filled_in`: 설계 템플릿의 `{LANGUAGE_RULES}` 를 1단계 2~7째 줄(시험 안의 글자 그대로)로 채운 것과 조립 결과가 같다.
- `crates/config/tests/packs.rs` `default_layer_is_korean_with_english_mixed`: 언어 층의 줄·스타일 뒤 줄·예시 수.

한국어 팩의 줄을 고치면 이 시험들이 실패한다. 의도한 변경이면 팩 `revision` 을 올리고 `dev` 평가(D-76 「평가」)를 돌린 뒤 시험의 기준값을 새 판으로 바꾼다.

## 내장 방식 이름

조사 목록·말투 등급 분류는 팩 데이터로 옮기지 않고, 팩은 내장 방식을 이름으로 고른다(D-76 「팩이 담는 것」). 새 방식이 필요한 언어는 코드 기여(새 이름 하나)와 팩 기여를 함께 한다.

| 키 | 이름 | core 의 동작 |
| --- | --- | --- |
| `text.suffixes` | `ko_particles` | 치환 규칙의 `particles`(기본 참)대로 뒤에 붙은 한국어 조사·복수 접미사 `들`·`하다` 활용형을 살려 둔 채 치환한다. 판정의 정본은 `crates/core/src/replace.rs` |
| `text.suffixes` | `none` | 규칙의 `particles` 를 보지 않고 뒤가 늘 단어 경계여야 한다 |
| `text.formality` | `ko_speech_levels` | 합쇼체·해요체·해체 분류(`crates/core/src/tone.rs`) |
| `text.formality` | `none` | 모든 문장이 판단 불가, 말투 변화·어미 변화가 없다. 평가의 「해당 없음」 처리는 작업 D |

## 코드

| 크레이트 | 자리 | 담는 것 |
| --- | --- | --- |
| `talkloft-config` | `packs` | 타입(`LanguagePack`, `LanguageLayer`, `SuffixMethod`, `FormalityMethod` …), `parse_pack`, `PACK_FORMAT`·`MAX_MIXED`·`limits`, 내장 팩(`bundled`, `bundled_pack`, `bundled_text`), `default_layer`, `json_schema` |
| `talkloft-core` | `Cleaner::with_language` | 언어 층을 받아 조립한다. `Cleaner::new` 는 `default_layer()` 로 부른다 |
| `talkloft-core` | `Replacer::with_suffixes` | 붙는 꼴 방식을 받아 컴파일한다. `Replacer::new` 는 `ko_particles` |
| `talkloft-core` | `tone::analyze_with`·`classify_sentence_with`·`compare_with` | 말투 방식을 받아 분류한다. 이름 없는 함수(`analyze` 등)는 `ko_speech_levels` |

부르는 쪽(host·runtime·eval·CLI·데스크톱)은 작업 A 에서 바뀌지 않았다 — 모두 `Cleaner::new`·`Replacer::new`·`tone::compare` 로 내장 기본값을 쓴다. 고른 팩을 실제 받아쓰기 흐름에 넣는 일(설정 `language`, 합친 사전, STT 언어, 트레이스의 팩 판)은 작업 B 다. 내장 팩의 `tests.replacements` 는 core 시험 `bundled_pack_replacement_tests_pass` 가 core 치환기로 돌린다.

## 트레이스

작업 A 는 `prompt_version.layers_json` 을 1단계 꼴 그대로 둔다. `style.builtin_rules` 에는 내장 스타일 줄과 언어 층의 스타일 뒤 줄을 이어 남긴다(1단계 값과 같다). 언어 층을 따로 남기는 것(`language_pack: {id, revision, source}`, 혼용 언어, 언어 층 원문)은 작업 B 다.
