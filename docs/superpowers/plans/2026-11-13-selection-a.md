# 선택 텍스트 A(맥락 방식) 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `record`·프로필 전용 단축키로 시작한 발화가 대상 앱의 선택 텍스트를 맥락으로 쓰고, 그 선택을 덮어쓰지 않게 한다(D-20 맥락 방식).

**Architecture:** 정책(제외 판정·길이 줄이기·용어 뽑기·기록 열)은 core `selection` 모듈의 순수 함수, OS 일(접근성 읽기·복사 키 대체·선택 해제)은 platform `selection` 모듈, 흐름(언제 읽고 무엇을 고르는지, `Backspace`, 알약)은 데스크톱 앱 `dictation` 이 맡는다. 명령 방식(B)은 core·platform 부품을 그대로 부른다.

**Tech Stack:** Rust(core·platform·store·desktop Tauri), TypeScript(알약 UI), macOS AX API.

**Spec:** `docs/guides/design/selection-context.md`, `docs/adr/d-20-selection-context.md`, 브리프(코디네이터 판정: A 는 맥락 방식만)

## Global Constraints

- 선택 텍스트·클립보드 내용은 `Sensitive<String>` 으로 다루고 어떤 로그에도 남기지 않는다(규칙 3).
- 맥락으로 쓴 선택 텍스트는 덮어쓰지 않는다(규칙 8).
- `context.max_chars` 기본 4000. 맥락 방식은 넘으면 가운데를 줄인다.
- 출력 검사 새 항목: 결과에 선택 텍스트의 20자 이상 구절이 그대로 있고 그 구절이 받아쓴 입력에 없으면 `InvalidOutput`.
- 짧은 발화로 LLM 을 건너뛰면 선택 텍스트를 쓰지 않는다.
- STT 용어는 체인이 받지 않는 제공자(Whisper, D-39)에 넘기지 않는다(체인이 이미 버림).
- `paste::macos` 시험을 빼지 않는다(D-58). 실제 앱을 띄우지 않는다.

## Review Focus

1. 선택 없이 녹음(빈 선택) → 지금과 똑같이 받아쓰기(`mode = dictate`, 미리보기 강제 없음). 시험: `no_selection_keeps_plain_dictation`.
2. 복사 키 대체가 녹음 단축키를 뗀 뒤 도착 → 처리가 결과를 기다려 쓴다(최대 1초). 시험: `a_copy_fallback_that_lands_after_release_is_still_used`.
3. `Backspace` 를 복사 결과가 오기 전에 누름 → 늦게 온 결과를 버린다. 시험: `backspace_before_the_copy_lands_drops_the_late_selection`.
4. 미리보기 패널이 키를 가진 동안(녹음 없음) `Backspace` 가 등록되지 않는다. 시험: `drop_selection_is_registered_only_while_recording_with_a_selection`.
5. `history.store_context: false` 에서 기록에 본문이 남지 않는다(길이·해시만). 시험: `store_context_false_keeps_only_length_and_hash`.

---

### Task 1: core `selection` 정책

**Files:** Create `crates/core/src/selection.rs`(+ `selection/tests.rs`), Modify `crates/core/src/lib.rs`

**Produces:**
- `pub fn excluded(app_id: Option<&str>, platform: Platform, global: &AppSet, profile: &AppSet) -> bool` — macOS 는 `macos_bundle` 과 같음, Windows 는 `windows_exe` 와 대소문자 무시.
- `pub struct SelectionContext { text: Sensitive<String>, source: SelectionSource, editable: Option<bool>, read_chars: usize, truncated: bool }` + `SelectionContext::new(text, source, editable, max_chars) -> Option<Self>`(공백뿐이면 `None`, 넘으면 가운데 줄임).
- `pub fn truncate_middle(text: &str, max_chars: usize) -> (String, bool)` — 표시 `"\n…\n"` 포함 `max_chars` 이하, 앞쪽을 반올림해 더 남김.
- `pub fn exceeds(text: &str, max_chars: usize) -> bool`(B 용).
- `pub fn context_terms(text: &str) -> Vec<String>` — 라틴 문자 낱말(`[A-Za-z][A-Za-z0-9._+#-]*`, 끝의 `.`/`-` 제거), 2자 이상, 흔한 영어 기능어 제외, 대소문자 무시 중복 제거, 처음 나온 순서, 최대 20개.
- `pub struct SelectionRecord { text: Option<Sensitive<String>>, len: i64, hash: String, source, editable }` + `SelectionContext::record(store_context: bool) -> SelectionRecord`. 해시는 `sha256:<hex>`.

Tests: 제외(전역·프로필·Windows 대소문자·앱 모름), 길이(경계 = 통과, 넘으면 앞뒤 보존·길이 이하), 용어(영어·고유명사·중복·상한·한글만이면 빈 목록), 기록(`store_context` 참/거짓).

### Task 2: 정리 프롬프트 맥락 + 베낀 구절 검사

**Files:** Modify `crates/core/src/cleaner.rs`, `cleaner/prompt.rs`, `cleaner/guard.rs`, `cleaner/tests.rs`

- `Cleaner::with_selected_text(self, text: Option<Sensitive<String>>) -> Self`.
- 요청: 선택 텍스트가 있으면 user 메시지를 `<SELECTED_TEXT>…</SELECTED_TEXT>\n\n<CONTEXT_RULES>…</CONTEXT_RULES>\n\n<TRANSCRIPT>…</TRANSCRIPT>` 로. system 에 넣지 않는다 — 프롬프트 버전(해시, `prompt_version` 행)이 발화마다 바뀌고 선택 텍스트가 프롬프트 표에 남는다. `</SELECTED_TEXT` 는 이스케이프.
- 검사: `GuardFailure::CopiedSelection`, 보고서 `copied_chars: Option<usize>`(`#[serde(default)]`). 공백 묶음을 한 칸으로 맞춘 뒤 20자 창 비교. 정리(cleaning)에서 남은 `<SELECTED_TEXT>`·`<CONTEXT_RULES>` 블록은 지우지 않는다(지우면 답을 숨긴다).
- Tests: `request_puts_selected_text_before_the_transcript`, `selected_text_closing_tag_is_escaped`, `system_prompt_is_the_same_with_or_without_context`, `copying_twenty_chars_from_the_selection_is_rejected`, `nineteen_chars_pass`, `a_phrase_also_in_the_transcript_passes`, `no_selection_no_copy_check`.

### Task 3: STT 맥락 용어, 트레이스 기록, 플레이그라운드

**Files:** Modify `crates/core/src/transcriber.rs`(`SttSettings.context_terms: ContextTerms`), `trace.rs`, `playground/experiment.rs`, `apps/cli/src/playground.rs`, `crates/mcp/src/redact.rs`

- `ContextTerms`(공유 `Arc<Mutex<Vec<String>>>`, `set`·`clear`·`snapshot`, `Debug` 는 개수). 조각마다 `vocabulary = context_terms ++ 사전 용어`(중복 제거, 앞쪽).
- `Trace.selection: Option<SelectionRecord>` → `to_new_utterance` 가 다섯 열을 채운다. `stt_params_json.context_terms`(개수).
- 다시 돌리기: 트레이스가 `dictate_with_context` 면 저장된 `selected_text` 로 `Cleaner::with_selected_text`, 없으면 맥락 없이 돌고 `RunResult.context = "not_stored"`(있으면 `"selected_text"`). CLI 사람용 출력에 한 줄, MCP 허용 목록에 `results[].context`.

### Task 4: platform `selection`

**Files:** Create `crates/platform/src/selection/{mod,macos,windows}.rs`, Modify `ax.rs`, `paste/{mod,macos,windows,chord}.rs`, `insert.rs`, `lib.rs`

- `pub enum SelectionRead { Read { text: String(Debug 가림), editable: Option<bool> }, Nothing, Unsupported, Refused(RefusedReason) }`, `RefusedReason { SecureField, SecureInput }`.
- `pub fn read_selection() -> SelectionRead`(macOS: Secure Input → 앞 앱 → `AXFocusedUIElement` → 역할·하위 역할 `AXSecureTextField` → `AXSelectedText`. 편집 가능 = `AXSelectedTextRange`·`AXValue` 둘 다 설정 가능. 포커스 요소를 못 읽으면 `Unsupported`, 글자가 아닌 역할(목록·표 등)이면 `Nothing`). 판정은 순수 함수 `classify(...)` 로 빼서 시험.
- `Paster::copy_selection(&self) -> Result<Option<String>, PasteError>`: 붙여넣기 거래 문(gate)을 쥔 채 메인 스레드에서 저장(모든 형식)·복사 키, 바뀐 횟수(changeCount)를 최대 300ms 본다. 바뀌었으면 글자를 읽고, 그 횟수가 그대로면 원래 클립보드로 돌린다. 안 바뀌면 `None`.
- `PasteOptions.keep_selection: bool` — 붙여넣기 키 직전(`send_chord` 안, `before_chord` 뒤) `collapse_selection`: AX 로 범위를 읽어 길이가 있으면 (끝, 0) 으로, 설정 실패·범위 못 읽음이면 오른쪽 화살표.
- Windows: 읽기는 `Unsupported`, 복사 키 대체는 하지 않음(`Ok(None)` — 터미널의 Ctrl+C 는 인터럽트), 선택 해제는 오른쪽 화살표.

### Task 5: 단축키 `Backspace`

**Files:** Modify `crates/config/src/hotkey.rs`(`HotkeyAction::DropSelection`, `DROP_SELECTION_KEYS = "backspace"`, `only_while_busy`), `crates/platform/src/hotkey/router.rs`(`HotkeyBusy::Selection`: `All` + `Backspace`; `All` 은 `cancel`·`Tab` 만), `secure_input.rs` 시험, `apps/desktop/src-tauri/src/shell/hotkeys.rs`(`with_fixed_keys` 가 `Tab` 과 `Backspace` 를 더함, 이름 `drop_selection`).

### Task 6: 받아쓰기 흐름

**Files:** Modify `apps/desktop/src-tauri/src/dictation/mod.rs`, `dictation/preview.rs`, `events.rs`, `shell/ports.rs`, `history.rs`, `dictation/tests.rs`

- `Output` 에 기본 메서드 `read_selection() -> SelectionRead`(기본 `Nothing`), `copy_selection() -> Option<Sensitive<String>>`(기본 `None`).
- 녹음 시작: 프로필(없으면 기본값) `context.selected_text` 이고 제외 앱이 아니면 읽는다. `Unsupported` + `selection_fallback_copy` 면 블로킹 작업으로 복사 키 대체, 녹음은 먼저 시작.
- `Job.selection: Arc<SelectionSlot>`(대기 중·결과·뺌). 처리 시작 때 대기 중이면 최대 1초 기다린다.
- `Backspace` → 녹음 중인 발화의 선택을 빼고(용어도 비움) 알약을 다시 보낸다. `busy_level` 은 녹음 중이고 선택이 들어 있으면 `Selection`.
- 처리: 선택이 있으면 `mode = dictate_with_context`, `Cleaner::with_selected_text`, 편집 가능(`Some(true)`)이면 `keep_selection`, 아니면 미리보기 강제. 미리보기 입력은 선택을 읽은 앱과 같은 앱이면 `keep_selection`. 다시 정리·다시 말하기도 같은 맥락.
- 알약 `PillState::Recording.selection: Option<PillSelection { chars: u32, shared_with: Option<String> }>` — `shared_with` 는 이 프로필 체인에 기기 밖으로 나가는 제공자가 있고 기록에 이 프로필의 맥락 발화(LLM 제공자 있음)가 없을 때 그 제공자 이름(처음 한 번 알림).

### Task 7: 알약 UI, 바인딩, 문서

**Files:** `apps/desktop/ui/src/pill/{view.ts,view.test.ts,Pill.tsx}`, `bindings.ts`(export_bindings), `docs/guides/manual-check.md`, 설계 문서 고칠 곳(`selection-context.md` 의 자리 문장, `cleanup-prompt.md` 출력 검사 5번), 판단 기록.
