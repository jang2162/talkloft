# 선택 텍스트 A: 맥락 방식 (2026-11-13)

[D-20](../../adr/d-20-selection-context.md)·[selection-context](../../guides/design/selection-context.md)의 맥락 방식 작업 기록이다. 음성 트랙 순서 3([D-53](../../adr/d-53-two-track-roadmap.md)), D-47 순서 4. 코디네이터 판정으로 선택 텍스트를 A(맥락 방식, 이번)와 B(명령 방식, 다음)로 나눴다. 브랜치 `feat/selection-a`, 기준 main `d2aa798`. 계획은 [plans/2026-11-13-selection-a.md](../plans/2026-11-13-selection-a.md).

## 만든 것

| 설계 절 | 한 일 | 자리 |
| --- | --- | --- |
| 선택 텍스트 읽기 | 녹음 단축키를 누르면 마이크를 연 **뒤** 접근성 API 로 한 번 읽는다(포커스 요소의 역할·하위 역할 → `AXSelectedText`, 편집 가능 = `AXSelectedTextRange`·`AXValue` 둘 다 설정 가능, 요청마다 0.1초 상한). 비밀번호 칸(`AXSecureTextField`)·Secure Event Input 은 `Refused`, 접근성 권한이 없으면 `Nothing`. 접근성으로 판단할 수 없으면(`Unsupported`) 프로필 `context.selection_fallback_copy` 가 켜져 있을 때 복사 키 대체를 녹음과 따로 돌린다 | platform `selection`(`read_selection`, 순수 판정 `classify`), 앱 `Dictation::read_selection` |
| 복사 키 대체 | 붙여넣기 거래와 같은 문(gate)을 쥔 채 메인 스레드에서 클립보드를 모든 형식으로 저장하고 Cmd+C(지금 자판 배열로 찾은 키), 바뀐 횟수(changeCount)를 15ms 마다 최대 300ms 본다. 바뀌었으면 글자를 읽고, 바뀐 것을 본 뒤 다른 것이 들어오지 않았을 때만 원래 클립보드로 되돌린다(D-11 의 지킨 복원과 같은 조건). 시간 안에 안 바뀌면 선택 없음으로 가고, 문을 1초 더 쥔 채 늦게 온 복사(복사 키 뒤 꼭 한 번 쓴 것)를 보면 되돌린다(리뷰 반영 1회차) | platform `Paster::copy_selection`, `paste::macos::copy_selection`, `chord::send_copy` |
| 제외·길이 | 전역 `context.exclude_apps` + 프로필 `context.exclude_apps`(macOS 번들 ID 그대로, Windows 실행 파일 이름 대소문자 없이). `context.max_chars` 를 넘으면 앞뒤를 남기고 가운데를 `\n…\n` 으로 줄인다(표시 포함 한도 이하). 명령 방식용 `exceeds` 도 둔다 | core `selection::{excluded, truncate_middle, exceeds, SelectionContext}` |
| 맥락 방식: 프롬프트 | user 메시지의 `<TRANSCRIPT>` 앞에 `<SELECTED_TEXT>`·`<CONTEXT_RULES>`(설계 문구 그대로). `</SELECTED_TEXT` 는 이스케이프 | core `Cleaner::with_selected_text`, `prompt::wrap_selected_text` |
| 맥락 방식: 출력 검사 | 5번째 항목 `copied_selection`: 공백 묶음을 한 칸으로 맞춘 뒤 결과의 20자 창마다 「선택 텍스트에 있고 입력에 없는가」를 보고, 그런 창이 이어진 길이가 20자 이상이면 `InvalidOutput`. `guard_json` 에 `copied_chars`(걸렸을 때만) | core `cleaner::guard::copied_phrase` |
| 맥락 방식: 짧은 발화 | `Cleaner::skip_reason` 이 먼저라 LLM·선택 텍스트를 쓰지 않는다. 기록 `mode` 는 `dictate_with_context` 그대로이고 입력 위치 규칙도 그대로다(선택을 덮어쓰지 않는다) | — |
| 맥락 방식: STT 용어 | 선택 텍스트의 라틴 문자 낱말(영어 단어·영문 이름·`React.memo` 같은 식별자, 2자 이상, 흔한 기능어 제외, 최대 20개)을 조각마다 그때의 값으로 사전 용어 **앞**에 붙인다. 용어를 받지 않는 제공자(Whisper)에는 체인이 버린다(D-39, 기존 동작). 녹음 중에 복사 결과가 오거나 `Backspace` 로 빼면 다음 조각부터 바뀐다. `stt_params_json.context_terms`(개수) | core `ContextTerms`(`SttSettings::context_terms`), `selection::context_terms` |
| 맥락 방식의 입력 위치 | 편집 가능(`editable = Some(true)`)이면 `PasteOptions::keep_selection` — 붙여넣기 거래 안에서 같은 앱 확인 뒤·붙여넣기 키 바로 앞에 `AXSelectedTextRange` 를 (끝, 0)으로, 범위를 못 읽거나 못 바꾸면 오른쪽 화살표, 그 뒤 30ms 쉰다. 편집할 수 없거나 판단할 수 없으면(복사 키로 읽음 포함) `output.mode` 와 상관없이 미리보기. 미리보기에서 넣을 때는 접근성으로 편집 가능하다고 읽었고 선택을 읽은 칸과 같은 대상(pid·창)일 때만 `keep_selection`. 편집할 수 없거나 복사 키로 읽었거나 다른 앱·창이면 접지 않는다. platform 도 `on_focus_change: paste` 로 다른 앱에 붙일 때는 접지 않는다(리뷰 반영 1회차) | platform `paste::keep_selection`, `selection::collapse_selection`, 앱 `Dictation::process` |
| 표시와 제어 | 녹음 알약에 「선택 N자」 표시(설명 「선택 텍스트 N자 포함 — Backspace 로 이번 발화에서 빼요」). 복사 키로 읽으면 같은 녹음 상태가 다시 와 붙는다. 녹음 중 `Backspace`(고정 키 `backspace`, `HotkeyAction::DropSelection`) → 맥락·STT 용어를 빼고 알약 표시를 지운다. API 제공자 첫 사용 알림은 녹음 줄의 자리표시(「듣고 있어요」 대신 「선택 텍스트를 정리할 때 {제공자}에 보내요 · Backspace 로 빼기」). `context.selected_text: false` 면 읽지 않는다 | 앱 `selection::SelectionSlot`, `Dictation::{drop_selection, first_share, refresh_recording_pill}`, `events::PillSelection`, UI `pill/view.ts`·`Pill.tsx` |
| 단축키 단계 | `HotkeyBusy::Selection`(= `All` + `Backspace`)을 더했다. 앱 `State::busy_level` 은 녹음 중이고 선택이 들어 있을 때만 `Selection`, 키를 떼거나 빼면 `All`. `All` 은 이제 `cancel`·`Tab` 만 등록한다 | platform `hotkey/router.rs`, config `DROP_SELECTION_KEYS`, 앱 `shell/hotkeys.rs` `with_preview` |
| 기록 | `mode`(`dictate`/`dictate_with_context`), `selected_text`(`history.store_context: false` 면 비움), `selected_text_len`·`selected_text_hash`(`sha256:…`, 맥락으로 쓴 텍스트의 것), `selection_source`, `selection_editable`. `talkloft traces show` 는 이미 있던 줄로 보이고, MCP `get_trace` 허용 목록에 `selection.len`·`selection.editable` 을 더했다 | core `Trace::selection`·`SelectionContext::record`, `mcp/redact.rs` |
| 플레이그라운드 `replay` | 트레이스가 `dictate_with_context` 면 저장된 선택 텍스트로 같은 자리에 싣고 `RunResult.context = selected_text`, 저장하지 않았으면 맥락 없이 돌고 `not_stored`. JSON `results[].context`, 사람용 줄 「선택 텍스트 맥락 포함」/「선택 텍스트를 저장하지 않아 맥락 없이」 | core `playground::ReplayContext`, CLI `playground.rs` |

## B 가 그대로 불러 쓸 부품

- 읽기: platform `read_selection()`(→ `SelectionRead`), `Paster::copy_selection()`. 앱에서는 `Output::read_selection`·`Output::copy_selection` 포트와 `Dictation::read_selection`·`spawn_copy_selection`.
- 제외 판정: core `selection::excluded`, 앱 `selection::read_policy`(프로필 `context` + 전역 목록).
- 길이: `selection::exceeds`(명령 방식은 넘으면 시작하지 않고 알림), `SelectionContext::new`(맥락 방식 줄이기).
- 기록 열: `SelectionContext::record(store_context)` → `Trace::selection`. `mode = command` 만 넣으면 된다.
- 단축키: `HotkeyAction::EditSelection` 은 여전히 `Notice::Unsupported`. `edit_selection` 녹음에도 `Backspace` 를 쓸지는 B 가 정한다(지금 `busy_level` 은 `job.selection.included()` 만 본다).

## 브리프·설계에 없던 판단

1. **`<SELECTED_TEXT>`·`<CONTEXT_RULES>` 를 user 메시지에 싣는다.** 설계는 「정리 프롬프트에 넣는다」만 적었다. system 에 넣으면 프롬프트 버전(조립된 system 의 해시)이 발화마다 달라지고 선택 텍스트가 `prompt_version.system_text` 에 남아 `history.store_context: false` 를 우회한다. selection-context.md 「맥락 방식」과 cleanup-prompt.md 「요청 구성」 표에 한 줄씩 적었다.
2. **선택은 마이크를 연 뒤 읽는다.** 접근성 요청이 응답 없는 앱에서 최악 약 0.4초 걸려도 말의 앞부분을 잃지 않는다. 첫 조각은 보통 그보다 늦게 끝나므로 STT 용어도 첫 조각부터 들어간다.
3. **복사 키 대체를 언제 하나.** 포커스 요소를 못 읽으면 판단할 수 없음(Electron 등), 글자를 다루지 않는 역할(`AXList`·`AXOutline`·`AXTable`·`AXButton` 등 20개, `selection::NON_TEXT_ROLES`)이 선택 텍스트를 주지 않으면 「선택 없음」으로 본다 — Finder 에서 파일을 고른 채 받아쓰면 파일 이름이 맥락으로 들어가지 않게.
4. **복사 키 결과를 처리에서 최대 1초 기다린다**(`SELECTION_WAIT`). 넘기면 맥락 없이 가고 늦게 온 결과는 버린다. `Backspace` 를 복사 결과보다 먼저 눌렀어도 늦은 결과를 버린다.
5. **`Backspace` 로 뺀 발화는 보통 받아쓰기다.** 「맥락 없이 처리」를 입력 위치까지로 읽었다 — `mode = dictate`, 미리보기 강제 없음, 선택을 접지 않는다(선택이 남아 있으면 붙여넣기가 바꾼다, 평소 타이핑과 같다). 반대로 읽으면 바꿀 수 있다(아래 「앱 확인에서 볼 것」에 적었다).
6. **API 제공자 첫 사용 알림.** 「처음」은 기록에 그 프로필(없으면 프로필 없음)로 선택 텍스트를 LLM 에 보낸 발화(`mode = dictate_with_context` 이고 `llm_provider` 가 있음)가 없다는 뜻으로 새 상태를 두지 않았다(규칙 6 — 설정을 앱이 쓰지 않는다). 체인 칸 중 하나라도 `text_leaves_device` 면 그 제공자 이름을 보인다. 알림은 처리 뒤가 아니라 **녹음 중** 알약에 보인다 — 보내기 전에 보고 `Backspace` 로 뺄 수 있게. 기록을 끄거나 지우면 다시 알린다. store 에 `has_context_utterance` 질의를 더했다.
7. **길이·해시는 맥락으로 쓴(줄인) 텍스트의 것이다.** 다시 돌리기가 같은 조건을 재현하려면 저장된 본문과 같아야 한다. 읽은 원래 글자 수는 로그(`chars`)와 `SelectionContext::read_chars` 에만 있다.
8. **다시 정리·다시 말하기(D-61)도 원래 발화의 맥락으로 정리한다.** 미리보기 패널의 `Origin::selection`. `retry_last` 는 맥락 없이(storage.md 「`mode=dictate`」).
9. **`copied_chars` 는 걸렸을 때만 싣는다.** 늘 실으면 평가 `items.jsonl` 의 옛 결과를 그대로 다시 읽는 시험(`old_run_records_read_back_unchanged` 등 셋)이 깨진다.
10. **선택 해제 뒤 30ms 쉰다**(`KEEP_SELECTION_SETTLE`). 접근성 설정·화살표 키가 붙여넣기 키보다 늦게 반영되면 선택을 바꾼다. 실제 앱에서 짧으면 늘린다.

## 원본과 다르게 한 것

- 없음. 설계가 정하지 않은 자리(위 판단)만 정했다. Windows 는 아래처럼 비웠다.

## Windows (D-40, 실제 기기 확인 못 함)

- **구현:** 선택 해제는 오른쪽 화살표(`collapse_selection`, `paste::windows` 의 붙여넣기 키 앞). 제외 판정은 실행 파일 이름 대소문자 없이.
- **비움:** UI Automation 읽기(`TextPattern.GetSelection`, `IsPassword`, `ValuePattern.IsReadOnly`)는 없다 — `read_selection` 이 늘 `Nothing`. 복사 키 대체도 없다(`copy_selection` → `Ok(None)`). `Unsupported` 를 내면 Ctrl+C 를 보내는데 Windows 터미널에서 Ctrl+C 는 실행 중인 프로세스를 끊는다. 그래서 Windows 에서는 맥락 방식이 동작하지 않는다(받아쓰기는 예전과 같다). 다른 모듈의 관례(caret·focus 의 `windows.rs`, 동작은 D-40 단계)를 따랐다.

## 검증

- `cargo fmt --all --check`: 통과
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 없음
- `cargo test --workspace --no-fail-fast`: 통과 1658, 실패 0, 무시 56 (`paste::macos` 를 빼지 않았다, D-58)
- UI(`apps/desktop/ui`): `pnpm test` 통과 150, `pnpm typecheck` 통과, `pnpm lint` 통과
- 바인딩: `cargo run -p talkloft-app --example export_bindings` 로 `bindings.ts` 를 다시 만들었다(`PillSelection`, `PillState.recording.selection`).
- dev 평가: 하지 않았다. 기본 설정(내장 기본값·기본 YAML)을 바꾸지 않았고 평가 오디오에는 선택 텍스트가 없어 정리 요청이 이전과 같다(D-53 「dev 평가 규칙」).

새 시험(이름): core `selection::tests` 17개, `cleaner::tests` 의 맥락 8개(`request_puts_selected_text_before_the_transcript`, `selected_text_closing_tag_is_escaped`, `system_prompt_is_the_same_with_or_without_context`, `blank_selected_text_is_no_context`, `copying_twenty_chars_from_the_selection_is_rejected`, `nineteen_copied_chars_pass`, `a_phrase_also_in_the_transcript_passes`, `no_selection_no_copy_check`), `session::tests::context_terms_go_ahead_of_the_vocabulary_and_follow_changes`, `trace::tests::{selection_columns_follow_store_context, plain_dictation_leaves_selection_columns_empty}`, `playground::tests::replay_reproduces_the_stored_selection_or_says_it_was_not_stored`, store `context_utterances_are_found_per_profile`, platform `selection::tests` 5개(+ 무시 1개 `reads_the_real_selection`), `hotkey::router::tests::drop_selection_is_registered_only_while_recording_with_a_selection`, 앱 `dictation::tests` 15개(선택 텍스트 절), UI `view.test.ts` 2개.

## 구분력

핵심 판정마다 프로덕션 코드만 되돌리고 `--no-fail-fast` 로 돌렸다. 모두 새 시험이 실패했고, 파일은 스크래치에 둔 사본으로 직접 되돌려 `cmp` 로 같음을 확인했다(`git status` 는 이 작업의 변경만).

| 판정 | 되돌린 것 | 실패한 시험 |
| --- | --- | --- |
| 제외 판정 | `excluded` 가 늘 `false` | core 3개(`an_app_in_the_global_list_is_excluded` 등), 앱 `an_excluded_app_or_a_profile_that_turned_it_off_is_not_read` |
| 길이 줄이기 | `truncate_middle` 이 늘 그대로 | core 3개(`text_over_the_limit_keeps_both_ends_and_fits` 등), 앱 `a_long_selection_is_cut_in_the_middle_to_max_chars` |
| 베낀 구절 | `copied_chars` 를 늘 `None` | `copying_twenty_chars_from_the_selection_is_rejected` |
| 입력 위치 분기 | 맥락이 있어도 `keep_selection`·미리보기 강제를 하지 않음 | 앱 4개(`a_selection_in_an_editable_field_is_context_and_is_not_overwritten`, `a_selection_where_nothing_can_be_typed_forces_the_preview`, `a_short_utterance_skips_the_llm_without_the_selection_but_keeps_it`, `preview_into_another_app_does_not_collapse_its_selection`) |
| 입력 위치(다른 앱) | 미리보기 입력에서 같은 대상 확인을 뺌 | `preview_into_another_app_does_not_collapse_its_selection` |
| `Backspace` 로 빼기 | `drop_selection` 이 아무것도 하지 않음 | `backspace_while_recording_drops_the_selection`, `backspace_before_the_copy_lands_drops_the_late_selection` |
| `Backspace` 등록 단계 | 앱 `busy_level` 이 `Selection` 을 내지 않음 / platform `All` 이 `Backspace` 도 허용 | 앱 3개(`…editable_field…`, `backspace_while…`, `the_copy_fallback_reads…`) / `drop_selection_is_registered_only_while_recording_with_a_selection` |
| 기록 열 | `to_new_utterance` 가 선택 열을 채우지 않음 | core `selection_columns_follow_store_context`, 앱 `…editable_field…`, `store_context_false_keeps_only_length_and_hash` |

처음 `Backspace` 변형에서 `backspace_before_the_copy_lands…` 가 실패하지 않고 멈췄다(맥락이 남아 미리보기가 떠 처리가 끝나지 않음). 선택 텍스트 절의 시험이 처리를 5초 안에 끝내지 못하면 실패하게(`within`) 고친 뒤 다시 돌려 실패를 확인했다.

## 남은 것

- **VS Code 의 빈 선택 복사.** VS Code 는 선택 없이 Cmd+C 를 받으면 지금 줄을 복사한다(`editor.emptySelectionClipboard` 기본 켜짐). 접근성을 주지 않는 상태면 선택 없이 받아써도 그 줄이 맥락으로 들어가고 미리보기가 강제된다. 앱 확인에서 실제로 그런지 본다. 그렇다면 VS Code 가 함께 싣는 `vscode-editor-data` 의 `isFromEmptySelection` 을 보거나, 그 앱을 기본 제외 목록에 넣는 결정이 필요하다(설계 변경이라 묻는다).
- **녹음 키를 누른 채 보내는 Cmd+C.** 수정 키(`right_option` 등)를 누른 동안 보낸 합성 Cmd+C 에 그 수정 키가 섞이는지 실제 앱에서 본다.
- **한글 고유명사**는 STT 용어로 뽑지 않는다(형태소 분석 없이 가를 수 없다).
- **Windows** 읽기 전부(위 절).
- **`stt.use_vocabulary: false` 여도 맥락 용어는 STT 로 간다**(리뷰 지적 10). `use_vocabulary` 는 사전 용어를 넘길지만 정한다(config.md). STT 되풀이(D-43) 때문에 끈 사용자에게는 같은 위험이 돌아온다. 맥락 용어도 따를지 정해야 한다(설계 결정).
- **`llm_raw_output` 에 선택 텍스트가 남을 수 있다**(리뷰 지적 12). `CopiedSelection` 으로 걸린 응답은 선택 텍스트 20자 이상을 담은 채 `llm_raw_output` 에 남는다. `history.store_context: false` 여도 그렇다 — 「길이·해시만 남는다」의 예외다. 응답 원문 저장 규칙(storage.md `llm_raw_output`)의 몫이다.
- **알약 폭.** 「선택 N자」 표시가 녹음 줄(이름·음량·시간)에 더해져 좁은 알약에서 이름이 줄어드는지 앱에서 본다.

## B 에 넘길 것

- `edit_selection` 단축키(`Dictation::handle` 의 `HotkeyAction::EditSelection`, 지금 `Notice::Unsupported`), 명령 프롬프트(`<TASK>`·`<INSTRUCTION>`), 명령 방식 출력 검사(길이 비율 없음, 빈 결과·설명문), 짧아도 LLM 을 건너뛰지 않기, 나란히 보이는 미리보기, 대체 입력(선택이 그대로인지 확인한 뒤 `keep_selection` 없이 붙여넣기 — 선택을 바꾸는 것이 목적), `llm.command_chain`, 플레이그라운드 `replay` 의 `command_chain`, `mode = command` 기록.
- 길이를 넘으면 시작하지 않고 알리기: `selection::exceeds`.
- 명령 방식에서는 선택이 「같은지」 확인해야 한다 — `SelectionContext` 에 그때 읽은 범위(`AXSelectedTextRange`)를 더할지 B 가 정한다. 지금 platform 은 범위를 들고 있지 않다.

## 앱 확인에서 볼 것 (manual-check.md 의 행 이름)

- 「선택 텍스트 (맥락: 읽기와 입력 위치)」: TextEdit 에서 선택한 문장 **뒤에** 붙는지(덮어쓰면 실패), 웹 본문·메신저 기록은 미리보기, 1Password·비밀번호 칸·Secure Input 은 읽지 않음.
- 「선택 텍스트 (맥락: 복사 키 대체)」: 녹음이 먼저 뜨는지, 클립보드가 돌아오는지, 수정 키 섞임, VS Code 빈 선택, Finder.
- 「선택 텍스트 (맥락: `Backspace` 와 알림)」: 녹음 중에만 가로채는지(대상 앱 글자가 지워지면 실패), 미리보기 패널의 `Backspace` 는 줄 지우기 그대로인지(D-59 단계와 부딪히지 않음), 첫 API 알림이 한 번만.
- 「선택 텍스트 (맥락: 기록)」: `traces show`·`--json`·`replay` 의 표시, `store_context: false`, 로그에 선택한 문장이 없음.
- 판단 5(`Backspace` 로 뺀 뒤 선택이 남아 있으면 붙여넣기가 바꾼다)를 사용자가 어떻게 느끼는지도 적는다.

## 리뷰 반영 1회차

리뷰(코디네이터 판정)에서 고칠 것 넷, 기록할 것 둘(위 「남은 것」의 지적 10·12)을 받았다. 3·7·8·9 는 앱 확인·평가 몫으로 그대로 두었고, 2(빈 선택 Cmd+C 의 지금 줄)는 코디네이터가 사용자와 정한 뒤 따로 온다.

| 지적 | 고친 것 | 시험 |
| --- | --- | --- |
| 1(중요) 키를 뗀 뒤 처리 내내 `Backspace` 가 잡힘 | `Dictation::finish` 가 녹음을 처리로 옮긴 직후 `sync_busy` 를 부른다 — 키를 뗌·취소 모두 이 길이다. 단계는 `Selection → All → Idle` | `a_selection_in_an_editable_field_is_context_and_is_not_overwritten`·`backspace_while_recording_drops_the_selection`·`no_selection_keeps_plain_dictation` 이 단계 열 전체를 단언하고, `cancelling_a_recording_with_a_selection_drops_backspace_at_once` 를 더했다 |
| 4 강제 미리보기에서 화살표 키 | 미리보기 입력의 `keep_selection` 을 접근성으로 편집 가능하다고 읽은 경우로 좁혔다 | `a_selection_where_nothing_can_be_typed_forces_the_preview`(이제 접지 않음), `the_copy_fallback_reads_after_the_recording_starts_and_previews`(접지 않음), 새 `preview_into_the_editable_field_collapses_the_selection`, `preview_into_another_app_does_not_collapse_its_selection`(편집 가능 + 다른 앱으로 바꿈) |
| 11 다른 앱에 붙일 때 접음 | platform `TextInserter::insert` 가 지금 앞 앱이 녹음을 시작한 앱(같은 pid·창)이 아니거나 못 읽으면 `keep_selection` 을 끈다 | platform `the_selection_is_kept_only_in_the_starting_app` |
| 5 지킨 복원이 늘 참 | 비교 값(`copied`)을 앞 메인 스레드 차례에서 본 값으로 바꿔, 그 뒤 누가 썼으면 되돌리지 않는다(`may_restore_after_copy`) | `the_copy_fallback_restores_only_over_the_app_copy`(판정만) |
| 6 시간 초과·`Abandoned` 에서 복원 빠짐 | 시간 초과, 복사 키 실패, 메인 스레드가 멈춤의 모든 경로에서 `watch_late_copy` 가 문(gate)을 1초(`LATE_COPY_WAIT`) 더 쥐고 복사 키 뒤 **꼭 한 번** 쓴 것을 보면 원래 클립보드로 되돌린다(`is_late_copy`). 두 번 이상이면 다른 복사가 섞였으므로 두는 쪽을 골랐다. 대가: 시간 초과 뒤 1초 안에 시작한 붙여넣기는 그만큼 기다린다(짧은 발화에서만, 녹음이 보통 더 길다) | 같은 시험(판정만). 본체(`copy_selection`·`watch_late_copy`)는 일반 클립보드(`generalPasteboard`)를 직접 써 시험이 사용자의 클립보드를 건드리므로 단위 시험을 두지 않았다 — 앱 확인 「선택 텍스트 (맥락: 복사 키 대체)」에서 본다 |

구분력(프로덕션 코드만 되돌려 `--no-fail-fast`, 사본으로 되돌린 뒤 `cmp`):

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| `finish` 의 `sync_busy` | `a_selection_in_an_editable_field_is_context_and_is_not_overwritten`, `cancelling_a_recording_with_a_selection_drops_backspace_at_once`(`backspace_while…`·`no_selection…` 은 다른 길로 같은 단계 열이 되어 실패하지 않는다 — `Backspace` 를 누르면 그 자리에서 `All` 로 내리고, 선택이 없으면 처음부터 `All`) |
| 미리보기 입력의 편집 가능 조건 | `a_selection_where_nothing_can_be_typed_forces_the_preview`, `the_copy_fallback_reads_after_the_recording_starts_and_previews` |
| platform 의 다른 앱 판정 | `the_selection_is_kept_only_in_the_starting_app` |
| `may_restore_after_copy`·`is_late_copy` | `the_copy_fallback_restores_only_over_the_app_copy` |

검증(반영 뒤): `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음(처음 돌렸을 때 새 타입이 `type_complexity` 로 걸려 `CopySnapshot` 별칭을 두었다), `cargo test --workspace --no-fail-fast` 통과 1662·실패 0·무시 56(`paste::macos` 5개 실행 — 새 판정 시험 포함), UI `pnpm test` 통과 150·`pnpm typecheck`·`pnpm lint` 통과, `export_bindings` 로 다시 만든 `bindings.ts` 는 바뀌지 않았다.

## 바뀐 파일

A 는 새 파일, M 은 고친 파일. 무음 트랙 몫(`crates/core/src/stats/`, `Stats.tsx`, `stats-dashboard.md`)은 건드리지 않았다.

- `M` `apps/cli/src/playground.rs`
- `M` `apps/desktop/src-tauri/src/dictation/mod.rs`
- `M` `apps/desktop/src-tauri/src/dictation/preview.rs`
- `A` `apps/desktop/src-tauri/src/dictation/selection.rs`
- `M` `apps/desktop/src-tauri/src/dictation/tests.rs`
- `M` `apps/desktop/src-tauri/src/events.rs`
- `M` `apps/desktop/src-tauri/src/shell/hotkeys.rs`
- `M` `apps/desktop/src-tauri/src/shell/ports.rs`
- `M` `apps/desktop/ui/src/bindings.ts`
- `M` `apps/desktop/ui/src/pill/Pill.tsx`
- `M` `apps/desktop/ui/src/pill/view.test.ts`
- `M` `apps/desktop/ui/src/pill/view.ts`
- `M` `apps/desktop/ui/src/styles.css`
- `M` `crates/config/src/hotkey.rs`
- `M` `crates/config/src/lib.rs`
- `M` `crates/core/src/cleaner.rs`
- `M` `crates/core/src/cleaner/guard.rs`
- `M` `crates/core/src/cleaner/prompt.rs`
- `M` `crates/core/src/cleaner/tests.rs`
- `M` `crates/core/src/lib.rs`
- `M` `crates/core/src/playground/experiment.rs`
- `M` `crates/core/src/playground/mod.rs`
- `M` `crates/core/src/playground/tests.rs`
- `A` `crates/core/src/selection.rs`
- `A` `crates/core/src/selection/tests.rs`
- `M` `crates/core/src/session/tests.rs`
- `M` `crates/core/src/trace.rs`
- `M` `crates/core/src/trace/tests.rs`
- `M` `crates/core/src/transcriber.rs`
- `M` `crates/eval/src/pipeline/tests.rs`
- `M` `crates/mcp/src/redact.rs`
- `M` `crates/platform/src/ax.rs`
- `M` `crates/platform/src/hotkey/router.rs`
- `M` `crates/platform/src/lib.rs`
- `M` `crates/platform/src/paste/chord.rs`
- `M` `crates/platform/src/paste/macos.rs`
- `M` `crates/platform/src/paste/mod.rs`
- `M` `crates/platform/src/paste/windows.rs`
- `A` `crates/platform/src/selection/macos.rs`
- `A` `crates/platform/src/selection/mod.rs`
- `M` `crates/runtime/src/assembly.rs`
- `M` `crates/store/src/store.rs`
- `M` `crates/store/src/tests.rs`
- `M` `docs/guides/design/cleanup-prompt.md`
- `M` `docs/guides/design/selection-context.md`
- `M` `docs/guides/manual-check.md`
- `A` `docs/superpowers/plans/2026-11-13-selection-a.md`
- `A` `docs/superpowers/reports/2026-11-13-selection-a.md`

## 병합 뒤 실제 앱 확인 (2026-11-14)

main `9adebeb`(통계 수정과 이 작업을 합친 것)을 확인용 워크트리에서 빌드해 봤다. 합친 상태의 시험은 `cargo test` 통과 1665·실패 0·무시 56(`paste::macos` 5개 실행), UI 153 통과, 바인딩 변화 없음. 받아쓰기는 `say -v Yuna` 를 스피커로 틀어 내장 마이크로 받았다.

- **통과:** TextEdit 선택 뒤 받아쓰기(접근성, 선택 뒤에 붙고 선택은 그대로), 녹음 중 `Backspace` 로 빼기, 키를 뗀 뒤와 선택 없을 때 `Backspace` 를 가로채지 않음, 복사 키 대체 뒤 클립보드 복원, 편집할 수 없는 곳(Safari 본문은 `Unsupported` → 복사 키 대체 → 미리보기 강제), Finder 에서 복사 키를 보내지 않음, IntelliJ(빈 선택 `Nothing`, 실제 선택 접근성·편집 가능), `history.store_context: false`, `replay`, 로그에 내용 없음.
- **VS Code 빈 선택: 위험이 재현됐다.** 접근성이 꺼진 채 새로 띄운 VS Code 에서 선택 없이 받아쓰면 복사 키 대체가 지금 줄(20자)을 맥락으로 읽고 미리보기가 강제됐다. JetBrains 는 해당하지 않는다.
- **VS Code 실제 선택: 미리보기에서 바로 `Enter` 를 누르면 선택한 줄이 결과로 바뀌었다.** 복사 키로 읽은 선택은 편집 가능 여부를 몰라 접지 않기 때문이다(리뷰 반영 1회차 4번).
- **보지 못함:** 알약 「선택 N자」·첫 API 알림(알약 창이 접근성 트리에 없음), 수정 키 섞임(합성 수정 키를 녹음 키로 받지 않음).
- **덤:** 선택 뒤에 붙을 때 띄어쓰기가 없다(「설명합니다.이 문장을」). 클립보드를 되돌릴 때마다 Maccy 기록에 원래 클립보드 값이 새 복사로 다시 올라온다.

## D-62 보완 (2026-11-14)

[D-62](../../adr/d-62-selection-copy-fallback-fixes.md)는 위 「병합 뒤 실제 앱 확인」에서 나온 셋을 다룬 사용자 결정이다(「추천대로」). 띄어쓰기를 접근성 경로에만 두는 것은 작업 중에 물어 코디네이터가 판단했다. 브랜치 `feat/selection-a-fix`, 기준 main `e2a29cf`.

### 만든 것

| 결정 | 한 일 | 자리 |
| --- | --- | --- |
| VS Code 빈 선택 → 선택 없음 | 복사 키 대체가 클립보드를 되돌리기 전에 `vscode-editor-data` 형식과 `org.chromium.web-custom-data` 묶음을 읽는다. 묶음은 Chromium `Pickle` 로, 4바이트 경계에서 (이름 길이, UTF-16 이름)을 찾아 바로 뒤의 값을 읽는다. 그 JSON 의 `isFromEmptySelection` 이 참이면 `Ok(None)`. 로그에는 `empty_selection` 판정만 남긴다 | platform `selection::copied_without_selection`(순수), `paste::macos::copy_selection` |
| 복사 키로 읽은 선택 → 같은 창이면 화살표 | `PasteOptions::keep_selection` 이 `bool` 에서 `KeepSelection { Off, Collapse, ArrowKey }` 로 바뀌었다. 미리보기 입력에서 앱 `keep_in_preview` 가 고른다. 같은 창이면서 접근성으로 편집 가능 → `Collapse`, 같은 창이면서 복사 키 → `ArrowKey`, 그 밖 → `Off`. `ArrowKey` 는 `selection::collapse_by_arrow`(오른쪽 화살표 하나). 다른 앱이면 platform `TextInserter::insert` 가 지금처럼 끈다 | platform `paste::KeepSelection`·`keep_selection`, `selection::collapse_by_arrow`, 앱 `keep_in_preview` |
| 선택 뒤 띄어쓰기 | 앱은 `keep_selection == Collapse` 이고 `space_after_selection(맥락 텍스트, 결과)` 이 참일 때 `PasteOptions::space_before` 를 켠다. platform `insert` 는 실제로 접을 때만(같은 앱) 붙여넣는 텍스트 앞에 공백 하나를 둔다. 클립보드에만 남길 때와 기록의 `final_text` 에는 공백이 없다 | core `selection::space_after_selection`(순수), platform `insert`, 앱 `Dictation::process` |

### 판단

1. **VS Code 표시의 자리.** 브리프는 페이스트보드에 `vscode-editor-data` 형식이 있다고 적었다. 그런데 설치된 VS Code(`workbench.desktop.main.js`)를 보면 복사 이벤트에서 `clipboardData.setData("vscode-editor-data", JSON)` 으로 싣는다. Chromium 은 macOS 에서 이것을 `org.chromium.web-custom-data` 묶음에 넣는다. 그래서 둘 다 본다. 결정을 바꾼 것은 아니고, 표시를 찾는 자리를 정한 것이다. 묶음의 항목 수 폭에 기대지 않으려고 이름으로 찾는다.
2. **띄어쓰기는 접근성 경로에만**(코디네이터 판단, 물음 `msg_cdbdc76fb2ea`). 「같은 창」은 `FocusedApp::is_same_target` 으로 가리고, macOS 는 pid 단위다(같은 앱의 다른 창도 같은 곳으로 본다). 그래서 복사 키 경로에서 같은 창의 다른 입력 칸(Slack 지난 메시지 → 입력 칸 클릭)에 넣으면 공백이 그 칸 맨 앞에 들어간다. 대가로 VS Code 에서 바로 `Enter` 하면 결과가 선택에 붙을 수 있다. D-62 「대가」에 적었다.
3. **화살표의 같은 창 대가를 더 적었다.** 결정이 적은 대가는 「편집할 수 없는 곳에 포커스가 남으면 화살표가 그리로 간다」였다. 여기에 「같은 창의 다른 칸을 클릭했으면 그 칸 커서가 한 글자 밀린다(끝이거나 비었으면 영향 없음)」를 더했다. 결정의 「같은 창이면」에서 그대로 나오는 결과다. manual-check 의 옛 문장(「커서 가운데 → 한 글자 밀리지 않는다(복사 키로 읽은 선택은 접지 않는다)」)은 이 규칙과 맞지 않아 「미리보기에서 바로 `Enter`」 확인으로 바꿨다.
4. **공백은 붙여넣는 글자에만 넣고 `final_text` 에는 넣지 않는다.** 기록의 결과는 정리 결과 그대로다. `paste_last` 는 커서 자리에 넣으므로 이 공백이 필요 없다.
5. **붙여넣기 띄어쓰기 규칙은 설계에 없었다.** text-insertion.md 에도 없어 새로 정했다(D-62 결정 3, selection-context.md 「맥락 방식의 입력 위치」).

### 검증

- `cargo fmt --all --check`: 통과
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 없음
- `cargo test --workspace --no-fail-fast`: 통과 1675, 실패 0, 무시 56(`paste::macos` 5개 실행). 기준 main 1665 에 새 시험 10개가 더해졌다.
- UI(`apps/desktop/ui`): `pnpm test` 통과 153, `pnpm typecheck`·`pnpm lint` 통과
- 바인딩: `export_bindings` 로 다시 만들었고 `bindings.ts` 는 바뀌지 않았다(platform 옵션은 UI 에 나가지 않는다).

새 시험: platform `selection::tests::{a_vscode_copy_without_a_selection_is_no_selection, a_vscode_copy_of_a_real_selection_is_used, a_copy_without_the_editor_data_is_used, broken_editor_data_is_used_as_copied}`(형식 없음·참·거짓·깨진 JSON·잘린 묶음), `insert::tests::the_space_before_goes_only_after_a_kept_selection`, core `selection::tests` 3개(`a_space_goes_between…`, `no_space_when_either_side_already_has_one`, `no_space_for_an_empty_side`), 앱 `dictation::tests::{the_copy_fallback_selection_is_not_collapsed_in_another_app, no_space_after_a_selection_that_ends_with_a_newline}`. 고친 시험: `the_copy_fallback_reads_after_the_recording_starts_and_previews`(이제 `ArrowKey`·공백 없음), `a_selection_in_an_editable_field_is_context_and_is_not_overwritten`(공백), `the_selection_is_kept_only_in_the_starting_app`(두 방식), `keep_selection` 단언 9곳(`bool` → `KeepSelection`).

### 구분력

프로덕션 코드만 되돌리고 `--no-fail-fast` 로 돌렸다. 파일은 스크래치에 둔 사본으로 직접 되돌려 `cmp` 로 같음을 확인했다(`git status` 는 이 작업의 변경만).

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| `copied_without_selection` 이 늘 거짓 | `a_vscode_copy_without_a_selection_is_no_selection` |
| `keep_in_preview` 의 복사 키 갈래를 뺌 | `the_copy_fallback_reads_after_the_recording_starts_and_previews` |
| 복사 키 갈래의 같은 창 조건을 뺌 | `the_copy_fallback_selection_is_not_collapsed_in_another_app` |
| 앱이 `space_before` 를 켜지 않음 | `a_selection_in_an_editable_field_is_context_and_is_not_overwritten` |
| 앱이 `ArrowKey` 에도 `space_before` 를 켬 | `the_copy_fallback_reads_after_the_recording_starts_and_previews` |
| 앱이 판정 없이 늘 공백 | `no_space_after_a_selection_that_ends_with_a_newline` |
| platform 이 공백을 넣지 않음 / 접지 않아도 넣음 | `the_space_before_goes_only_after_a_kept_selection`(둘 다) |
| `space_after_selection` 이 늘 참 | `no_space_when_either_side_already_has_one`, `no_space_for_an_empty_side` |

**단위 시험이 없는 곳:** 두 군데다. ① `paste::macos::copy_selection` 이 두 형식을 읽어 판정에 넘기고 `Ok(None)` 으로 거르는 연결부. 일반 클립보드를 써서 시험이 사용자의 클립보드를 건드리기 때문이다(앞 절의 `copy_selection` 과 같은 이유). ② `keep_selection` 이 `ArrowKey` 일 때 실제 화살표 키를 보내는 분기(실제 키 입력). 둘 다 앱 확인에서 본다.

### 앱 확인에서 볼 것 (manual-check.md 의 행 이름)

- 「선택 텍스트 (맥락: 복사 키 대체)」 ②: 선택 없이 VS Code(있으면 Cursor 도)에서 받아쓰면 「선택」 표시가 없고 미리보기가 강제되지 않는지. 로그 `empty_selection=true` 와 클립보드 복원도 본다. **표시를 못 찾으면**(`empty_selection=false` 인데 지금 줄이 맥락으로 들어감), 그 VS Code 판에서 클립보드 형식 목록이 무엇인지 적는다.
- 같은 행 「미리보기에서 바로 `Enter`」: VS Code 에서 고른 낱말이 그대로 남고 결과가 뒤에 붙는지(`collapse` 가 `ArrowKey`). 다른 앱에 넣으면 화살표를 보내지 않는지.
- 「선택 텍스트 (맥락: 읽기와 입력 위치)」: TextEdit 에서 마침표로 끝나는 문장을 선택하면 「설명합니다. 이 문장을」처럼 공백 하나 뒤에 붙는지. 줄바꿈까지 선택했으면 공백이 없는지.
- 대가 확인(선택): Slack 처럼 복사 키로 읽는 앱에서 지난 메시지를 선택해 받아쓰고, 같은 창의 입력 칸에 글을 써 둔 채 커서를 가운데 두고 `Enter` → 커서가 한 글자 밀린 자리에 붙는다(D-62 「대가」). 공백은 생기지 않아야 한다.

### 바뀐 파일

- `M` `Cargo.lock`
- `M` `apps/desktop/src-tauri/src/dictation/mod.rs`
- `M` `apps/desktop/src-tauri/src/dictation/tests.rs`
- `M` `crates/core/src/selection.rs`
- `M` `crates/core/src/selection/tests.rs`
- `M` `crates/platform/Cargo.toml`
- `M` `crates/platform/src/insert.rs`
- `M` `crates/platform/src/lib.rs`
- `M` `crates/platform/src/paste/macos.rs`
- `M` `crates/platform/src/paste/mod.rs`
- `M` `crates/platform/src/selection/mod.rs`
- `A` `docs/adr/d-62-selection-copy-fallback-fixes.md`
- `M` `docs/adr/d-20-selection-context.md`
- `M` `docs/adr/readme.md`
- `M` `docs/guides/design/selection-context.md`
- `M` `docs/guides/manual-check.md`
- `M` `docs/superpowers/reports/2026-11-13-selection-a.md`

띄운 것: 없음(실제 앱·개발 서버를 띄우지 않았다) / 끈 것: 없음

## D-62 병합 뒤 실제 앱 확인 (2026-11-14)

main `e6b4f7d` 빌드로 봤다. `cargo test -p talkloft-platform -p talkloft-core` 통과 438·실패 0(`paste::macos` 5개 실행).

- **VS Code 빈 선택: 통과.** `empty_selection=true`, `applied=false`, 기록 `mode dictate`·선택 없음, 미리보기 없음, 클립보드 복원. VS Code 는 빈 선택이든 실제 선택이든 같은 형식(`public.utf8-plain-text`, `org.chromium.web-custom-data` 등)을 싣고, 표시 `isFromEmptySelection` 은 `web-custom-data` 묶음 안의 `vscode-editor-data` 에만 있다(따로 된 형식은 없었다).
- **VS Code 실제 선택, 미리보기에서 바로 `Enter`: 네 번 중 세 번 통과, 첫 번째 한 번 실패.** 통과하면 `collapse=ArrowKey` 로 선택이 남고 결과가 공백 없이 바로 뒤에 붙는다(D-62 대가). 실패한 한 번은 로그가 같은데(`status="inserted"`) VS Code 에 화살표도 붙여넣기도 들어가지 않았다. 패널을 닫은 뒤 화살표까지 3ms(통과는 8~45ms)였다. 추정 원인: `shell/preview_panel.rs` `PreviewPanel::set(None)` 이 `orderOut` 을 메인 스레드에 넘기고 기다리지 않아 패널이 아직 키 창일 때 키가 나갔을 수 있다. 확정하지 못했다.
- **TextEdit 띄어쓰기: 통과.** 마침표로 끝난 선택 뒤에 공백 하나, 줄바꿈까지 선택하면 공백 없음.
- **Safari 본문·IntelliJ: 통과**(앞 확인과 같다).
- **보지 못함:** 같은 앱의 다른 창으로 옮겨 넣는 대가(VS Code 로그인 창 때문에 중단).
