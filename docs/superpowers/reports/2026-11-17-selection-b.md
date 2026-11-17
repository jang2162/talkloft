# 선택 텍스트 B: 명령 방식 (2026-11-17)

[D-20](../../adr/d-20-selection-context.md)·[selection-context](../../guides/design/selection-context.md) 「명령 방식」의 작업 기록이다. 음성 트랙 순서 3([D-53](../../adr/d-53-two-track-roadmap.md)), D-47 순서 4. A(맥락 방식, [판단 기록](2026-11-13-selection-a.md))에 이은 B 다. 브랜치 `feat/selection-b`, 기준 main `027fb1b`. 계획은 [plans/2026-11-17-selection-b.md](../plans/2026-11-17-selection-b.md). 작업 중 사용자 결정 [D-66](../../adr/d-66-command-mode-without-a-rewrite.md)을 받았다.

## 만든 것

| 설계 절 | 한 일 | 자리 |
| --- | --- | --- |
| `edit_selection` 단축키 | `HotkeyAction::EditSelection` 의 누름이 명령 방식 녹음을 시작한다(A 까지는 `Notice::Unsupported`, 이 알림은 지웠다). 프로필은 대상 앱으로 고른다. 미리보기 패널이 열려 있으면 「미리보기를 먼저 끝내 주세요」로 거절 | 앱 `Dictation::handle`·`start(forced, command)` |
| 선택 읽기 | A 부품 그대로: 마이크를 연 뒤 platform `read_selection`, 접근성으로 판단할 수 없으면 `Paster::copy_selection`(복사 키 대체, 녹음과 따로). 제외 앱은 core `selection::excluded`, 길이는 `selection::exceeds` | 앱 `dictation::command::{policy, judge_read, judge}`, `Dictation::read_command_selection`, `spawn_copy_selection(…, command)` |
| 시작하지 않음 | 선택 없음·제외 앱·비밀번호 칸·`max_chars` 초과·`llm.enabled: false` 면 녹음을 기록 없이 버리고 `Notice::Command { reason }`(D-66). 접근성이면 녹음 알약을 띄우기 전, 복사 키면 결과가 온 때(녹음 중이면 `abort_command`, 키를 뗀 뒤면 처리가 `SelectionSlot::refusal` 을 보고) | 앱 `command.rs`, `selection.rs` `SelectionSlot::refuse` |
| 명령 프롬프트 | system = 설계의 `<TASK>` 그대로(`COMMAND_SYSTEM`, 판 `d20.1`), user = `<INSTRUCTION>{지시}</INSTRUCTION>\n<SELECTED_TEXT>\n{선택}\n</SELECTED_TEXT>`(닫는 태그 이스케이프). 정리 층·용어·예시는 싣지 않는다. 지시가 짧아도 건너뛰지 않는다. `max_output_tokens` = (지시+선택 추정치)×2+64 | core `Cleaner::command`, `AssembledPrompt::command`, `prompt::wrap_command` |
| 명령 출력 검사 | 정리 단계(사고 블록·태그·펜스·따옴표·라벨)는 같고, 빈 결과와 설명문만 거른다(`GuardFailure::Explanation`). 길이 비율·용어 보존·베낀 구절은 보지 않는다. `GuardReport.length_range` 를 `Option` 으로 바꿔 명령 방식은 싣지 않는다(정리 방식의 JSON 은 그대로) | core `guard::check_command`, `starts_with_explanation` |
| 체인 | 프로필 `command_chain` → 프로필 `chain` → `llm.chain` 한 함수(`talkloft_config::command_chain`). runtime `Assembly::profile_command_chain`(1단계 판단 기록의 빠진 것), 준비 운전 `warm_command_llm`·`command_warm_up_target`. 앱 `LlmSource::command_chain`·`warm_command` | config `profiles.rs`, runtime `assembly.rs`, 앱 `ConfiguredLlm` |
| 미리보기 | 늘 미리보기. 패널에 「원래 선택」·「새 텍스트」 두 칸(`PreviewView.command`). 조각의 원문은 조각 자신(맞출 LLM 입력이 없음). `R`·다시 말하기(Space·녹음 키)·`1`~`9` 는 `PreviewError::NotInCommand`/거절, 번호 칸 없음. 키 안내 줄이 다르다 | 앱 `preview.rs`, UI `preview/{view.ts,Preview.tsx}`, `styles.css` |
| 대체 입력 | 원래 앱으로(다른 앱으로 갔어도 묻지 않고 되살림) → 선택이 그대로인지 확인 → `KeepSelection::Off`·띄어쓰기 없음·`on_focus_change: clipboard`·`press_enter` 는 `⌘Enter` 만으로 붙여넣기. 바뀌었으면 `hold_keys` 로 클립보드에만 남기고 알림 `ClipboardReason::SelectionChanged` | 앱 `Dictation::{deliver_command, still_selected}`, `command::still_selected` |
| 다시 쓰지 못함 | 체인이 모두 실패하면 패널 없이 「선택 텍스트를 다시 쓰지 못했어요. 선택은 그대로예요」, 기록 `failed`·`fallback_*`(D-66) | 앱 `command::on_chain_failure` |
| 표시 | 녹음 알약 「고칠 선택 N자」(Backspace 안내 없음), 첫 API 공유 알림은 명령 체인으로 보고 문구 「선택 텍스트를 고칠 때 …에 보내요」. 「처음」을 세는 store 질의는 `command` 발화도 센다 | 앱 `PillSelection.command`, store `has_context_utterance`, UI `pill/view.ts`·`format.ts` |
| 기록 | `mode = command`, 선택 열은 A 의 `SelectionContext::record` 그대로(`store_context` 따름), `output_mode = preview`. 말투 비교(`tone_shift`)는 남기지 않는다 | 앱 `process`, core `trace::clean_text` |
| replay | `command` 트레이스는 저장된 선택으로 `Cleaner::command`, 체인은 `command_chain(...)`. 선택을 저장하지 않았으면 `Plan::Skip("no_selection")`·`NotStored`. 변형 `llm` 은 `command_chain` 도 바꾼다. 사람용 줄 「선택 텍스트 포함」/「…저장하지 않아 다시 쓰지 않음」 | core `playground/{experiment,variant}.rs`, CLI `playground.rs` |

## 브리프에 없던 판단

1. **대체 직전 확인은 경로마다 다시 읽는다**(코디네이터 승인). 앞 앱이 녹음을 시작한 앱(`is_same_target`)인지 먼저 보고, 다르면 다시 읽지 않는다(다른 앱에 Cmd+C 를 보내지 않는다). 접근성 경로는 `read_selection` 의 `AXSelectedText` 를, 복사 키 경로는 `copy_selection` 으로 다시 복사해 글자를 그대로 비교한다. 복사 키 경로의 클립보드 복원은 A 의 지킨 복원(`may_restore_after_copy`·`watch_late_copy`)을 그대로 탄다. 선택을 풀어 둔 VS Code 는 D-62 판정으로 `None` 이 되어 「바뀜」이다. 복사 키 다시 읽기는 D-63 의 패널 내려감 확인 **뒤**라 Cmd+C 가 패널로 가지 않는다. 패널이 내려가지 않아 키를 붙잡을 때(`hold_keys`)는 다시 읽지 않는다.
2. **선택이 바뀐 대체는 platform 을 고치지 않고 `hold_keys` 로 클립보드에만 남긴다.** platform 의 `ClipboardOnlyReason::KeysHeld` 길을 그대로 쓰고, 앱이 알림 사유만 `SelectionChanged` 로 바꾼다. 로그는 `selection checked before replacing` 의 `same=false` 로 가린다.
3. **`<TASK>` 는 system, 지시·선택은 user.** A 판단 1과 같은 까닭(프롬프트 버전 해시, `store_context` 우회). 설계 문구는 바꾸지 않았다.
4. **설명문의 꼴.** 첫 줄이 「(다음은·아래는) … 수정된·바꾼·번역한 … 텍스트·문장·글 … 입니다(:)」 또는 「(Sure!) Here is the rewritten text:」 꼴이면 거른다. 「입니다」류나 콜론으로 끝나야 한다 — 「회의록 정리 결과」 같은 제목 한 줄을 지키려고. 선택 텍스트 첫 줄도 그 꼴이면 거르지 않는다(정리 검사의 라벨 규칙과 같은 생각). 끝에 붙은 설명(「변경 사항: …」)은 거르지 못한다.
5. **명령 방식은 프로필의 정리 설정을 쓰지 않는다.** 스타일·지시문·사용자 층·용어는 싣지 않는다. 정리 규칙의 「지시를 따르지 않는다」가 명령과 부딪힌다. `llm.enabled: false` 는 D-66(사용자 결정)으로 시작하지 않는다.
6. **`Backspace` 는 등록하지 않는다**(승인). `busy_level` 이 명령 녹음이면 `Selection` 을 내지 않고, `drop_selection` 도 명령 녹음은 건너뛴다.
7. **패널 조작**(승인): `R`·다시 말하기·`1`~`9` 를 막고 고치기·지우기·전체 편집·`⌘Enter`·`Esc` 는 둔다. 녹음 단축키는 다시 말하기가 아니라 거절(`PreviewOpen`)이다.
8. **명령 녹음은 `retry_last` 로 남기지 않는다.** 다시 처리는 받아쓰기라 지시를 글로 넣게 된다. 명령 뒤 `retry_last` 는 「다시 처리할 녹음이 없어요」다.
9. **명령 패널의 편집은 수정 로그에 남기지 않는다.** 수정 로그 쌍(LLM 입력 → 원한 결과)은 정리 예시(7단계 few-shot)가 되는데, 명령 방식의 LLM 입력은 지시다. 편집 수는 `preview_edit_count` 에 남는다.
10. **말투 비교를 남기지 않는다.** 지시와 다시 쓴 글을 비교하면 통계의 말투 변화가 오염된다(`trace::clean_text` 가 명령 정리기면 건너뜀).
11. **replay 의 저장 안 한 명령 트레이스는 건너뛴다**(승인). 맥락 없이 돌리면 정리 결과라 원래와 비교할 수 없다.
12. **CLI replay 사람용 줄의 「선택 텍스트 맥락 포함」을 「선택 텍스트 포함」으로 바꿨다.** 명령 트레이스에도 같은 줄이 나오기 때문이다. manual-check 「선택 텍스트 (맥락: 기록)」 문구도 고쳤다. JSON(`context`)은 그대로다.
13. **`GuardReport.length_range` 를 `Option` 으로.** `Some` 은 같은 JSON 이라 평가 `items.jsonl` 옛 결과를 그대로 읽는다(`old_run_records_read_back_unchanged` 등 통과).

## 원본과 다르게 한 것

- **명령 방식도 선택 텍스트의 용어를 STT 용어 앞에 더한다**(리뷰 L5, 코디네이터 승인). 원래 설계의 STT 단계는 맥락 방식에만 있었다. A 의 `SelectionSlot` 을 그대로 써서 생긴 동작이고 그대로 두었다. 지시에 선택 텍스트의 이름·용어를 말할 수 있어(「Kim 을 김 팀장님으로」) 맞히는 데 도움이 되고, 덤프는 D-65 지우기가 맥락 방식과 같이 지운다. selection-context.md 「명령 방식」에 「STT 단계는 맥락 방식과 같다」를 더했다.
- 그 밖에는 없다. 규칙 10과 닿는 두 경우, `llm.enabled: false`, 편집할 수 없는 곳의 선택(리뷰 M1)은 설계가 정하지 않아 물었고 D-66(사용자 결정)으로 정했다. 구현 안내 규칙 10 줄에 명령 방식 예외를 적었다.

## Windows (D-40, 실제 기기 확인 못 함)

- A 와 같이 기존 관례를 따랐다. Windows 의 `read_selection` 은 늘 `Nothing`, `copy_selection` 은 `Ok(None)` 이라 **명령 방식은 늘 「고칠 텍스트를 먼저 선택해 주세요」로 시작하지 않는다.** 대체 입력(키 붙잡기·클립보드에만)은 공통 경로라 Windows 전용 코드를 더하지 않았다. 새 `#[cfg]` 블록은 없다.

## 검증

- `cargo fmt --all --check`: 통과
- `cargo clippy --workspace --all-targets -- -D warnings`(`--all-features` 없이): 경고 0
- `cargo test --workspace --no-fail-fast`: 통과 1716, 실패 0, 무시 56. `paste::macos` 5개 실행(D-58)
- UI(`apps/desktop/ui`): `pnpm test` 통과 157(실패 0), `pnpm typecheck`·`pnpm lint` 통과
- 바인딩: `cargo run -p talkloft-app --example export_bindings` 로 다시 만들었다(`CommandReason`, `Notice.command`, `ClipboardReason.selection_changed`, `PillSelection.command`, `PreviewView.command`·`PreviewCommand`, `CommandError.preview_command`, `Notice.unsupported` 빠짐).
- dev 평가: 하지 않았다. 정리 방식의 프롬프트·검사·기본 설정은 바뀌지 않았다(`BASE_PROMPT_VERSION` 그대로).

새 시험(Rust 31, UI 4): config `command_chain_falls_back_to_the_chain_then_llm_chain`, core `cleaner::tests` 7(`command_system_is_the_design_task`, `command_request_puts_the_instruction_and_selection_in_the_user_message`, `a_short_instruction_is_not_skipped`, `command_check_rejects_empty_and_explanations`, `command_check_keeps_long_and_short_rewrites`, `an_explanation_line_in_the_selection_is_not_rejected`, `cleanup_reports_keep_their_length_range`), `playground::tests` 3(`replay_runs_a_command_trace_with_the_command_chain_and_prompt`, `replay_skips_a_command_trace_without_the_stored_selection`, `a_chain_variant_also_replaces_the_command_chain`), 앱 `dictation::command::tests` 3, 앱 `dictation::tests` 명령 절 17. 늘린 시험: runtime `command_chain_providers_are_prebuilt_and_their_key_problems_reported`(명령 체인 세 갈래), store `context_utterances_are_found_per_profile`(`command`). UI: `view.test.ts` 2, `pill/view.test.ts` 1, `format.test.ts` 1.

## 구분력

핵심 판정마다 프로덕션 코드만 되돌리고 `--no-fail-fast` 로 돌렸다. 파일은 스크래치 사본으로 직접 되돌려 `cmp` 로 같음을 확인했고, 끝난 뒤 `git status` 는 깨끗했다. 모두 새 시험이 실패했다.

| 판정 | 되돌린 것 | 실패한 시험 |
| --- | --- | --- |
| 체인 폴백 | `command_chain` 이 늘 `llm.chain` | config `command_chain_falls_back…`, runtime `command_chain_providers_are_prebuilt…`, core `replay_runs_a_command_trace…`, 앱 `a_command_uses_the_profile_command_chain` |
| 명령 출력 검사(설명문) | 설명문 판정을 끔 | `command_check_rejects_empty_and_explanations`, 앱 `an_explanation_falls_back_to_the_next_provider` |
| 명령 출력 검사(길이 비율 없음) | 명령 정리기가 정리 검사를 씀 | core 4(`command_check_keeps_long_and_short_rewrites` 등), 앱 12 |
| 선택이 같은지 확인 | `still_selected` 가 늘 참 | `the_selection_is_the_same_only_in_the_same_app_with_the_same_text`, 앱 `a_changed_selection_is_not_replaced`, `a_selection_that_went_away_is_not_replaced`, `a_copied_selection_is_checked_by_copying_again` |
| 확인 경로(복사 키) | 복사 키 경로도 접근성으로 다시 읽음 | `a_copied_selection_is_checked_by_copying_again` |
| 대체 거절 경로 | 바뀌었어도 키를 붙잡지 않음 / 알림 사유를 바꾸지 않음 | 앞 셋 / `a_changed_selection_is_not_replaced` |
| 길이 초과로 시작 안 함 | `exceeds` 를 보지 않음 | `a_selection_over_max_chars_does_not_start`, `a_selection_that_cannot_start_a_command_is_dropped_without_a_record` |
| 시작 안 함(복사 키) | 녹음 중 거절을 버리지 않음 / 키를 뗀 뒤 거절을 처리가 보지 않음 | `nothing_copied_drops_the_command_while_recording` / `a_late_copy_that_cannot_start_the_command_is_dropped_after_release` |
| LLM 을 끈 프로필 | `llm_allowed` 가 늘 참 | `a_profile_with_llm_off_does_not_start_a_command` |
| 다시 쓰지 못함(D-66) | 실패해도 패널로 감 | `a_failed_rewrite_leaves_the_selection_alone` |
| 기록 `mode` | 명령도 `dictate`·`dictate_with_context` | `a_command_rewrites_the_selection_and_replaces_it_after_the_preview`, `a_failed_rewrite_leaves_the_selection_alone`, `backspace_does_not_drop_the_command_selection` |
| replay 의 `command_chain` | 명령 트레이스도 정리 체인 | `replay_runs_a_command_trace_with_the_command_chain_and_prompt` |
| replay 의 저장 안 한 선택 | 건너뛰지 않음 | `replay_skips_a_command_trace_without_the_stored_selection` |

**단위 시험이 없는 곳:** 실제 접근성 다시 읽기·복사 키 다시 복사(platform 의 실물), 패널의 두 칸 배치(웹뷰 그림). 앱 확인에서 본다.

## 남은 것

- **확인과 붙여넣기 사이의 틈.** 다시 읽은 뒤 붙여넣기 키까지(수 ms, 복사 키 경로는 다시 복사의 수백 ms 뒤) 사용자가 선택을 바꾸면 막지 못한다.
- **복사 키 경로의 클립보드 왕복이 한 번 늘었다.** 넣을 때마다 원래 클립보드를 한 번 더 저장·복원한다(Maccy 같은 관리자에 원래 값이 한 번 더 올라올 수 있다, A 「덤」과 같은 현상).
- **끝에 붙은 설명**(「변경 사항: …」)과 「Sure!」 한 줄 뒤 바로 본문은 거르지 못한다. 실제 응답으로 꼴을 넓힐지 본다.
- **첫 공유 알림의 명령 체인 갈래**는 단위 시험으로 따로 보지 않았다(맥락 방식 시험이 같은 함수를 지킨다).
- **Windows** 명령 방식 전부(위 절).
- A 에서 넘어온 「`stt.use_vocabulary: false` 의 맥락 용어」·「`llm_raw_output` 의 선택 텍스트」는 명령 방식에도 같다(「원본과 다르게 한 것」의 STT 용어, 아래 「앱 확인에서 볼 것」 ⑤).
- **D-56 「최근 오디오 보관과 `replay --from stt`」**는 B 다음 작업이다(브리프).

- **재확인은 글자만 비교하고 자리는 보지 않는다**(리뷰 L1). 같은 앱에서 같은 글자를 다른 곳에서 다시 선택하면 그 자리가 바뀐다. 접근성 경로는 `AXSelectedTextRange` 를 함께 저장·비교하면 막을 수 있다(platform 이 지금 범위를 들고 있지 않다, A 「B 에 넘길 것」). 설계 문구(「선택 텍스트가 변하지 않음」)는 지킨다. 앱 확인에서 본다.
- **설명문 검사의 빈틈과 오탐**(리뷰 L6). 끝에 붙은 설명과 「Sure!」 한 줄 뒤 본문은 거르지 못한다(미리보기가 강제이고 `Delete` 로 그 조각을 지울 수 있다). 오탐은 안전한 쪽이다: 「다음은 수정된 일정입니다:」를 「영어로」 하면 첫 줄 「Here is the updated schedule:」이 걸려 다시 쓰지 못함이 된다 — 선택 첫 줄 보호는 같은 언어에서만 먹는다. 앱 확인에서 실제 응답의 꼴을 본다.
- **복사 키로 읽은 편집할 수 없는 곳**(Slack 지난 메시지 등)은 가리지 못해 대체를 시도한다(D-66 「대가」).

## 앱 확인에서 볼 것 (manual-check.md 의 행 이름)

- 「선택 텍스트 (명령: 다시 써서 대체)」: TextEdit 접근성 경로에서 선택한 문장이 **바뀌는지**(뒤에 붙으면 실패), 공백이 더해지지 않는지, 패널의 두 칸·키 안내·번호 칸 없음. VS Code 복사 키 경로에서 낱말만 바뀌고 클립보드가 돌아오는지. 다른 앱을 거쳐도 묻지 않고 돌아가는지. `command_chain`.
- 「선택 텍스트 (명령: 선택이 바뀜)」: 선택을 바꾸거나 풀면 대체하지 않고 클립보드에만, 알림 문구. VS Code 에 Cmd+C 가 한 번 더 가는 것. TextEdit 에서 같은 낱말이 두 번 나올 때 다른 쪽을 선택하고 `Enter` 하면 어느 쪽이 바뀌는지(리뷰 L1).
- 「선택 텍스트 (명령: 편집할 수 없는 곳)」: 패널의 미리 알림과 키 안내, `Enter`·`⌘Enter` 가 클립보드에만 남기는지, 로그에 다시 읽은 줄이 없는지. Safari 본문이 복사 키 경로로 가면 Slack·Mail 로 다시 본다.
- 「선택 텍스트 (명령: 패널 조작)」: `R`·`Space`·`1`·녹음 키·`edit_selection` 이 막히는지, 고친 뒤 대체, `⌘Enter`, `Esc`.
- 「선택 텍스트 (명령: 시작하지 않음)」: 다섯 까닭과 `llm.enabled: false` 의 알림, 기록 행이 없는지, 단축키 상태가 돌아오는지.
- 「선택 텍스트 (명령: 다시 쓰지 못함과 기록)」: 실패 알림·`failed`, `traces show --json` 의 `mode=command`·`length_range` 없음, `replay`, `retry_last` 거절, 로그에 내용 없음.
- ⑤ 명령 방식의 STT 용어: 녹음 중 접근성으로 읽은 선택은 A 와 같이 STT 용어 앞에 붙는다(`stt_params_json.context_terms`). 지시 받아쓰기에 선택 텍스트의 영어 단어가 끼어드는지 본다.
- 알약 「고칠 선택 N자」가 좁은 알약에서 이름을 밀어내지 않는지(A 「알약 폭」과 같다).

## 리뷰 반영 1회차 (2026-11-17)

리뷰(코디네이터 판정, 「병합」)의 M1 은 사용자 결정 (나)로 D-66 4절에 더했고, L2·L3·L4·L5 를 고쳤다. L1·L6 은 위 「남은 것」에 적고 앱 확인으로 본다.

| 지적 | 고친 것 | 시험 |
| --- | --- | --- |
| M1 편집할 수 없는 곳의 선택에도 붙여넣음 | 접근성이 `editable == Some(false)` 로 읽었으면 명령·미리보기는 하되 패널이 「편집할 수 없는 곳이라 바꾸지 않고 클립보드에만 남겨요」를 미리 보이고(`PreviewCommand::replaceable`, 키 안내 「Enter 클립보드에 남기기 …」), `Enter`·`⌘Enter` 는 다시 읽지 않고 `hold_keys` 로 클립보드에만 남긴 뒤 「편집할 수 없는 곳이라 바꾸지 않고 클립보드에만 남겼어요」(`ClipboardReason::NotEditable`). 기록 `clipboard_only`. 복사 키로 읽어 편집 가능 여부를 모르면(`None`) 지금처럼 재확인 뒤 대체 — Electron 편집기(VS Code)가 이 길이라 막으면 명령 방식을 못 쓴다. 패널이 안 내려가 키를 붙잡을 때는 「붙여넣지 못함」이 앞선다 | 앱 `a_selection_that_cannot_be_edited_is_rewritten_to_the_clipboard`, `command::tests::only_a_selection_read_as_not_editable_is_not_replaceable`, UI `view.test.ts`(미리 알림·키 안내), `format.test.ts`(알림 문구) |
| L2 `trace.llm == None` 을 실패로 보지 않음 | `on_chain_failure` 가 LLM 결과(`Option<&LlmOutput>`)를 받아 `None` 도 「다시 쓰지 못함」으로 본다 | `command::tests::no_rewrite_is_a_failure_even_without_an_llm_record` |
| L3 키를 붙잡을 때 다시 읽지 않는 분기의 시험 없음 | 코드는 그대로(편집할 수 없는 곳 판정에도 같은 조건) | 앱 `a_panel_that_stays_on_screen_is_not_reread_for_a_command`(편집 가능·불가 두 경우, 다시 읽은 수 1, 알림 `PasteFailed`) |
| L4 D-66 의 과정 흔적 | 상태 줄을 「확정 (2026-11-17). 사용자 결정. D-20 보완.」으로, 「검토한 대안」의 (나)·「코디네이터 추천안」 표기를 뺐다 | — |
| L5 명령 방식 STT 용어가 설계에 새로 들어감 | 판단 14를 「원본과 다르게 한 것」으로 옮겼다(코디네이터 승인) | — |

알림 문구는 기존 `ClipboardReason` 꼴(「…라 클립보드에만 남겼어요」)에 맞춰 「편집할 수 없는 곳이라 바꾸지 않고 클립보드에만 남겼어요」로 정했다(코디네이터 예시 「여기는 바꿀 수 없어 클립보드에 남겼어요」를 같은 체계로 옮김). 「바꾸지 않고」는 옆 사유 「선택이 바뀌어 바꾸지 않고 …」와 맞췄다.

구분력(프로덕션 코드만 되돌려 `--no-fail-fast`, 스크래치 사본으로 되돌린 뒤 `cmp`, 끝난 뒤 `git status` 는 이 작업의 변경만):

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| `replaceable` 이 늘 참 | `only_a_selection_read_as_not_editable_is_not_replaceable`, `a_selection_that_cannot_be_edited_is_rewritten_to_the_clipboard` |
| 편집할 수 없는 곳의 알림 사유를 바꾸지 않음 | `a_selection_that_cannot_be_edited_is_rewritten_to_the_clipboard` |
| `on_chain_failure` 가 `None` 을 실패로 보지 않음 | `no_rewrite_is_a_failure_even_without_an_llm_record` |
| 키를 붙잡아도 다시 읽음(`!hold_keys &&` 지움) | `a_panel_that_stays_on_screen_is_not_reread_for_a_command` |
| 키를 붙잡아도 편집할 수 없는 곳 판정이 앞섬 | `a_panel_that_stays_on_screen_is_not_reread_for_a_command` |

검증(반영 뒤):

- `cargo fmt --all --check`: 통과
- `cargo clippy --workspace --all-targets -- -D warnings`(`--all-features` 없이): 경고 0
- `cargo test --workspace --no-fail-fast`: 통과 1720(`test result` 줄 합산. 1716 에 새 시험 4개), 실패 0, 무시 56. `... ok` 줄로 다시 세면 1719 — 한 줄이 다른 출력과 섞인다(리뷰어의 셈과 같은 현상), 실패 줄은 0. `paste::macos` 5개 실행(D-58)
- UI: `pnpm test` 통과 158(실패 0, 새 시험 1개 + 기존 시험에 단언 더함), `pnpm typecheck`·`pnpm lint` 통과
- 바인딩: `export_bindings` 로 다시 만들었다(`ClipboardReason.not_editable`, `PreviewCommand.replaceable`)

## 바뀐 파일

A 는 새 파일, M 은 고친 파일. 무음 트랙 몫(통계)은 건드리지 않았다.

- `M` `apps/cli/src/playground.rs`
- `M` `apps/desktop/src-tauri/src/commands/error.rs`
- `A` `apps/desktop/src-tauri/src/dictation/command.rs`
- `M` `apps/desktop/src-tauri/src/dictation/mod.rs`
- `M` `apps/desktop/src-tauri/src/dictation/preview.rs`
- `M` `apps/desktop/src-tauri/src/dictation/selection.rs`
- `M` `apps/desktop/src-tauri/src/dictation/tests.rs`
- `M` `apps/desktop/src-tauri/src/events.rs`
- `M` `apps/desktop/ui/src/bindings.ts`
- `M` `apps/desktop/ui/src/format.test.ts`
- `M` `apps/desktop/ui/src/format.ts`
- `M` `apps/desktop/ui/src/pill/view.test.ts`
- `M` `apps/desktop/ui/src/pill/view.ts`
- `M` `apps/desktop/ui/src/preview/Preview.tsx`
- `M` `apps/desktop/ui/src/preview/view.test.ts`
- `M` `apps/desktop/ui/src/preview/view.ts`
- `M` `apps/desktop/ui/src/styles.css`
- `M` `crates/config/src/lib.rs`
- `M` `crates/config/src/profiles.rs`
- `M` `crates/core/src/cleaner.rs`
- `M` `crates/core/src/cleaner/guard.rs`
- `M` `crates/core/src/cleaner/prompt.rs`
- `M` `crates/core/src/cleaner/tests.rs`
- `M` `crates/core/src/lib.rs`
- `M` `crates/core/src/playground/experiment.rs`
- `M` `crates/core/src/playground/tests.rs`
- `M` `crates/core/src/playground/variant.rs`
- `M` `crates/core/src/trace.rs`
- `M` `crates/runtime/src/assembly.rs`
- `M` `crates/runtime/src/tests.rs`
- `M` `crates/store/src/store.rs`
- `M` `crates/store/src/tests.rs`
- `M` `docs/adr/d-20-selection-context.md`
- `A` `docs/adr/d-66-command-mode-without-a-rewrite.md`
- `M` `docs/adr/readme.md`
- `M` `docs/guides/design/cleanup-prompt.md`
- `M` `docs/guides/design/floating-ui.md`
- `M` `docs/guides/design/selection-context.md`
- `M` `docs/guides/implementation-guide.md`
- `M` `docs/guides/manual-check.md`
- `A` `docs/superpowers/plans/2026-11-17-selection-b.md`
- `A` `docs/superpowers/reports/2026-11-17-selection-b.md`

띄운 것: 없음(실제 앱·개발 서버를 띄우지 않았다) / 끈 것: 없음

## 병합 뒤 실제 앱 확인 (2026-11-17)

main `ef15212` 빌드로 봤다. 받아쓰기는 `say -v Yuna` 를 스피커로 틀어 내장 마이크로 받았다. 「다시 쓰지 못함」은 닫힌 localhost 포트를 가리키는 시험 제공자로 만들었다.

- **통과:**
  - TextEdit 대체(접근성, `same=true`), 다른 앱을 거쳐 `Enter`(묻지 않고 원래 앱으로), `command_chain` 사용.
  - VS Code 대체(복사 키 재확인: `preview panel off screen` → 복사 → `same=true`, 클립보드 복원), VS Code `⌘Enter`.
  - 선택이 바뀜: TextEdit·VS Code 모두 `clipboard_only`.
  - 편집할 수 없는 곳: Terminal 출력(`editable: Some(false)`)에서 미리 알림, `Enter`·`⌘Enter` 모두 `clipboard_only`.
  - 패널 조작: R·1·Space 길게 막힘, 녹음 키·`edit_selection` 거절 알림.
  - 시작하지 않음: 선택 없음, VS Code 빈 선택, 4,500자, `llm.enabled: false`.
  - 다시 쓰지 못함: 알약 알림, 선택·클립보드 그대로, `failed`·`fallback_unavailable`.
  - 기록·`replay`·로그에 내용 없음, 회귀(일반·맥락 방식).
- **알려진 한계 재현:** L1. 같은 낱말 둘 중 다른 쪽을 고르고 `Enter` 하면 고른 쪽이 바뀐다. L6. 「바꾼 점도 알려 줘」처럼 설명을 청하면 끝에 설명문이 붙고 검사에 걸리지 않는다.
- **보지 못함:** hold 모드의 `abort_command`, 제외 앱·비밀번호 칸으로 시작하지 않음.
- **덤:**
  - 처음 TextEdit 3회는 붙여넣기 키가 어디에도 닿지 않아 `insert_unconfirmed` 였다. 다른 앱을 거쳐 TextEdit 을 다시 앞으로 가져온 뒤로는 끝까지 정상이었다. 앞 확인(멈춘 회차)에서 남은 키 포커스 상태로 추정하며 원인은 밝히지 못했다.
  - 알약의 「고칠 선택 N자」 옆 프로필 이름이 잘린다. `max_chars` 초과 알림도 화면 오른쪽에서 잘렸다.
- **D-65:** 맥락 방식 5회 모두 말소리 앞 가짜 첫 조각이 생기지 않아(`vocabulary_echo_chunks=0`) 지우기 동작은 실제 앱에서 보지 못했다.
