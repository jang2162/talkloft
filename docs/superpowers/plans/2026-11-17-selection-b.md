# 선택 텍스트 B: 명령 방식 구현 계획

> 실행: 이 세션에서 직접 한다(브리프: 서브에이전트 금지). 단계는 체크박스로 따라간다.

**목표:** `hotkeys.edit_selection` 으로 시작하는 명령 방식(D-20)을 만든다. 말은 지시이고, 선택 텍스트를 지시대로 다시 써서 미리보기에서 확인한 뒤 선택 영역을 대체한다.

**구조:** core 의 `Cleaner` 에 명령 방식 정리기(`Cleaner::command`)와 명령용 출력 검사를 더하고, 체인 이름 폴백은 config 의 순수 함수 하나로 앱·runtime·플레이그라운드가 같이 쓴다. 앱 흐름은 A 의 선택 읽기 부품을 그대로 쓰고, 명령 방식만의 판정(시작 거절, 대체 직전 확인)은 앱 `dictation/command.rs` 에 모은다. 패널은 `PreviewView.command` 로 원래 선택을 나란히 보이고 무의미한 조작을 막는다.

**기술:** Rust(core·config·runtime·앱 Tauri), TypeScript(React 패널), specta 바인딩.

**설계:** `docs/guides/design/selection-context.md` 「명령 방식」·「표시와 제어」·「설정」·「기록」, D-20, D-62~D-65, `floating-ui.md`, `cleanup-prompt.md`, `text-insertion.md`, A 판단 기록.

## 전역 제약

- 선택 텍스트·지시·클립보드는 `Sensitive<String>`, 로그에는 글자 수·판정만(규칙 3).
- 명령 프롬프트 문구는 설계 그대로: `Rewrite the text inside <SELECTED_TEXT> according to the spoken instruction inside <INSTRUCTION>.` / `Return only the rewritten text.`
- 지시는 짧아도 LLM 을 건너뛰지 않는다. 명령 검사는 빈 결과와 설명문만 거른다(길이 비율·용어 보존·베낀 구절 없음).
- 체인: 프로필 `command_chain` → 프로필 `chain` → `llm.chain`.
- `context.max_chars` 초과면 시작하지 않고 알린다. 기록 `mode = command`.
- `paste::macos` 시험을 빼지 않는다(D-58). `--all-features` 를 쓰지 않는다.

## 코디네이터 승인된 판단(2026-11-17)

- 대체 직전 확인: 접근성 경로는 다시 읽어 같은 pid·같은 글자, 복사 키 경로는 `copy_selection` 으로 다시 복사해 같은 글자. 다르면 클립보드에만 + 알림.
- 녹음 중 `Backspace` 는 명령 녹음에 등록하지 않는다.
- 패널: R·다시 말하기(Space·녹음 키)·1~9 는 막고 E·⌘E·Delete·↑↓·Enter·⌘Enter·Esc 는 둔다. 다른 앱으로 갔으면 묻지 않고 원래 앱으로.
- 대체에는 프로필 `press_enter`·`on_focus_change: paste` 를 쓰지 않는다(`⌘Enter` 만).
- 선택 없음·제외 앱·비밀번호 칸·초과는 녹음을 기록 없이 버리고 알린다(D-66 에 적는다).
- `context.selected_text: false` 는 명령 방식을 막지 않는다.
- replay: 선택을 저장하지 않은 `command` 트레이스는 부르지 않고 건너뛴다.

## 열린 것(코디네이터가 사용자에게 물음)

- Q1 체인이 모두 실패했을 때: 실패 경로를 `command::on_chain_failure` 한 함수에 모은다. 지금은 추천 (가)(패널 없음, 알림, `failed`)로 두고 답에 따라 갈래를 바꾼다.
- Q2 `llm.enabled: false`: 판정 자리 `command::llm_allowed(profile)` 하나. 지금은 추천 (가)(늘 허용).

## 검토 초점

1. 녹음을 시작한 뒤 복사 키 결과가 「선택 없음」으로 오면 녹음이 남지 않고 알림만 뜬다(기록 행 없음).
2. 패널에서 넣기 전에 사용자가 선택을 바꿨으면 대체하지 않고 클립보드에만 남긴다(대상 앱의 글자가 바뀌면 실패).
3. LLM 이 「다음은 수정된 텍스트입니다:」를 앞에 붙이면 다음 제공자로 넘어간다. 선택 텍스트 자체가 그런 줄로 시작하면 거르지 않는다.
4. 명령 패널이 열린 동안 녹음 키·`edit_selection` 은 다시 말하기·새 명령이 되지 않는다.
5. replay 가 `command` 트레이스를 정리 프롬프트로 돌리지 않는다(명령 프롬프트·`command_chain`).

---

### 작업 1: 체인 이름 폴백 (config·runtime)

**파일:** `crates/config/src/profiles.rs`, `crates/runtime/src/assembly.rs`, `crates/runtime/src/tests.rs`

- 만든다: `pub fn command_chain<'a>(profile: Option<&'a Profile>, default: &'a [String]) -> &'a [String]` (config, `profiles.rs`, 루트 재수출 `talkloft_config::command_chain`).
- 만든다: `Assembly::profile_command_chain(&self, profile: Option<&Profile>) -> Result<LlmChain, AssemblyError>`.
- 시험: config `command_chain_falls_back_to_the_chain_then_llm_chain`(세 경우), runtime `profile_command_chain_uses_command_chain_then_chain`.

### 작업 2: 명령 정리기와 명령 출력 검사 (core)

**파일:** `crates/core/src/cleaner.rs`, `cleaner/prompt.rs`, `cleaner/guard.rs`, `cleaner/tests.rs`

- `GuardFailure::Explanation`(`"explanation"`), `GuardReport.length_range: Option<RatioRange>`(`#[serde(default, skip_serializing_if = "Option::is_none")]`, 정리 방식은 늘 `Some`).
- `pub const COMMAND_PROMPT_VERSION: &str = "d20.1"`; `AssembledPrompt::command()`(system = `<TASK>…</TASK>`), `AssembledPrompt::base_version() -> &'static str`.
- `Cleaner::command(selected_text: Sensitive<String>) -> Self`, `Cleaner::is_command()`. `skip_reason` → 늘 `None`. `request` → user `<INSTRUCTION>{지시}</INSTRUCTION>\n<SELECTED_TEXT>\n{선택}\n</SELECTED_TEXT>`(닫는 태그 이스케이프), `max_output_tokens = estimate(지시+선택)*2+64`. `check` → `guard::check_command`.
- 설명문: 정리(사고 블록·태그·펜스·따옴표·라벨) 뒤 첫 줄이 설명문 꼴이고 그 뒤에 글이 더 있거나 첫 줄만 있으면 `Explanation`. 선택 텍스트 첫 줄도 같은 꼴이면 거르지 않는다.
- 시험: `command_request_puts_the_instruction_and_selection_in_the_user_message`, `command_system_is_the_design_task`, `a_short_instruction_is_not_skipped`, `command_check_rejects_empty_and_explanations`, `command_check_keeps_long_and_short_rewrites`(길이 비율 없음), `an_explanation_line_in_the_selection_is_not_rejected`, `command_prompt_version_is_its_own`.

### 작업 3: 기록·replay (core playground, store)

**파일:** `crates/core/src/playground/experiment.rs`, `variant.rs`, `playground/tests.rs`, `crates/store/src/store.rs`

- `ReplayContext::of` 가 `Command` 도 본다. `command` 트레이스: 저장된 선택이 있으면 `Cleaner::command`, 체인은 `command_chain(...)`; 없으면 `Plan::Skip("no_selection")`·`NotStored`.
- 변형 `llm` 은 `command_chain` 도 바꾼다.
- store `has_context_utterance` 가 `mode IN ('dictate_with_context','command')` 를 본다(첫 공유 알림).
- 시험: `replay_runs_a_command_trace_with_the_command_chain_and_prompt`, `replay_skips_a_command_trace_without_the_stored_selection`, store `command_utterances_count_as_shared`.

### 작업 4: 앱 흐름 (dictation)

**파일:** `apps/desktop/src-tauri/src/dictation/{mod.rs,command.rs,selection.rs,preview.rs,tests.rs}`, `events.rs`, `shell/ports.rs`

- `Job.command: bool`. `handle(EditSelection, Start)` → `start_command()`. 패널이 열려 있으면 거절(`PreviewOpen`).
- 시작: 녹음 → `selection::command_policy`(제외 앱만, `selected_text` 무시) → 접근성 읽기. `Nothing`·`Refused`·제외·초과·(복사 키 꺼짐+`Unsupported`)면 녹음을 기록 없이 버리고 `Notice::Command { reason }`. 복사 키면 결과가 와서 같은 판정.
- `busy_level`: 명령 녹음은 `All`(Backspace 없음).
- 처리: `mode = Command`, `selection` 기록, `Cleaner::command`, 체인 `LlmSource::command_chain`, 늘 미리보기. 체인 실패는 `command::on_chain_failure`.
- 넣기: 원래 앱으로(되살리기), `command::verify_selection`(접근성 다시 읽기 / 복사 키 다시 복사) → 같으면 `KeepSelection::Off`·`press_enter = ⌘Enter`·`on_focus_change = Clipboard` 로 붙이기, 다르면 클립보드에만 + `ClipboardReason::SelectionChanged`.
- 패널: `PreviewView.command: Option<PreviewCommand { selected_text }>`. 명령 패널에서 `Revert`·다시 정리·다시 말하기는 `PreviewError::NotInCommand`. 녹음 키는 거절 알림.
- 시험(앱 `dictation::tests` 명령 절): 체인 폴백, 대체 성공, 선택 바뀜 거절(접근성·복사 키), 다른 앱 → 원래 앱으로, 초과·선택 없음·제외로 시작 안 함(기록 없음), 복사 키 선택 없음 → 버림, `mode command` 기록, Backspace 미등록, 짧은 지시도 LLM, 패널 조작 거절, 녹음 키 거절, 체인 실패 갈래.

### 작업 5: 패널 UI 와 바인딩

**파일:** `apps/desktop/ui/src/preview/{view.ts,view.test.ts,Preview.tsx}`, `pill/view.ts`(알림 문구), `styles.css`, `bindings.ts`

- `panelKey(input, mode, busy, command)`: 명령이면 `revert`·`hold_space`·`reclean` 을 `null`. `keyHints(..., command)` 명령 문구. 패널 위쪽에 「원래 선택」·「새 텍스트」 두 칸.
- 알림 문구: 선택 없음·제외·비밀번호·초과·바뀜·다시 쓰지 못함.
- 시험: `command_panel_blocks_revert_respeak_and_reclean`, `command_hints`, 알림 문구.

### 작업 6: 문서·검증·구분력

- D-66(Q1 결과와 시작 거절의 기록 없음), selection-context.md·cleanup-prompt.md·floating-ui.md·manual-check.md·결정 로그.
- fmt·clippy·test·UI·바인딩, 구분력 표, 판단 기록 `2026-11-17-selection-b.md`, 커밋.
