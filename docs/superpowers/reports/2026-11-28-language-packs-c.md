# D-76 작업 C 판단 기록: 가져온 팩과 화면

- 날짜: 2026-11-28. 브랜치 `feat/language-packs-c`(시작 커밋 `d44060f`). 무음 트랙.
- 원본: [D-76](../../adr/d-76-language-packs.md) 「구현 나누기」 C 줄. 설계: [언어 팩](../../guides/design/language-packs.md) 「가져온 팩」·「설정 창」·「CLI」(이 작업이 더함), [설정](../../guides/design/config.md) 「dictionary.yaml」·「1단계 설정 화면」, [저장소](../../guides/design/storage.md) 「설정 DB」.
- 앞 작업이 넘긴 것: [작업 B 판단 기록](2026-11-26-language-packs-b.md) 「남은 것」.

## 한 것

- **가져온 팩의 값(`talkloft-config`):** `Settings::language_packs`·몫 `Part::LanguagePacks`(YAML 몫 파일이 아니라 `Part::ALL` 밖), `ConfigSet::language_packs`, `packs::find`·`available`(가져온 팩 > 같은 `id` 의 내장 팩). 검증(`language_problems`)·`resolve_language`·「팩에서」 묶음이 모두 `find` 를 쓴다. 가져온 팩으로 고른 층의 `source` 는 `imported`.
- **바꿀 것:** `PutLanguagePack`·`RemoveLanguagePack`(`EditError::NoLanguagePack`), 언어 문서의 한 키 `SetLanguageKey`·`RemoveLanguageKey`, `hide` 의 항목 하나 `HidePackItem`·`UnhidePackItem`(`PackItemKind`). B 가 넘긴 「언어 문서 편집을 위한 Change」다.
- **미리보기와 본문(`packs::import`):** `preview_file`·`preview`(메타데이터, 갈아 끼우는 것, 팩 전체 항목 수, 바탕·혼용 칸마다의 언어 층 전문), `layer_text`, `parse_stored`·`stored_body`(설정 DB 본문을 같은 로더로 다시 읽음).
- **「팩에서」 묶음의 값(`packs::view`):** `pack_group`(쓰는 중·꺼 둠·내 사전이 덮어씀·팩 사전 꺼 둠, 값 다름, 칸), `missing_hides`(「팩에 없음」), `pack_item`.
- **store:** `SettingsSnapshot::language_packs`, `put_language_pack`·`delete_language_pack`.
- **host:** `rows.rs` 가 `language_pack` 행 ↔ 값, `parts_of`(`language_packs`), `Edit::Import` 문서에 팩 가져오기·지우기를 적음, `settings::pack_notice`(상태 파일 `language_packs.json`, 판 알림과 「팩 값이 바뀜」).
- **CLI:** `talkloft packs import <팩> [--yes]`·`remove <id> [--yes]`, `list` 가 가져온 팩과 출처를 보임, `--data-dir`. `settings` 미리보기에 「언어 팩」 줄.
- **설정 창:** 셸 `settings_screen::language`(화면 값 `DictationLanguageView`·`PackDictionaryView`·`PackNoticeView`, `ScreenEdit` 여덟, `ScreenField::DictationLanguage`, 명령 `language_pack_notices`·`dismiss_language_pack_notice`·`keep_pack_override`, 칸 거절 코드 넷). UI `DictationLanguage.tsx`(기본 설정 → 입력 → 「언어」), `PackDictionary.tsx`(사전 화면), `languageLogic.ts`, 한·영 사전(`prefs.dictation`, `dictionary.pack`, `fieldErrors`). 바인딩·`fieldErrors.shell.json` 재생성.
- **문서:** `language-packs.md`(상태, 「확인할 것(작업 C·F)」 첫 항목, 코드 표, 「CLI」, 새 절 「가져온 팩」·「설정 창」), `config.md`(검증 문단, 1단계 설정 화면 표·문단), `storage.md`(`language_pack` 쓰기).

## 브리프에 없던 판단

1. **가져온 팩을 몫 하나(`Part::LanguagePacks`)로 두었다.** 변경 기록의 `kinds`·`before` 와 되돌리기가 몫 이름으로 돌기 때문이다(D-76 「가져오기는 쓰기 경로를 지난다(변경 기록 출처 `import`, 되돌릴 수 있다)」). YAML 몫 파일이 아니라 `Part::ALL` 에 넣지 않았다 — 가져오기·내보내기·동기화·행 쓰기의 몫 돌기는 그대로다. `Part` 를 고르는 `match` 마다 이 몫은 닿지 않는 자리(`unreachable!`)다.
2. **가져온 팩 지우기도 변경 기록을 남긴다(출처 `import`).** 본문이 사라져 다시 넣으려면 파일이 있어야 하기 때문이다. 설정 창의 「가져온 팩 지우기」는 다른 칸(기록 없음)과 달리 `Edit::Import` 로 쓴다(`language::edit_for`). 변경 기록 출처를 새로 만들지 않았다(옛 판 앱이 모르는 출처를 보게 된다).
3. **쓰기 경로의 검증이 팩 본문도 다시 읽는다**(`fill::check` 가 `parse_stored(stored_body(팩))`). 시험을 쓰다 찾았다: 손으로 만든 팩 값(`PutLanguagePack`)은 `parse_pack` 을 지나지 않아, 팩 안 참조가 깨진 값(`tests.replacements[].mixed` 가 지운 칸을 가리킴)이 그대로 저장되고 **다음 열기가 「읽지 못함」이 됐다.** CLI 가져오기는 미리 `parse_pack` 을 지나 이 길이 아니었지만 겹으로 막았다. 시험 `an_invalid_pack_value_fails_validation_before_it_is_stored`.
4. **`id` 검증**(B 가 넘긴 것): 가져오는 팩의 `id` 는 `parse_pack` 의 BCP 47 꼴 검사, 설정 DB 의 행 `id` 와 본문 `id` 가 같은지는 `parse_stored` 가 본다. 내장 팩과 같은 `id` 는 막지 않는다(D-76: 이 기기에서 대신 쓴다). 이때 지금 고른 혼용 언어가 새 팩에 없으면 검증이 가져오기를 거부한다 — 조용히 `mixed` 를 바꾸지 않는다(D-27). 오류 문장이 `language.mixed[0]` 을 가리킨다.
5. **「팩 값이 바뀜」을 정하는 자리.** 팩 값이 「바뀌었다」를 알려면 옛 판의 값이 있어야 하는데 내장 팩은 지금 판만 실행 파일에 있다. 그래서 판 알림의 상태 파일이 본 판의 팩 항목 값을 함께 적고, 판이 바뀔 때 값이 달라진 키를 `changed` 에 모은다. 화면은 그중 **사용자가 덮어쓴 항목만** 「팩 값이 바뀜」으로 보이고, 「그대로 두기」가 그 키를 치운다. 덮어쓰지 않은 항목은 팩의 새 값을 이미 쓰므로 표시하지 않는다.
6. **판 알림의 자리와 수명.** 본 판은 설정이 아니라 이 기기의 상태라 설정 DB 가 아니라 데이터 폴더의 `language_packs.json`(`onboarding.json` 과 같은 자리)에 두고 동기화하지 않는다(D-76 「본 판은 이 기기의 상태로 기억하고 동기화하지 않는다」). 셸은 이 실행에서 처음 부른 때 한 번 정하고 실행 동안 쥔다 — 설정 창을 열고 「입력」 탭에 늦게 가도 보이고, 다음 실행에는 다시 보이지 않는다. 처음 보는 팩(새 설치·이 기능 전의 기기)은 알리지 않는다. 상태 파일을 쓰지 못하면 경고 로그(경로와 OS 사유만)를 남기고 다음 실행에 한 번 더 보일 뿐이다.
7. **칸은 내장 기본값과 같은 값의 키를 지운다.** `primary: ko`, `mixed: [en]`, `pack_dictionary: true` 는 저장하지 않는다(`stats.typing_cpm` 과 같은 규칙). 주 언어 팩을 바꾸면 새 팩에 없는 섞어 쓰는 언어를 같은 쓰기에서 뺀다 — 빼지 않으면 검증이 거부해 팩을 바꿀 수 없다. 다시 한국어로 돌아와도 영어는 저절로 다시 켜지지 않는다(사람이 켠 값이 아니므로 앱이 켜지 않는다).
8. **언어 자동 감지 칸의 뜻.** 켜면 `stt.language: null`, 끄면 키를 지운다(주 언어 팩 따름, D-76 「`stt.language` 와의 관계」). 가져오기로 넣은 코드(`stt.language: ko`)는 칸이 「고정돼 있어요」로 보이고 되돌리기(기존 `ScreenField::Language`)로 지운다. 옛 `ScreenEdit::SetLanguage`(`ko`·`en`·자동)는 지우지 않았다 — 화면은 더 부르지 않는다.
9. **프로필의 `language` 는 이 작업의 화면이 고치지 않는다.** C 줄의 화면 범위가 기본 설정 「입력」과 사전 화면이다. 프로필 화면의 STT 언어 칸은 그대로다.
10. **「팩에 없음」은 이 기기의 모든 팩(내장·가져온, 모든 칸)에 없는 키다.** `hide` 는 사전 몫 하나라 다른 팩(프로필이 고른 팩)의 항목일 수 있어서, 지금 고른 팩만 보면 쓰이는 줄을 지우라고 권하게 된다.
11. **`CliSettings` 에 `#[allow(clippy::large_enum_variant)]`.** `Settings` 에 팩 칸이 생겨 넘었다. CLI 한 번에 하나 만드는 값이고 상자에 넣으면 부르는 쪽마다 풀어 써야 해서 그 자리 하나에 이유 주석과 함께 뒀다. `Change::PutLanguagePack` 은 `Box<LanguagePack>` 이다.

## 막거나 보이게 한 것 (B 가 넘긴 셋)

| B 가 넘긴 것 | C 의 처리 |
| --- | --- |
| 새 기기에서 받기 전에 언어를 고르면 다른 기기의 판 올림 `hide` 가 진다 | **막지 않고 보이게 했다.** 칸은 언어 문서의 고친 키만 바꾸므로 이미 받은 `hide` 는 지킨다. 받기 전 첫 고르기는 행 단위 마지막 수정 우선이라 키만 바꿔도 행째 이긴다 — 이것을 막으려면 동기화의 충돌 규칙(D-71)을 바꿔야 해서 C 범위 밖이다. 되살아난 항목은 「팩에서」 묶음에 「쓰는 중」으로 보이고 그 자리에서 끈다. 코드로 재현하지 않았다. 첫 동기화 미리보기가 따로 알릴지는 작업 F 에 남긴다 |
| 2판 기기에서 지운 처음 항목이 3판 기기에서 숨겨지지 않음 | 「팩에서」 묶음의 「끄기」(`HidePackItem`) |
| 새로 설치하면 사전 화면이 비어 보임 | 「팩에서」 묶음이 적용되는 팩 항목을 보인다 |

## 검증

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: 통과.
- `cargo test --workspace --no-fail-fast`: 통과 2291 · 실패 0 · 무시 58(102개 시험 실행 파일 합). 바인딩을 다시 만든 뒤 diff 없음.
- UI(CI 와 같은 명령): `pnpm --filter talkloft-ui typecheck`·`lint`·`test`(352 통과 · 0 실패)·`build` 통과.
- 바인딩 `cargo run -p talkloft-app --example export_bindings` 재생성, `TALKLOFT_WRITE_FIELD_ERRORS=1` 로 `fieldErrors.shell.json` 재생성(코드 33 → 37).

## 새 시험

| 시험 | 본 것 |
| --- | --- |
| config `tests/imported_packs.rs` 아홉 | 가져오기 전 `ja` 는 검증 오류, 가져온 뒤 층·STT 언어·합친 사전 순서·`source: imported`, 가져온 팩에 없는 혼용 칸은 오류, 같은 `id` 의 내장 팩 대신 쓰고 지우면 내장으로(내장 팩은 지울 수 없음), `id` 순·같은 `id` 바꾸기, 쓰는 팩 지우기는 검증 실패, `hide` 편집은 그 목록만(빈 것 지움), 미리보기의 언어 층 전문·갈아 끼우는 것·같은 본문, 본문 다시 읽기(행 `id` 다름·모르는 키), 묶음의 상태·순서·「팩에 없음」·팩 사전 끔, 틀린 팩 값은 저장 전 검증 실패 |
| host `settings::pack_tests` 다섯 | 가져오기·지우기가 기록(`import`, `language_packs`)되고 되돌리면 본문이 돌아옴·다시 열어도 같음, 쓰는 팩 지우기는 아무것도 쓰지 않음, 읽지 못하는 본문은 「읽지 못함」이고 값(`CANARY`)을 싣지 않음, 판 알림(처음은 조용히, 오른 판 줄만, 한 번만, 바뀐 키·치우기, 내려간 판), 상태 파일 왕복·깨진 파일은 빈 상태 |
| host `sync::tests` `importing_the_missing_pack_here_lets_the_next_sync_apply_the_held_choice` | 가져온 팩 본문은 오지 않고, 받은 선택은 보류되며, 이 기기에서 같은 팩을 가져오면 다음 동기화가 얹는다 |
| 데스크톱 `settings_screen::tests` 넷 | 팩 바꾸기가 없는 혼용 언어를 뺌·기본값이면 키 지움·거절 코드 셋, 자동 감지 켜기·끄기, 끄기·켜기·복사·덮어씀·「팩 값이 바뀜」 표시, 화면의 가져온 팩 지우기는 기록됨 |
| CLI `tests/packs.rs` `import_previews_the_full_layer_and_writes_only_with_yes` | 미리보기의 메타데이터·언어 층 줄, `--yes` 없이는 쓰지 않음, 쓴 뒤 `list` 의 출처·변경 기록, 같은 본문은 쓰지 않음, 지우기, 내장 팩 지우기 거부, 틀린 파일 거부 |
| UI `languageLogic.test.ts` 여섯, `screens.test.ts` 하나 | 팩 이름·언어 이름(`lookup`, 상속 이름), 항목 표시, 섞어 쓰는 언어 상한, 가져온 팩 안내 줄, 알림 줄, 항목 동작; 두 묶음을 한·영으로 그려 영어에 한글이 남지 않음 |

## 구분력 실증

코드를 커밋(`72588ce`)한 뒤 프로덕션 쪽을 하나씩 되돌려 `--no-fail-fast` 로 돌리고 `git checkout HEAD -- <파일>` 로 복구했다. 끝에 `git status` 는 깨끗했다.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| ① `packs::find` 가 가져온 팩을 보지 않음 | config 넷(`an_imported_pack_becomes_pickable…`, `…with_a_bundled_id…`, `removing_a_pack_that_a_choice_still_uses…`, `the_import_preview…`), host 넷(`pack_tests` 셋, `importing_the_missing_pack_here…`) |
| ② 쓰기 검증이 팩 본문을 다시 읽지 않음 | config `an_invalid_pack_value_fails_validation_before_it_is_stored` |
| ③ 행에서 팩을 읽지 않음 | host 셋(`importing_and_removing…`, `removing_a_pack_that_is_in_use…`, `importing_the_missing_pack_here…`) |
| ④ `HidePackItem` 이 아무것도 하지 않음 | config 둘(`hiding_and_unhiding…`, `the_pack_group_shows…`), 데스크톱 `the_pack_group_hides_copies_and_shows_overrides` |
| ⑤ 지운 팩 행을 톰스톤하지 않음 | host `importing_and_removing_a_pack_are_recorded_and_undoable` |
| ⑥ 판 알림이 바뀐 키를 모으지 않음 | host `a_pack_revision_change_is_noticed_once…`, 데스크톱 `the_pack_group_hides_copies_and_shows_overrides` |
| ⑦ 화면의 팩 지우기를 기록하지 않음 | 데스크톱 `removing_an_imported_pack_from_the_screen_is_recorded` |
| ⑧ 팩을 바꿀 때 없는 혼용 언어를 빼지 않음 | 데스크톱 `switching_the_dictation_pack_drops_mixed_languages_the_new_pack_lacks` |
| ⑨ 「팩에 없음」을 비움 | config `the_pack_group_shows_active_hidden_overridden_and_missing_entries` |
| ⑩ CLI 가 `--yes` 없이도 씀 | CLI `import_previews_the_full_layer_and_writes_only_with_yes` |
| ⑪ UI 섞어 쓰는 언어 상한을 보지 않음 | UI 「섞어 쓰는 언어는 고른 순서로…」 |

## 사람이 확인할 것

- 실제 앱(무음 트랙이라 띄우지 않았다): 기본 설정 → 입력 → 「언어」 묶음의 세 칸, 사전 화면의 「한국어 팩에서」 묶음(새 데이터 폴더에서 항목이 보이는지, 끄기·복사·켜기), `talkloft packs import <파일> --yes` 뒤 2초 안에 화면의 받아쓰기 언어 목록에 「가져온 팩」이 생기는지, 「가져온 팩 지우기」 뒤 「가져오기·내보내기」 변경 기록에서 되돌리기.
- 판 알림은 내장 팩 판이 하나뿐이라 실제 앱에서는 볼 수 없다. 같은 `id`(`ko`)의 팩을 판을 올려 가져오면 다음 실행에서 「앱 내장 → 가져온 팩」 알림이 보여야 한다.

## 남은 것

- 작업 F: 첫 동기화 「합치기」로 이 기기의 `language` 행이 다른 기기의 판 올림 `hide` 를 이기는 경우(위 표 첫 줄)를 미리보기에서 알릴지, 보류 사유 `language.primary` 의 「동기화」 화면 문구(「이 기기에 없는 언어 팩: `ja`」).
- 작업 D: 영어 팩이 생기면 받아쓰기 언어 목록에 저절로 보인다. 섞어 쓰는 언어 이름표(`prefs.dictation.languageNames`)는 팩 이름을 먼저 쓰므로 고칠 것이 없다.
- 데스크톱에서 팩 파일을 고르는 가져오기(대화 상자)는 C 줄에 없어 하지 않았다. 지금은 CLI 만 가져온다.

## 경계를 넘은 곳

- `crates/ffi/src/error.rs` 한 줄: `EditError::NoLanguagePack` 의 FFI 오류 코드(`no_language_pack`). 새 변형이라 컴파일되지 않았다(D-75 B·D-73 E 의 자리, 최소 수정).

## 지침 보고

- 고칠 것이 없었다.

## 리뷰 반영 (2026-11-28)

리뷰 판정 「고친 뒤 병합」. main `259586b`(D-73 E·D-71 D 병합) 위로 rebase 했다(충돌 없음).

- **「팩에 없음」 문구:** `hide` 는 사전 몫이라 동기화되므로 다른 기기에만 가져온 팩의 항목도 여기 보인다. 제목을 「이 기기의 팩에 없음」, 안내를 「이 기기의 팩에는 없어요. 다른 기기에서 쓰는 팩의 항목일 수 있어요. 지우면 그 기기에서도 다시 쓰여요」(영어도 같은 뜻)로 바꾸고 language-packs.md 「설정 창」에 같은 말을 적었다.
- **큰 팩:** `packs::limits` 에 `TERM_CHARS` 64(용어는 매 STT 요청 문맥과 정리 프롬프트 용어 목록에 실려 100개를 다 채워도 6,400자), `REPLACEMENT_CHARS` 200(`match`·`to`), `EXAMPLE_CHARS` 1,000(예시 `input`·`output`, 치환 시험 `input`·`expect`), `FILE_BYTES` 1 MiB 를 두었다. 글자 한도는 `parse_pack` 이 보므로 가져오기·설정 DB 본문 다시 읽기·쓰기 검증 모두에 걸린다. 파일 크기는 가져오는 파일에만 건다(`import::too_large`, CLI 는 파일을 열기 전 메타데이터로) — 본문은 JSON 으로 바뀌며 늘 수 있고 칸 한도가 이미 묶어서, 다시 읽을 때 크기로 거절해 DB 가 「읽지 못함」이 되는 일을 만들지 않는다. 내장 한국어 팩은 3.9 KB, 가장 긴 예시 151자다. 가져온 팩이 저장된 사용자가 아직 없어 판 올림 없이 조였다. 시험: config `huge_terms_examples_and_files_are_refused`(50만 자 용어·200만 자 예시·201자 `to`·6.5MB 본문 거절, 64자 용어 통과, 값을 진단에 싣지 않음), CLI `import_previews_the_full_layer_and_writes_only_with_yes` 에 6.5MB 파일 거절.
- **검증을 조이는 판의 규칙:** language-packs.md 「가져온 팩」에 「앞으로 팩 검증을 조이는 판은 설정 DB 판 올림에서 기존 가져온 팩을 새 검증으로 검사해 맞지 않는 것을 끄고 사람에게 알린다」를 적었다. 코드는 바꾸지 않았다.
- **nit:** 판 알림의 수(`PackNotice::changed`)를 값이 달라진 항목 중 사용자가 덮어쓴 것의 수로 바꿨다 — 사전 화면의 「팩 값이 바뀜」 수와 같다(상태 파일의 `changed` 키 모음은 그대로 전부). 문구도 「내 사전이 덮어쓴 항목 N개의 팩 값이 바뀌었어요」. 시험 host `the_notice_counts_only_changed_entries_the_user_overrides`. `pack_notice.rs` 머리 주석과 문서의 「공개된 팩 파일의 글」을 「가져온 팩은 개인 파일일 수 있어 그 용어·치환이 남는다(설정 DB 의 `language_pack` 행과 같은 내용, 로그에는 싣지 않음)」로 고쳤다. `PackSource::File → PackOrigin::Bundled` 는 그 값이 설정 화면에 오지 않는다는 까닭과 지우기 단추가 없는 쪽에 둔 까닭을 주석에 적고 `debug_assert` 를 붙였다.

### 구분력 실증 (리뷰 반영)

수정을 커밋(`7f3db2d`)한 뒤 하나씩 되돌리고 `git checkout HEAD -- <파일>` 로 복구했다. 끝에 `git status` 는 깨끗했다.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| 용어 글자 한도를 뺌 | config `huge_terms_examples_and_files_are_refused` |
| 예시 `output` 글자 한도를 뺌 | 같은 시험 |
| `preview_file` 의 파일 크기 확인을 뺌 | 같은 시험. CLI 시험은 실패하지 않았다 — CLI 는 열기 전 메타데이터로 따로 거절해 두 겹이 서로를 덮는다(CLI 의 「열기 전에 본다」는 메모리 동작이라 시험으로 가르지 않았다) |
| 알림 수가 덮어쓰지 않은 항목도 셈 | host `the_notice_counts_only_changed_entries_the_user_overrides`, `a_pack_revision_change_is_noticed_once…` |

### 검증 (rebase 한 트리)

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: 통과.
- `cargo test --workspace --no-fail-fast`: 통과 2329 · 실패 0 · 무시 59(102개 시험 실행 파일).
  - 진단: 처음 두 번은 `talkloft-opus` `encoder_label_matches_the_locked_version` 하나가 `Cargo.lock` NotFound 로 실패했다. 그 시험 실행 파일 안의 `CARGO_MANIFEST_DIR` 이 다른 세션의 임시 체크아웃 경로(`…/scratchpad/merge/crates/opus`)였다 — 이 워크트리의 `target/` 에 남은 남의 빌드를 cargo 가 다시 썼다. `cargo clean -p talkloft-opus` 뒤 통과했고, 이 브랜치의 변경과 무관하다.
- UI(CI 와 같은 명령) `typecheck`·`lint`·`test`(353 통과)·`build` 통과. 바인딩 재생성(알림 수 주석).
