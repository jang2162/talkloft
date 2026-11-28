# D-76 작업 B 판단 기록: 언어 팩 설정·합친 사전·CLI

- 날짜: 2026-11-26. 브랜치 `feat/language-packs-b`(시작 커밋 `cd740e4`). 무음 트랙.
- 원본: [D-76](../../adr/d-76-language-packs.md) 「구현 나누기」 B 줄. 설계: [언어 팩](../../guides/design/language-packs.md) 「설정과 합친 사전」·「CLI」·「트레이스」(이 작업이 더함), [설정](../../guides/design/config.md) 「dictionary.yaml」, [저장소](../../guides/design/storage.md) 「설정 DB」, [동기화](../../guides/design/sync.md) 「동기화 몫」.

## 한 것

- **설정(`talkloft-config`):** `Dictionary::language`(`DictionaryLanguage`: `primary`·`mixed`·`pack_dictionary`·`hide`), `Profile::language`(`ProfileLanguage`: `primary`·`mixed`), `SttConfig::language` 를 `Option<Option<String>>`(생략 = 팩 따름, `null` = 자동 감지)로. 설정 DB 값 `DictionaryValue::language`(문서 행) — 가져오기·내보내기(`dictionary.yaml` 맨 위 `language:`)·합치기(키마다)·미리보기·값 채우기. 검증: 주 언어 팩이 이 기기에 있는가(지금은 내장 팩), 혼용 언어 2개 이하·두 번 없음·그 팩의 `mixed` 칸에 있음, 프로필 쪽도 같다.
- **합친 사전:** `packs::merge_dictionary`(사용자 > 혼용 칸 > 바탕 칸, `hide`·`pack_dictionary`), `ConfigSet::language_choice`·`resolve_language`·`stt_language`, `ResolvedLanguage`, `PackSource`(`bundled`·`imported`·`file`), `packs::schema_text`.
- **새 설정 DB 의 처음 사전을 비움:** `defaults/dictionary.yaml` 은 `vocabulary: []`·`replacements: []`(`language` 는 주석), `defaults/config.yaml`·`config.android.yaml` 의 `stt.language: ko` 는 주석. 1단계 처음 사전은 시험 고정 파일 `crates/config/tests/fixtures/phase1-dictionary.yaml` 로 옮겼다.
- **설정 DB 3판(`talkloft-store`):** `0003_language.sql`(`language_pack` 표). 판 올리기 전 `settings.db.bak-2`(이미 있는 `open_app` 의 백업 규칙 그대로).
- **동기화:** `Scope::of(Document, "language") = Dictionary`, 사전 몫의 테이블에 `Document`. host `rows.rs` 가 `language` 문서 행을 읽고 쓴다.
- **조립(`talkloft-host`):** `Assembly` 가 기본과 모든 프로필의 고르기마다 `AssembledLanguage`(합친 사전 + 팩의 붙는 꼴 방식 치환기)를 미리 만든다. `language(profile)`·`replacer(profile)`(서명 바뀜)·`cleaner(profile, source)`·`stt_settings(profile)`(합친 사전 용어, 팩을 따른 언어, `language_pack`).
- **core:** `Cleaner::for_set`, `Replacer::for_language`, `run_pack_tests`·`PackTestFailure`, `SttSettings::language_pack`·`LanguagePackRef`, 트레이스 `stt_params_json.language_pack`, `layers_json.language`, 플레이그라운드(프롬프트 보기·다시 돌리기·변경안 버전)가 프로필마다 언어를 고른다, `prompt_view_with_language`, 층 목록에 `language`.
- **CLI:** `talkloft packs list·show·check·test·schema`, `prompt show --pack <id·파일> [--mixed …]`.
- **부르는 쪽:** 데스크톱 받아쓰기(정리기 두 자리·치환기 두 자리)·플레이그라운드 조립·설정 화면의 STT 언어 표시, runtime 시험, CLI 평가.
- **문서:** `language-packs.md`(상태, 「설정과 합친 사전」·「기존 사용자와 새 사용자」·코드 표·「CLI」·「트레이스」, YAML 예시 둘), `config.md`(사전 예시를 새 처음 값과 「사용자가 고친 사전의 예」로 나눔, `stt.language` 줄, 검증 문단, CLI 표), `storage.md`·`sync.md`·`playground.md` 의 해당 줄.

## 「기존 사용자의 정리 결과가 바뀌지 않는다」의 근거

D-76 「구현 나누기」 끝 문단대로 `dev` 평가 대신 시험이 근거다.

- config `tests/language.rs` `old_and_new_settings_dbs_merge_to_the_phase1_dictionary`: 옛 설정 DB(1단계 네 줄이 사용자 행)와 새 설정 DB(빈 사전)의 합친 사전이 1단계 사전과 항목·순서까지 같고, 언어 층이 내장 기본값, STT 언어가 `ko` 다(프로필마다).
- host `src/tests.rs` `old_and_new_settings_dbs_dictate_exactly_like_phase1`: 두 DB 에서 치환 결과(조사·「들」 붙은 꼴 포함), STT 요청의 언어·용어, 프로필마다의 정리 프롬프트 버전 ID 가 1단계 조립(`Replacer::new(1단계 사전)`, `Cleaner::new(…, 1단계 사전, …)` = 내장 언어 층. 작업 A 가 바이트 동일을 시험으로 고정)과 같다.
- store `version_two_upgrades_to_three_with_a_backup_and_keeps_the_rows`: 2판의 사용자 행이 3판에서 그대로이고 `settings.db.bak-2` 가 2판 스키마다.
- 앱은 사용자 행을 지우거나 고치지 않는다(D-27). `resolving_never_touches_the_user_rows` 가 합친 사전을 만들어도 설정 값이 그대로인지 본다.

## 브리프에 없던 판단

1. **`language_pack` 표를 이 작업의 3판에 함께 만들었다.** 브리프는 판 올리기만 B 로 두고 표는 C 다(D-76). 표를 C 가 만들면 판을 한 번 더(4판) 올려야 해서, storage.md 가 이미 정한 열(`id` PK, `revision`, `body`, 공통 열)로 지금 만들고 쓰는 일만 C 에 남겼다. 동기화하지 않으므로 `updated_by` 는 없다. C 가 열을 바꿔야 하면 4판이 된다.
2. **판을 올린 까닭을 마이그레이션 머리에 적었다.** `language` 행은 테이블을 바꾸지 않지만, 2판 앱은 모르는 문서 이름을 「읽지 못함」으로 본다(`rows.rs` 「이 판이 모르는 문서 몫이다」). 판을 올리면 2판 앱이 「더 새 판」으로 알아보고, 동기화 봉투의 `schema` 로 2판 기기가 받은 `language` 행을 보류한다.
3. **`SttConfig::language` 를 프로필과 같은 `Option<Option<String>>` 으로 바꿨다.** 생략과 `null` 을 갈라야 「생략 = 팩 따름」이 된다. 내장 기본값도 생략이다. 그래서 기본 YAML 의 `stt.language: ko` 를 주석으로 바꿨다 — 그대로 두면 처음 값 넣기가 「내장 기본값과 다르다」며 `ko` 를 사용자 값으로 저장하고, 주 언어 팩을 바꿔도 STT 언어가 따라오지 않는다. 1단계 처음 값 넣기는 그 줄을 걸렀으므로 옛 설정 DB 에도 없다.
4. **프로필이 `primary` 만 바꾸고 물려받은 `mixed` 가 그 팩에 없으면 프로필의 `language.primary` 에 오류를 낸다.** 「생략 = 사전 몫의 값」 규칙을 그대로 두고, 고칠 곳(그 프로필)을 가리키게 했다. 조용히 `[]` 로 바꾸지 않는다. 설정 화면(작업 C)은 프로필 언어를 바꿀 때 `mixed` 를 함께 쓰면 된다.
5. **`hide` 는 팩 항목에만 걸린다.** 사용자 항목은 사용자가 지운다. `hide` 의 키가 팩에 없어도 오류가 아니다(D-76 「팩 새 판에서 사라진 항목」).
6. **`language` 문서의 가져오기 합치기는 최상위 키마다다**(`primary`·`mixed`·`pack_dictionary`·`hide`). 프로필 문서의 `default` 와 같은 규칙이다. `hide` 는 통째로 바뀐다.
7. **사전 화면·통계는 사용자 사전만 본다.** 데스크톱 사전 화면, ffi 의 사전 보기, `stats` 의 「안 쓰인 규칙」, 플레이그라운드 저장의 용어는 `ConfigSet::dictionary`(사용자 행)를 그대로 쓴다. 팩 항목은 지울 수 없고 `hide` 로 끄는 것이라 「내 사전」과 섞지 않았다. 그래서 **새 설치의 사전 화면은 비어 보인다** — 팩 항목은 적용되지만 「팩에서」 묶음(작업 C)이 생기기 전까지 화면에 없다(아래 「사람이 확인할 것」).
8. **평가(`talkloft eval`) 한 실행의 치환기는 사전 몫의 고르기다.** 평가 환경의 `replacer()` 는 프로필을 받지 않는다. 프로필마다 다른 팩을 고르는 평가는 작업 D 의 `--pack`·`--mixed` 가 잇는다. 정리기는 프로필마다 `Assembly::cleaner` 다.
9. **말투 방식(`text.formality`)은 앱 흐름에 넘기지 않았다.** 트레이스·미리보기의 말투 비교는 `ko_speech_levels` 그대로다. 한국어 팩만 있는 동안 결과가 같고, `none` 팩이 생기는 작업 D 가 잇는다.
10. **`PackSource::File` 을 더했다.** `prompt show --pack` 으로 쓴 팩 파일(가져오지 않음)의 출처다. 작업 D 의 `eval --pack` 도 쓸 수 있다.
11. **`packs check --license <SPDX>`.** D-76 은 `packs check` 가 라이선스를 본다고만 했다. 가져온 팩의 `license` 는 막지 않는 규칙(D-76 「형식」)과 저장소 팩은 MIT 여야 하는 CI 규칙(작업 E)이 갈려, 기본은 보이기만 하고 `--license MIT` 를 주면 다른 값을 실패로 했다.
12. **`prompt show --pack` 의 `--mixed` 기본값은 설정(그 프로필)의 혼용 언어 중 그 팩에 있는 것**이다. 한국어 팩을 그대로 주면 지금 프롬프트와 버전이 같다(CLI 시험). `--mixed ""` 는 혼용 없음.
13. **`prompt show --layers`·MCP `get_prompt` 의 층이 8개에서 9개가 됐다**(`base_template` 다음 `language`, 출처 `language_pack`). 층 목록을 자리로 읽는 에이전트·스킬이 있으면 한 칸 밀린다.
14. **core 플레이그라운드 시험의 사전은 `pack_dictionary: false` 로 팩 사전을 껐다.** 그 시험들은 사전 한 줄의 치환 수와 프롬프트를 센다. 팩 사전이 얹히는 것은 config·host 시험이 본다.
15. **`SettingsSource::Fixed` 를 `Box<Settings>` 로 바꿨다.** `DictionaryValue` 에 문서가 늘어 clippy `large_enum_variant` 에 걸렸다.

## 경계를 넘은 곳 (코디네이터 판정 필요)

- **`crates/ffi` 두 줄을 고쳤다.** 브리프는 ffi 를 건드리지 않는다고 했지만, `SttConfig::language` 의 타입이 바뀌어 컴파일되지 않았다. `views.rs` 의 `stt_language` 를 실제 요청 언어(`set.stt_language(None, …)`, 기본이면 `ko`, 자동 감지면 `None` — 옛 값과 같은 뜻)로, `tests.rs` 의 「처음 사전이 비지 않음」을 「비었음」(D-76 새 설정 DB)으로 바꿨다. ffi-c 가 같은 자리를 고치면 늦게 병합되는 쪽이 rebase 한다.
- **`apps/desktop/src-tauri` 를 고쳤다.** 받아쓰기의 정리기·치환기(`Assembly::cleaner`·`replacer(profile)`), 플레이그라운드 조립(`Cleaner::for_set`), 설정 화면의 STT 언어 표시(실제 요청 언어). 화면 문구·바인딩·UI 는 바꾸지 않았다(Tauri 바인딩 재생성 없음).

## 동기화 게이트(D-71 C `SettingsGate`)

새 행과 새 키를 다루는지 host 시험 셋으로 봤다. 게이트 코드는 고치지 않았다.

| 시험 | 본 것 |
| --- | --- |
| `the_language_row_travels_with_the_dictionary_scope` | A 의 `language` 가 B 에 얹히고, B 의 실행 중 STT 용어가 그 고르기를 따르고, 변경 기록 몫이 `dictionary` |
| `a_received_language_pack_missing_here_holds_the_dictionary_scope` | B 에 없는 팩(`ja`)을 고른 받은 값은 사전 몫째 보류, 사유에 `language.primary` |
| `a_received_language_row_with_a_key_this_app_does_not_know_is_held` | 이 판이 모르는 `language` 키는 「더 새 판」 보류(프로필의 모르는 키와 같은 길) |

## 검증

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: 통과.
- `cargo test --workspace --no-fail-fast`: 통과 2162 · 실패 0 · 무시 57.
- CLI 손 확인: `talkloft packs list`·`show ko --mixed en`·`check packs/ko --license MIT`·`test packs/ko`, `packs schema` 가 `packs/pack.schema.json` 과 같음.

## 구분력 실증

코드를 커밋(`1f966f3`)한 뒤 프로덕션 쪽을 하나씩 되돌려 `--no-fail-fast` 로 돌리고 `git checkout HEAD -- <파일>` 로 복구했다. 끝에 코드 쪽 `git status` 는 깨끗했다.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| 합치기가 사용자와 같은 키의 팩 용어를 빼지 않음 | config `user_entries_win_over_pack_entries_with_the_same_key`, `old_and_new_settings_dbs_merge_to_the_phase1_dictionary` |
| `hide.replacements` 무시 | `hide_and_pack_dictionary_take_pack_entries_out_but_never_user_entries` |
| `stt.language` 생략이 팩을 따르지 않음(`None`) | config 넷(`stt_language_falls_back…`, `old_and_new…`, `null_is_a_user_value…`, `unset_keys_are_filled…`), host 둘(`profile_chain_and_stt_settings…`, `old_and_new_settings_dbs_dictate_exactly_like_phase1`) |
| 프로필 `language` 무시 | `mixed_languages_and_profile_overrides_choose_the_layer`, host `a_profile_language_changes_only_that_profiles_dictionary_and_prompt` |
| `Scope::of` 에서 `language` 를 뺌 | sync `config_document_is_never_synced`, host 동기화 셋 |
| 주 언어 팩이 이 기기에 있는지 보지 않음 | `language_choices_are_validated_against_the_packs_on_this_device`, host `a_received_language_pack_missing_here_holds_the_dictionary_scope` |
| `language` 문서 행을 쓰지 않음(`rows.rs`) | host `the_language_row_travels_with_the_dictionary_scope` |
| STT 용어를 사용자 사전에서 | host 셋(`a_profile_language…`, `profile_chain…`, `old_and_new…`) |
| 트레이스에 `language_pack` 을 남기지 않음 | core `the_language_pack_is_recorded_in_stt_params` |
| `run_pack_tests` 가 늘 통과 | core `pack_tests_report_the_failing_case_and_what_came_out`, CLI `check_fails_on_errors_and_on_a_license_mismatch_and_test_names_the_failing_case` |
| 3판 마이그레이션을 뺌 | store 여덟(`version_two_upgrades_to_three…`, `tables_match_storage_md`, 판 올리기·백업 시험 여섯) |

## 사람이 확인할 것

- **새 설치의 사전 화면이 빈다**(판단 7). 새 데이터 폴더로 앱을 띄우면 설정 창 「사전」에 항목이 없지만, 「리액트」를 말하면 `React` 로 바뀌어야 한다. 「팩에서」 묶음은 작업 C 다. 화면이 빈 것을 C 전까지 받아들일지 코디네이터가 정한다.
- 기존 데이터 폴더로 앱을 띄우면 설정 DB 가 3판으로 오르고 `settings.db.bak-2` 가 생기며, 사전 화면은 전과 같은 네 줄이다(실제 데이터 폴더라 에이전트가 하지 않았다).

## 남은 것

- 작업 C: 가져온 팩(`language_pack` 쓰기, 검증이 가져온 팩도 「이 기기에 있는 팩」으로 보게 — 지금 `validate.rs` `language_problems` 와 `ConfigSet::resolve_language` 가 내장 팩만 본다), 설정 화면(받아쓰기 언어·섞어 쓰는 언어·자동 감지 칸, 사전 화면의 「팩에서」), 첫 열기 `changelog`. 언어 문서 한 키를 바꾸는 `Change`(설정 화면용)도 C 가 더한다 — 지금은 가져오기 합치기와 프로필 키 바꾸기로만 쓴다.
- 작업 D: 말투 방식 `none` 을 트레이스·평가 흐름에 넘기기, `eval --pack`·`--mixed`(`PackSource::File`).
- 작업 F: 보류 사유(`language.primary`)의 「동기화」 화면 문구.

## 지침 보고

- `AGENTS.md`·구현 안내에는 고칠 것이 없었다. 다만 계약의 「`crates/ffi` 는 건드리지 않는다」는 config 타입을 바꾸는 작업과 부딪힌다. 다음 브리프의 경계 줄에 「config·host 의 공개 타입을 바꿔 ffi 가 컴파일되지 않으면 최소한으로 고치고 보고한다」를 넣으면 같은 판단을 되풀이하지 않는다(자리: 코디네이터 브리프의 「경계」 절).

## 리뷰 반영 (2026-11-28)

리뷰 판정 「고친 뒤 병합」. 코디네이터 판정대로 지적 1(막음)을 판 올림의 `hide` 로 막고, 지적 2·3·4 를 반영했다. rebase 중 main 에 들어온 D-72 C(ffi 세션)·D-74 D(설정 묶음)를 B 의 서명·합친 사전·언어 층에 맞췄다.

### 지적 1: 1단계 처음 사전을 고친 사용자의 항목이 팩에서 되살아남

- **규칙:** 설정 DB 를 2판(1판 포함)에서 3판으로 올릴 때, 1단계 처음 사전 항목(`settings::PHASE1_VOCABULARY`·`PHASE1_REPLACEMENTS`) 중 이 기기 사용자 행(톰스톤 아닌 행)에 없는 것을 문서 행 `language` 의 `hide` 로 적는다. 톰스톤 유무와 상관없이 「처음 사전에 있었는데 지금 없다」로 판정한다. 끌 것이 없으면 행을 만들지 않는다. 새 설정 DB 는 해당 없다.
- **자리:** `0003_language.sql` 이 표 `settings_upgrade(step)` 를 더하고, 행이 하나라도 있던 DB 에만 `phase1_dictionary` 를 남긴다. host `SettingsDb::open` 의 `finish_upgrades` 가 한 쓰기 트랜잭션에서 `hide` 를 적고 그 행을 지운다(사이에 죽으면 다음 열기가 이어 한다). store 는 이름의 뜻을 모르고, 1단계 키와 `hide` 문서는 config(`settings::phase1_language`), 기기 ID 는 host 몫이라 마이그레이션 SQL 에 넣지 않고 둘로 나눴다. 이미 `language` 행이 있으면(톰스톤 포함) 그대로 둔다.
- **시각:** 그 행의 `updated_at` 은 DB 의 가장 이른 `created_at`(처음 값을 넣은 때)이다. 지금 시각으로 쓰면 늦게 3판으로 오른 기기의 판 올림 값이 먼저 오른 기기에서 사람이 고른 언어 값을 행 단위 마지막 수정 우선으로 덮는다(구분력 실증 ②).
- **D-27:** 앱이 쓰는 값이지만 사용자 행을 바꾸지 않고 정리 결과(뜻)를 1단계 그대로 지키는 한 번의 옮겨 적기다. 변경 기록은 남기지 않는다(되돌리면 1단계와 다른 결과가 된다). storage.md 「설정 DB」에 적었다.
- **가져오기·내보내기:** 내보낸 `dictionary.yaml` 맨 위에 `language: { hide: … }` 로 보이고 다시 가져오면 같은 값이다. `language:` 가 없는 파일로 바꾸기 가져오기를 하면 `hide` 도 빠져 팩 항목이 다시 쓰인다(가져오기의 뜻 그대로). 판 올림은 다시 돌지 않는다.
- **동기화:** `hide` 는 사전 몫으로 오간다. 한 기기에서만 지운 처음 항목도 그 톰스톤과 `hide` 가 함께 이겨 두 기기 모두 1단계처럼 받아쓴다. **대가:** 기기 하나가 아직 2판인 동안 그 기기에서 지운 처음 항목은 이미 3판인 기기에서 `hide` 가 되지 않는다(그 기기의 판 올림은 끝났다). 팩 항목이 다시 보이고, 「팩에서」 묶음(작업 C)에서 끈다. language-packs.md 「기존 사용자와 새 사용자」에 적었다.
- **결정 문서:** 코디네이터 판정대로 판단 기록과 설계 문서(language-packs.md·storage.md·sync.md)에 적었다. D-76 「기존 사용자」 문단을 보완하는 새 결정 번호는 만들지 않았다 — 필요하면 코디네이터가 정한다.

| 시험 | 본 것 |
| --- | --- |
| host `an_edited_phase1_dictionary_still_dictates_like_phase1_after_the_upgrade` | 리뷰어 재현 넷(용어·치환을 지움, 사전을 비움, `리액트` → `리 액트`, 더하고 순서를 바꿈)을 실제 2판 DB → 3판 올림으로. 치환·STT 언어·용어·정리 프롬프트 판 ID 가 사용자 사전만으로 조립한 1단계와 같다(프로필마다). `hide` 값, 내보내기에 보이고 다시 가져와도 같음, `language:` 없는 파일로 바꾸면 빠지고 다시 열어도 되살아나지 않음 |
| host `old_and_new_settings_dbs_dictate_exactly_like_phase1` | 옛 설정 DB 를 실제 2판 DB 를 올려 만들도록 바꿨다. 고치지 않은 사전은 `language` 행을 만들지 않는다 |
| host `a_phase1_item_removed_on_one_device_stays_off_on_both_after_upgrading_and_syncing` | A 만 지운 1단계 항목이 동기화 뒤 두 기기 모두에서 꺼짐(`hide` 와 톰스톤), 치환도 1단계처럼 |
| host `a_language_choice_made_after_upgrading_beats_another_devices_upgrade_hide` | 먼저 오른 A 에서 사람이 고른 `mixed: []`(판 올림 `hide` 를 지킨 합치기)가 늦게 오른 B 의 판 올림 값을 이긴다 |
| config `the_upgrade_hides_exactly_the_missing_phase1_initial_entries` | 끄는 키가 1단계 처음 사전 고정 파일 그대로, 빠진 것만 끔 |
| store `only_a_used_database_gets_the_phase1_dictionary_step_and_finishing_it_removes_it` | 새 DB·빈 2판 DB 에는 할 일이 없고 쓰던 2판 DB 에만 있음, 톰스톤도 가장 이른 시각에 듦, 끝내면 지워지고 다시 열어도 없음 |

### 지적 2·3·4

- **2(문서):** 3판 기기의 모든 행이 2판 기기에서 `newer_schema` 로 보류되는 대가를 sync.md(몫 절, 「보류」 표)와 language-packs.md 「기존 사용자와 새 사용자」에 적었다.
- **3:** `crates/sync/src/client.rs` 주석과 sync.md 「보류」 줄을 「프로필·사전·프롬프트 셋」으로.
- **4:** 내보낸 `config.yaml` 이 저장하지 않은 `stt.language` 를 지금 고른 주 언어 팩의 값으로 기본값 주석 줄(`# language: ko  # 기본값`)에 쓴다. config 시험 `unset_config_keys_are_written_as_commented_defaults` 가 본다. 주석을 풀면 그 값으로 고정된다는 것을 config.md 에 적었다.

### rebase 와 main 의 새 코드

- 로컬 main(`12c6267`, D-70 D·D-72 C·D-74 D 병합) 위로 올렸다. 충돌은 `apps/cli/src/eval/pipeline.rs` 의 `use` 한 줄(B 가 뺀 `Cleaner`, main 이 더한 `IntegratedPipeline`)뿐이었다.
- **D-72 C ffi 세션:** `assembly.replacer()` → `replacer(profile)`, 정리기를 `Cleaner::new(사용자 사전)` 에서 `Assembly::cleaner`(언어 층·합친 사전, 데스크톱과 같음)로. `session_tests.rs` 의 기대값도 같다.
- **D-74 D 설정 묶음:** D-74 D 판단 기록이 남긴 「D-76 B 가 언어 층을 고르면 묶음에 칸 추가」를 했다. `Bundle` 에 `language: LanguageLayer` 칸(층을 통째로, 가져온 팩도 릴레이가 같게 쓰도록), `dictionary` 는 그 프로필의 합친 사전, `BUNDLE_SCHEMA` 2 → 3(설정 DB 판과 같다는 시험 그대로). 2판 묶음은 `language` 가 없어 내장 기본 층으로 읽는다. 릴레이 세션과 `device_cleaner` 가 `Cleaner::with_language(… &bundle.language …)`, 릴레이 치환은 `Replacer::with_suffixes`, 릴레이 STT 설정에 `language_pack`. 이를 위해 `LanguageLayer`·`PackSource` 에 serde 를 붙였다. relay.md 「설정 묶음의 꼴」을 고쳤다.
- 동등 시험 `relay_parity.rs`: 단계별 길을 데스크톱과 같게(`replacer(profile)`, `Assembly::cleaner`) 바꾸고, `messenger` 프로필을 기본과 다른 층(혼용 칸 없음)으로 두어 그 층으로 정리한 발화가 있는지 센다. 결과 `50 items, guard passed 32, rejected 14, replaced 4, other language layer 11`. host `relay::tests` 둘도 합친 사전·층과 `Assembly::cleaner` 를 견주게 바꿨고, config `a_version_two_bundle_reads_the_built_in_language_layer` 를 더했다.

### 구분력 실증

수정을 커밋한 뒤 프로덕션 쪽을 하나씩 되돌려 `--no-fail-fast` 로 돌리고 `git checkout HEAD -- <파일>` 로 복구했다. 끝에 `git status` 는 깨끗했다.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| ① host 가 판 올림 할 일을 하지 않음 | host `an_edited_phase1…`, 동기화 둘 |
| ② `hide` 행을 지금 시각으로 씀 | host `a_language_choice_made_after_upgrading_beats_another_devices_upgrade_hide` |
| ③ 마이그레이션이 할 일 행을 남기지 않음 | store `only_a_used_database…`, host 셋 |
| ④ 사용자 행에 있는 키도 끔 | config `the_upgrade_hides_exactly…`, host `old_and_new…`·`an_edited…`·동기화 둘 |
| ⑤ 내보내기의 `stt.language` 기본 주석을 뺌 | config `unset_config_keys_are_written_as_commented_defaults` |
| ⑥ 릴레이 세션이 내장 기본 층으로 정리 | host `relay_parity` |
| ⑦ `device_cleaner` 가 내장 기본 층 | host `the_device_cleaner_matches_the_steps_cleaner`, `relay_parity` |
| ⑧ 묶음의 사전이 사용자 사전만 | host `the_bundle_carries_the_resolved_values`·`the_device_cleaner_matches…`, `relay_parity` |
| ⑨ 묶음 `language` 의 serde 기본값을 뺌 | config `a_version_two_bundle_reads_the_built_in_language_layer` |

### 검증 (rebase 한 트리)

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: 통과.
- `cargo test --workspace --no-fail-fast`: 통과 2269 · 실패 0 · 무시 58(101개 시험 실행 파일 합).
- UI·Tauri 바인딩은 바꾸지 않았다(재생성 대상 없음).

### 사람이 확인할 것

- 1단계부터 쓰던 데이터 폴더(사전을 고친 것)로 앱을 띄워 3판 오름 뒤 사전 화면은 전과 같고, 지운 항목(예: 「톡 로프트」)을 말해도 치환되지 않는지. 실제 데이터 폴더라 하지 않았다.
- 릴레이를 쓰는 기기는 릴레이도 이 판으로 올려야 통합 처리가 된다(2판 릴레이는 3판 묶음을 거절해 단계별로 처리). `talkloft relay check` 의 경고 줄이 그것을 보인다.

## 재리뷰 반영 (2026-11-28)

재리뷰 판정 「고친 뒤 병합」. 앞 리뷰의 막음은 풀렸고 새 지적 하나를 고쳤다.

- **판 올림 전 변경 기록의 되돌리기:** 2판 때 남은 사전 변경 기록의 `before` 에는 `language` 가 없어, 3판에서 되돌리면 사전 몫이 통째로 바뀌며 판 올림 `hide` 가 지워지고 지운 1단계 항목이 치환·STT 용어로 되살아났다(재리뷰어 재현). 판 올림 트랜잭션(`finish_upgrades` → `phase1_hide_in_records`)에서 최근 변경 기록의 사전 스냅숏 중 `language` 가 없는 것마다 그 스냅숏의 `phase1_language` 를 넣는다(store `SettingsWrite::set_change_before`). 1단계 네 줄이 다 있는 스냅숏과 읽지 못하는 기록은 그대로다. 시험 host `undoing_a_change_recorded_before_the_upgrade_keeps_the_phase1_result`(재현 그대로: 1단계 → `talkloft`·`톡 로프트` 지움 → `Docker` 더함, 2판으로 내려 올린 뒤 마지막 기록 되돌리기 — `hide` 가 남고 치환·STT 용어·정리 프롬프트 판이 1단계와 같음).
- **구분력:** `phase1_hide_in_records` 를 부르지 않게 되돌리자 위 시험만 실패했다(host 113 통과 · 1 실패). `git checkout HEAD -- crates/host/src/settings/mod.rs` 로 복구, `git status` 깨끗.
- **문서:** storage.md 「설정 DB」(기록 스냅숏에도 넣는다), language-packs.md 「기존 사용자와 새 사용자」(되돌리기 줄, 「1단계 때 내보낸 사전 파일을 바꾸기로 가져오면 지운 1단계 항목이 다시 적용된다」, 「확인할 것(작업 C·F)」), relay.md(2판 릴레이는 3판 묶음을 400 `schema` 로 거절해 발화마다 단계별 폴백 — 앱과 릴레이를 함께 올린다).
- **검증:** main 이 `12c6267` 그대로라 rebase 하지 않았다. `cargo fmt --all --check`·`cargo clippy --workspace --all-targets -- -D warnings` 통과, `cargo test --workspace --no-fail-fast` 통과 2270 · 실패 0 · 무시 58(101개 시험 실행 파일).

### 남은 것 (작업 C·F)

- **작업 C:** 새 3판 기기가 다른 기기의 판 올림 `hide` 를 받기 전에 사람이 거기서 언어를 고르면 그 기기의 `language` 행(`hide` 없음)이 나중 시각이라 이겨, 다른 기기에서도 지운 1단계 항목이 되살아난다. 언어 화면은 받은 `language` 문서 위에서 고친 키만 바꾸고, 동기화 전 첫 고르기가 이 길을 여는지 본다.
- **작업 F:** 첫 동기화 「바꾸기」로 3판 기기를 연결할 때 서버에 `language` 행이 없으면(다른 기기가 아직 2판) 이 기기의 `hide` 가 지워진다. 미리보기의 「이 기기에서 지워짐」 수에는 잡힌다. 연결 화면 문구에서 다룬다.
- 둘 다 코드로 재현하지 않았다(language-packs.md 「확인할 것(작업 C·F)」).

## D-78 위로 rebase (2026-11-28)

- 로컬 main `e43a187`(D-78 병합) 위로 올렸다. 충돌은 `docs/guides/design/storage.md` 머리 두 줄뿐이었고(두 커밋에서 한 번씩) 양쪽을 살렸다: 상태 줄은 이 브랜치의 3판(`language_pack`·`settings_upgrade`), 관련 결정 줄은 D-78 의 `insert_failed` 링크.
- `crates/ffi/src/session.rs`·`session_tests.rs` 는 자동으로 합쳐졌다. FFI 세션이 이 브랜치의 `assembly.replacer(profile)`·`Assembly::cleaner` 와 D-78 의 `report_insert`(`inserted`·`insert_failed`)를 함께 쓴다.
- 검증: `cargo fmt --all --check`·`cargo clippy --workspace --all-targets -- -D warnings` 통과. `cargo test --workspace --no-fail-fast` 통과 2271 · 실패 0 · 무시 58(101개 시험 실행 파일). `scripts/gen-ffi-bindings.sh` 뒤 `crates/ffi/bindings/kotlin` diff 없음, `export_bindings` 뒤 `apps/desktop/ui/src/bindings.ts` diff 없음, `scripts/check-ffi-sensitive.sh` 통과. 동등 시험 `relay_parity`: `50 items, guard passed 32, rejected 14, replaced 4, other language layer 11`.
