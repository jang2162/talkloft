# 미리보기 에디터 2단계(에디터와 목적별 음성 수정) 구현 계획

> 실행: 작업마다 워커 하나가 이 워크트리에서 순서대로 한다. 단계는 체크박스로 따라간다.

**목표:** 미리보기 패널을 글 전체를 고치는 에디터로 바꾸고, 전체 내용 수정·선택영역 수정·다시 녹음을 말로 할 수 있게 한다.

**구조:** 에디터(CodeMirror 6)가 글·선택·되돌리기를 쥐고, 바뀔 때마다 Rust 에 알린다. Rust 는 마지막으로 받은 글을 쥐어 취소·종료 때 기록하고, 음성 수정을 받아쓰기·LLM 으로 처리해 「어디를 무엇으로 바꿀지」만 돌려준다. 글에 적용하는 것은 에디터다. 수정 요청과 글자 범위 계산은 `core` 의 순수 함수다.

**기술:** Rust(core·config·llm·앱 Tauri), TypeScript(React, `@codemirror/state`·`view`·`commands`), specta 바인딩, AppKit(objc2).

**설계:** [미리보기 에디터와 음성 수정](../specs/2026-12-20-preview-editor-design.md) 3절·4절·5절(자동 제외)·8절. 계획과 설계가 다르면 설계를 따르고 보고한다.

## 전역 제약

- 패널의 글, 선택, 말한 지시는 `Sensitive<String>` 으로 다루고 로그에 남기지 않는다. 이벤트에도 싣지 않고 명령 응답으로만 보낸다.
- 실패·취소하면 글을 바꾸지 않는다. 지시한 말은 어떤 실패에서도 글에 들어가지 않는다.
- 앱은 저장된 설정 값을 사용자 모르게 고쳐 쓰지 않는다(D-27). 업데이트 뒤 이미 저장된 설정을 읽지 못하는 일이 없어야 한다.
- 음성 수정은 발화 행을 만들지 않고 `retry_last` 의 녹음도 바꾸지 않는다(D-61).
- 오디오를 디스크에 쓰지 않는다. `talkloft-core` 는 OS·UI·네트워크를 모른다.
- core 의 `PreviewDraft` 와 옛 `edit_ops_json` 형식은 Android 가 쓰므로 남긴다.
- 웹뷰의 CSP `default-src 'self'` 를 `unsafe-inline` 으로 풀지 않는다.
- 화면 문구는 한국어·영어 사전에 함께 넣는다. `bindings.ts` 는 `cargo run -p talkloft-app --example export_bindings` 로 다시 만든다.
- cargo 는 `--all-features` 없이, Node 는 `pnpm` 으로 돌린다.
- 실제 앱을 띄우거나 마이크·화면·에뮬레이터를 쓰지 않는다. 사용자의 API 키로 요청하지 않는다.

작업마다 커밋 전에 돌리는 것(아래에서 「공통 검증」):

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --no-fail-fast
pnpm --filter talkloft-ui typecheck && pnpm --filter talkloft-ui lint && pnpm --filter talkloft-ui test
```

통과만 적지 않고 실행된 시험 수를 함께 보고한다. `#[cfg(windows)]` 코드를 고치면 Windows 대상 clippy 도 돌린다(방법: `.superpowers/handoff/release-0.2.0-winfix-report.md`).

## 검토 초점

1. 한글을 조합하는 중에 녹음 키나 `⌘K` 를 누르면 조합하던 글자가 사라지거나 두 번 들어가지 않는다(작업 3·5).
2. 이모지나 여러 줄을 선택해 고쳐도 앞뒤 글자가 깨지지 않는다. 화면의 위치는 UTF-16 이고 Rust 는 UTF-8 이다(작업 4).
3. 음성 수정을 처리하는 동안 패널을 닫거나 앱을 끄면, 시작 전 글이 기록되고 늦게 온 결과는 버려진다(작업 5·6).
4. LLM 이 선택한 부분만이 아니라 전체 글을 돌려줘도 선택 밖의 글은 그대로다(작업 6).
5. 패널이 열리기를 기다리는 동안 새 녹음을 거듭해도 앞 글이 사라지지 않고 차례로 열린다(작업 2).

---

### 작업 1: Claude 정리가 추론 때문에 잘리는 것을 고친다

설계 「먼저 확인할 것」의 답이다. 이 작업만 따로 병합할 수 있다.

**원인(확인함):** Claude Haiku 5.5 는 요청에 `thinking` 이 없으면 추론을 켜고, 추론 토큰도 `max_tokens` 에 든다. 앱의 상한은 답 길이만 보고 「입력 추정의 2배 + 64」로 잡는다. 기록에서 성공한 정리는 출력 토큰이 글자 수와 비슷한데(76자에 77토큰), `truncated` 넷은 51~80자에 상한 214~298토큰을 다 썼다. 넷 중 하나는 `effort: low` 였으므로 effort 만으로는 막지 못한다. 잘리기까지 1.6~1.8초가 걸렸으므로 상한만 올리면 2초 시간 제한에 걸린다.

**파일:**
- Modify: `crates/llm/src/sampling.rs`, `crates/llm/src/anthropic.rs`
- Create: `docs/adr/d-95-anthropic-thinking-off.md` (번호는 쓰기 직전에 main 과 열린 브랜치에서 다시 확인한다)
- Modify: `docs/adr/readme.md`, `docs/adr/d-29-llm-params-guard.md`(상태 줄만), `docs/guides/design/providers.md`, `docs/guides/design/cleanup-prompt.md`, `CHANGELOG.md`
- Test: `crates/llm/src/sampling.rs`, `crates/llm/tests/`

**인터페이스:**
- 만드는 것: `pub(crate) fn anthropic_thinking_off(model: &str, effort: Option<&str>) -> bool`. 모델 이름은 `anthropic_accepts_temperature` 와 같은 방식으로 맞춘다. `claude-haiku-5-5` 이고 effort 가 없거나 `low`·`medium`·`high` 면 `true`, `xhigh`·`max` 면 `false`(API 가 400 을 낸다). 다른 모델은 `false`.
- `Params` 에 `thinking: Option<Thinking>`(`{"type":"disabled"}`). `anthropic_thinking_off` 일 때만 싣고 `llm_params_json` 에도 남는다.
- `const THINKING_HEADROOM: u32 = 1024`. 추론을 끄지 않았고 `temperature` 를 받지 않는 모델(추론이 켜질 수 있는 새 모델)이면 `max_tokens` 에 더한다.

- [ ] **1단계: 실패하는 시험을 쓴다.** `haiku_5_5_turns_thinking_off`(본문에 `thinking.type == "disabled"`, `max_tokens` 는 요청값 그대로), `haiku_5_5_at_xhigh_keeps_thinking_and_gets_headroom`(`thinking` 없음, 요청값 + 1024), `opus_5_5_gets_headroom_only`, `haiku_4_5_body_is_unchanged`, `request_params_match_the_body`.
- [ ] **2단계:** `cargo test -p talkloft-llm --no-fail-fast` 로 새 시험이 실패하는 것을 본다.
- [ ] **3단계: 구현한다.** `anthropic.rs` 의 「`thinking` 은 보내지 않는다」 주석을 새 동작과 까닭으로 바꾼다.
- [ ] **4단계: 결정 문서를 쓴다.** D-29 의 「`thinking` 을 보내지 않는다」를 보완한다. 위 원인의 수치(글 내용 없이), 상한만 올리는 안과 effort 로 줄이는 안을 뺀 까닭을 적는다.
- [ ] **5단계:** 공통 검증을 돌리고 커밋한다. `git commit -m "Turn off Claude Haiku 5.5 thinking so short cleanups are not cut off"`

---

### 작업 2: 알약과 패널을 같은 자리에 띄우고, 녹음 중에는 패널을 미룬다

**파일:**
- Create: `apps/desktop/src-tauri/src/shell/anchor.rs`
- Modify: `apps/desktop/src-tauri/src/shell/{mod,pill,preview_panel,ports}.rs`, `apps/desktop/src-tauri/src/dictation/mod.rs`, `apps/desktop/src-tauri/src/events.rs`, `apps/desktop/ui/src/pill/{Pill.tsx,view.ts}`, 두 언어의 알약 문구
- Test: `shell/anchor.rs`, `dictation/tests.rs`, `pill/view.test.ts`

**인터페이스:**
- `anchor.rs`(순수 계산):
  - `enum Anchor { Caret { caret: Caret, screen: Screen }, BottomCenter { screen: Screen } }`
  - `fn place(anchor: &Anchor, screens: &[Screen], width: f64, height: f64) -> Option<(f64, f64)>`. 커서 기준은 `place_near_caret` 을 쓴다. 아래쪽 가운데 기준은 가로 가운데와 **아래 끝**을 알약과 맞춘다(`BOTTOM_MARGIN` 72). 화면 밖으로 나가지 않게 줄인다. 기준 화면이 `screens` 에 없으면 `None` 이고, 부르는 쪽이 지금의 대체 위치 규칙을 쓴다.
  - `struct Anchors`: 발화 ID → `Anchor`. `remember(id, anchor)`, `take(id) -> Option<Anchor>`. 16개를 넘으면 오래된 것부터 버린다.
- 알약은 녹음 상태로 자리를 정할 때 `Anchors::remember` 를 부른다. 패널은 `take` 한 기준으로 자리를 정하고 커서와 마우스 화면을 다시 읽지 않는다. 기준이 없으면(`retry_last`) 지금 활성 화면의 `BottomCenter` 다.
- `PillState::Recording` 에 `preview_waiting: bool`. 참이면 알약에 「앞 글이 확인을 기다려요」를 보인다.
- `run_preview` 는 `panel_gate` 를 얻은 뒤 진행 중인 녹음이 있으면 끝날 때까지 기다린다. 기다림은 `State` 의 녹음 자리를 비우는 모든 길(끝냄·취소·시작 실패)에서 풀린다. 기다린 시간은 `latency_ms` 에서 뺀다. 기다리는 중에 취소하면 지금처럼 `Previewed::Cancelled` 다.

- [ ] **1단계: 자리 계산 시험을 쓴다.** `bottom_anchor_lines_up_bottom_edge_and_center`(440×60 알약과 560×360 패널의 아래 끝과 가운데가 같다), `caret_anchor_goes_above_when_it_does_not_fit_below`, `tall_panel_is_clamped_to_a_small_screen`, `anchor_on_a_removed_screen_is_none`, `second_monitor_offsets_are_kept`, `old_anchors_are_dropped_first`.
- [ ] **2단계: 미루기 시험을 쓴다.** `panel_waits_for_the_running_recording`, `waiting_panels_open_in_order`(녹음 셋을 잇달아 해도 셋 다 차례로 열린다), `cancelled_recording_releases_the_waiting_panel`, `cancel_while_waiting_keeps_the_result_in_history`, `waiting_time_is_not_in_latency`, `pill_says_a_text_is_waiting`.
- [ ] **3단계:** 두 묶음이 실패하는 것을 보고 구현한다.
- [ ] **4단계:** 공통 검증을 돌리고 커밋한다. `git commit -m "Open the preview panel where the pill was and wait for the recording"`

이 작업 뒤 작업 5 전까지는 다시 말하기의 알약이 패널을 덮는다. 그래서 작업 5 전에는 병합하지 않는다.

---

### 작업 3: 에디터 부품

패널에 끼우기 전에 부품만 만들고, 앱과 같은 엔진(WebKit)과 CSP 에서 확인한다.

**파일:**
- Create: `apps/desktop/ui/src/preview/editor/{TextEditor.tsx,state.ts,state.test.ts}`
- Create: `apps/desktop/ui/webkit-check/`(확인용 페이지와 스크립트. 앱 빌드에 들어가지 않는다)
- Modify: `apps/desktop/ui/package.json`, `pnpm-lock.yaml`, `apps/desktop/ui/src/styles.css`, `notices/npm-licenses.txt`(생성물이면 생성기로 다시 만든다), 필요하면 `THIRD_PARTY_NOTICES.md`

**인터페이스:** (`state.ts` 는 DOM 없이 `EditorState` 만으로 시험한다)

```ts
export type Range = { from: number; to: number }; // UTF-16, from <= to
export type EditKind = "edit" | "edit_all" | "edit_selection" | "respeak" | "append" | "reclean";
/** 글과 함께 되돌아가는 것. result 는 Rust 가 쥔 정리 결과의 번호다. */
export type Meta = { result: number; ops: Exclude<EditKind, "reclean">[] };
export function createState(doc: string, readOnlyLabel: string): EditorState;
export function metaOf(state: EditorState): Meta;
/** 앱이 넣은 변경 하나. 되돌리기 한 번에 통째로 돌아간다. */
export function applyResult(state: EditorState, change: Range & { insert: string }, kind: EditKind, result: number): TransactionSpec;
export function setLocked(locked: boolean): TransactionSpec; // 읽기만. 선택 표시는 남는다
export function highlighted(state: EditorState): Range | null; // 바뀐 부분 표시
```

```tsx
export type TextEditorHandle = {
  view(): EditorView;
  focus(): void;
  /** 선택한 글의 화면 좌표. 보이지 않으면 null. */
  selectionRect(): DOMRect | null;
};
export function TextEditor(props: {
  initial: string;
  onChange(text: string, selection: Range & { head: number }, meta: Meta): void;
  onSelectionDone(range: Range | null): void; // 드래그하는 동안에는 부르지 않는다
  ref: Ref<TextEditorHandle>;
}): ReactNode;
```

정한 것:

- `Meta` 는 `StateField` 이고 `invertedEffects` 로 되돌리기에 함께 싣는다. 앱이 넣는 변경에는 `isolateHistory.of("full")` 을 단다.
- 직접 입력은 마지막 조작이 `edit` 가 아닐 때만 `edit` 를 더한다. `reclean` 은 `ops` 를 비우고 `result` 를 바꾼다.
- 처음 글은 되돌리기 기록에 넣지 않는다. 줄바꿈은 `\n` 으로 통일한다.
- 선택은 포커스가 없어도 보여야 하므로 `drawSelection` 을 쓴다.
- **CSP:** CodeMirror(`style-mod`)는 문서에 `<style>` 을 넣어 지금 CSP 에 막힌다. shadow root 안에서는 `adoptedStyleSheets` 를 쓴다. ① `EditorView.cspNonce` 에 Tauri 가 만드는 nonce 를 넘기는 방법, ② shadow root 안에 올리는 방법 차례로 시험해 처음 되는 것을 쓴다. 둘 다 안 되면 멈추고 보고한다.

- [ ] **1단계: `state.test.ts` 를 쓴다.** `typing_after_a_voice_edit_is_a_separate_undo_step`, `undo_of_a_voice_edit_restores_text_and_ops`, `undo_of_a_reclean_restores_the_result_number`, `redo_brings_both_back`, `repeated_typing_counts_once`, `locked_state_rejects_typing_but_accepts_applyResult`, `highlight_is_cleared_by_the_next_input`, `the_first_text_cannot_be_undone`.
- [ ] **2단계:** 실패를 보고 구현한다. 의존성은 `pnpm --filter talkloft-ui add @codemirror/state @codemirror/view @codemirror/commands` 로 넣고 다른 패키지처럼 버전을 고정한다.
- [ ] **3단계: WebKit 확인.** 빌드한 확인용 페이지를 앱과 같은 CSP 헤더로 띄우고 Playwright 의 WebKit(화면 없이)으로 본다. 포트는 5173 을 쓰지 않는다. 확인할 것: CSP 위반 0건, 에디터 스타일이 적용됨, 여러 줄·이모지 선택의 `selectionRect`, 포커스를 잃어도 선택이 보임, 조합 이벤트(`compositionstart`~`compositionend`) 중 `setLocked` 를 불러도 글자가 빠지거나 겹치지 않음. 띄운 서버와 브라우저는 보고 전에 끈다.
- [ ] **4단계:** 공통 검증을 돌리고 빌드 크기의 변화를 보고에 적는다. 커밋한다. `git commit -m "Add a plain text editor component for the preview panel"`

진짜 한글 입력기는 이 확인으로 볼 수 없다. 작업 7 뒤의 실제 앱 확인에서 본다.

---

### 작업 4: 수정 요청과 글자 범위 (core·config)

**파일:**
- Create: `crates/core/src/edit.rs`, `crates/core/src/edit/tests.rs`
- Modify: `crates/core/src/{lib,cleaner}.rs`, `crates/core/src/cleaner/{prompt,guard}.rs`, `crates/config/src/{config_file,validate,hotkey,load,diagnostic}.rs`, `crates/config/src/settings/export.rs`, `crates/config/defaults/config.yaml`, `crates/config/defaults/config.android.yaml`, `docs/guides/design/config.md`(예시 YAML 만. 시험이 기본값과 같은지 본다)
- Test: 위 크레이트의 시험

**인터페이스:**

```rust
/// 화면이 보낸 위치(UTF-16). 글자 중간을 가리키면 `None`.
pub struct Utf16Range { pub from: u32, pub to: u32 }
impl Utf16Range { pub fn to_bytes(self, text: &str) -> Option<std::ops::Range<usize>>; }

pub enum EditPurpose { All, Selection, Respeak, Append }
impl EditPurpose {
    pub fn is_instruction(self) -> bool;          // All, Selection
    pub fn as_str(self) -> &'static str;          // "edit_all" | "edit_selection" | "respeak" | "append"
}
/// 시작한 순간의 패널 글. `Debug` 는 글자 수만 낸다.
pub struct EditTarget { /* text: Sensitive<String>, selection: Utf16Range, head: u32 */ }
impl EditTarget {
    pub fn new(text: Sensitive<String>, selection: Utf16Range, head: u32) -> Option<Self>;
    /// 이 목적으로 바꿀 범위. 선택이 필요한데 없으면 `None`.
    pub fn range(&self, purpose: EditPurpose) -> Option<Utf16Range>;
    /// 새 내용(Respeak·Append)을 앞뒤와 띄어 넣을 글.
    pub fn spaced(&self, purpose: EditPurpose, content: &str) -> Sensitive<String>;
}
impl Cleaner { pub fn edit(target: EditTarget, purpose: EditPurpose) -> Self; } // 지시 둘만
```

- 설정: `llm.edit_timeout_ms`(기본 15000), `llm.edit_budget_ms`(기본 30000). 1 이상 120000 이하. 없으면 기본값이다.
- 단축키: `hotkeys.panel_edit_all`(`cmd+k`), `hotkeys.panel_edit_selection`(`cmd+j`), `hotkeys.panel_respeak`(`cmd+r`). Windows 는 `ctrl+…`, Android 는 없음. `ConfigSet::panel_hotkeys() -> PanelHotkeys` 가 실제로 쓸 키와, 쓰지 않는 키의 까닭을 낸다. 전역으로 등록하지 않는다. 자동 수정 전용 단축키는 3단계에서 더한다.

정한 것:

- 프롬프트는 전체 글, 선택 표시, 커서 표시, 지시를 태그로 나눠 싣고 글 안의 닫는 태그는 `wrap_command` 처럼 바꾼다. 선택영역 수정은 「선택한 부분을 대신할 글만」 답하게 한다. 두 목적의 프롬프트 판을 따로 둔다.
- `max_output_tokens`: 전체 수정은 `estimate_tokens(전체 + 지시) × 3 + 256`, 선택영역 수정은 `estimate_tokens(선택 + 지시) × 3 + 256`.
- 출력 검사는 `check_command` 를 쓴다. 선택영역 수정에서 답이 「선택 앞의 글 + 무엇 + 선택 뒤의 글」 꼴이고 앞뒤가 합쳐 20자 이상이면 가운데만 쓴다(모델이 전체를 돌려준 것). 태그를 그대로 베꼈으면 벗긴다.
- 띄어쓰기: 선택을 대신하는 둘(다시 녹음, 선택영역 수정)은 선택이 이웃과 맞닿은 모양을 지킨다. 넣을 글의 앞뒤 공백을 다듬은 뒤 선택 안에 있던 앞뒤 공백·줄바꿈을 되살리고, 이웃 글자와의 사이에 새 공백을 넣지 않는다(「▓테스트 코드▓도」의 조사, 「3.▓14▓」, 끝에 줄바꿈이 든 한 줄 선택). 커서에 추가와 공백만 선택한 때는 앞 글자와 넣을 글, 넣을 글과 뒤 글자 사이에 공백이 없고 둘 다 글자·숫자거나 앞이 문장 부호면 한 칸 넣는다. 줄 처음이나 끝, 뒤가 문장 부호·닫는 괄호면 넣지 않는다.
- 패널 단축키는 수정 키 없는 글자 키, 에디터 고정 키(`⌘` + `C V X A Z 1~9 Enter`, `⌘⇧Z`, `⌘⇧Enter`, `Esc`), 서로, 전역 단축키와 겹치면 새로 저장할 때 거부한다. 이미 저장된 사용자의 키와 새 기본값이 겹치면 사용자의 키가 이기고 경고만 낸다(1단계 `preview_once` 와 같은 방식).

- [ ] **1단계: 범위와 띄어쓰기 시험을 쓴다.** `utf16_positions_map_across_hangul_emoji_and_newlines`, `a_position_inside_a_surrogate_pair_is_rejected`, `selection_purposes_need_a_selection`, `append_goes_to_the_cursor`, `content_is_spaced_from_its_neighbours`(앞뒤가 글자, 문장 부호, 줄 처음, 빈 글인 표).
- [ ] **2단계: 요청과 검사 시험을 쓴다.** `the_whole_text_is_reference_only_for_a_selection_edit`, `closing_tags_in_the_text_are_escaped`, `a_whole_text_answer_is_cut_back_to_the_selection`, `an_explanation_fails`, `short_instructions_are_not_skipped`, `output_cap_allows_growth`, `debug_never_shows_the_text`.
- [ ] **3단계: 설정 시험을 쓴다.** `settings_without_the_new_keys_still_load`, `a_saved_global_cmd_k_wins_over_the_new_default`, `a_plain_letter_is_refused`, `editor_keys_are_refused`, `panel_keys_are_never_registered_globally`, `null_turns_a_panel_key_off`.
- [ ] **4단계:** 실패를 보고 구현한다. 공통 검증을 돌리고 커밋한다. `git commit -m "Add spoken edit requests and panel shortcut settings"`

---

### 작업 5: 패널을 에디터로 바꾼다

기존 기능(직접 고치기, 프로필 다시 정리, 다시 녹음, 입력, 취소, 명령 방식)을 새 에디터 위로 옮긴다. 지시로 고치는 둘은 작업 6이다.

**파일:**
- Modify: `apps/desktop/src-tauri/src/dictation/{mod,preview,command}.rs`, `apps/desktop/src-tauri/src/{commands,events,history}.rs`, `apps/desktop/ui/src/preview/{Preview.tsx,view.ts,view.test.ts}`, `styles.css`, 두 언어의 미리보기 문구, `bindings.ts`(생성)
- Test: `dictation/tests.rs`, `preview/view.test.ts`

**인터페이스:** (작업 3의 `TextEditor`, 작업 4의 `EditTarget`·`EditPurpose` 를 쓴다)

```rust
/// 에디터가 바뀔 때마다 보낸다. `revision` 은 패널마다 1부터 늘고, 작거나 같은 번호는 버린다.
pub struct PreviewSync { pub utterance_id: String, pub revision: u32, pub text: String,
    pub from: u32, pub to: u32, pub head: u32, pub result: u32, pub ops: Vec<EditOpKind> }
fn preview_sync(&self, sync: PreviewSync) -> Result<(), PreviewError>;
fn preview_submit(&self, sync: PreviewSync, enter: bool, target: Option<PreviewTarget>) -> Result<PreviewSubmit, PreviewError>;
fn preview_reclean(self: &Arc<Self>, number: u32) -> Result<PreviewView, PreviewError>;
fn preview_voice_start(self: &Arc<Self>, purpose: EditPurpose) -> Result<(), PreviewError>;
fn preview_voice_stop(self: &Arc<Self>);

pub struct PreviewView { /* utterance_id, header, summary, profiles, waiting, busy, note, command, text(처음 글), result, outcome */ }
/// 끝난 작업이 글에 할 일. 에디터가 한 번 적용한다.
pub struct PreviewOutcome { pub seq: u32, pub kind: EditKind, pub from: u32, pub to: u32,
    pub insert: String, pub result: u32, pub raw: bool } // raw: 정리만 실패해 사전 치환까지 한 말
pub enum PreviewBusy { Recleaning { .. }, Voice { purpose: EditPurpose, stage: VoiceStage } }
pub enum VoiceStage { Recording, Transcribing, Cleaning { loading_model: bool } }
```

정한 것:

- **글의 주인은 에디터다.** Rust 는 마지막 `PreviewSync` 를 쥐고 취소·전역 `cancel`·앱 종료 때 그것을 기록한다. `preview_sync` 는 한 번에 하나만 보내고 그 사이 것은 마지막 것으로 합친다.
- 시작한 순간 화면은 에디터를 잠그고 마지막 글을 한 번 더 보낸다. Rust 는 녹음하는 동안의 `preview_sync` 까지 받고, 녹음이 끝난 때의 글로 `EditTarget` 을 만든다. 처리 중에 온 것은 버린다. 조합 중이면 조합을 끝낸 뒤 잠근다.
- 정리 결과는 Rust 가 번호로 쌓는다(`Vec<CleanedInput>` 과 고른 프로필. 0번이 처음 결과). 입력·취소할 때 `sync.result` 의 것이 발화의 LLM 기록이 된다. 그래서 다시 정리를 되돌리면 프로필과 기록도 돌아간다. 없는 번호면 0번으로 다루지 않고 오류다.
- 다시 정리는 `from: 0, to: 글 끝` 을 바꾸는 `PreviewOutcome` 이고 `kind` 는 `Reclean` 이다.
- 패널이 열린 동안 녹음 단축키(프로필 전용 포함)는 선택이 있으면 `Respeak`, 없으면 `Append` 다. 명령 방식의 패널도 같다. 전역 `edit_selection` 은 작업 6 전까지 지금처럼 거절한다.
- 패널이 열린 동안 알약을 띄우지 않는다. 음량·경과 시간·단계·「완료」는 패널 안에 보인다. 선택이 있으면 선택 옆, 없으면 아래쪽이다.
- 키는 설계 4절 「키」의 표, `Esc` 는 같은 절의 차례를 따른다. 조합 끝 직후의 `Esc`(D-61)는 `CompositionTracker` 를 그대로 쓴다.
- 넣을 글이 비었거나 공백뿐이면 지금처럼 취소로 다룬다.
- `edit_ops_json` 은 `[{"op":"edit"},{"op":"respeak"}]` 꼴이다. `preview_edit_count` 는 `edit` 를 모두 합쳐 1, 나머지는 하나씩 센다. 글이 정리 결과와 같으면 수정 행을 쓰지 않는다.
- 명령 방식: 왼쪽에 원래 선택, 오른쪽에 에디터를 둔다. 프로필 칩은 없다. 고친 글은 `correction` 에 남긴다.
- 지울 것: `PreviewOp`, `PreviewSegment`, 화면의 조각·`Space` 길게·한 글자 키, `preview_respeak_*`. 다른 곳이 쓰지 않는지 확인하고 지운다.

- [ ] **1단계: Rust 시험을 쓴다.** `exit_records_the_last_synced_text`, `an_old_revision_is_ignored`, `undoing_a_reclean_submits_the_earlier_result_and_profile`, `respeak_returns_the_selected_range`, `record_key_without_a_selection_appends_at_the_cursor`, `failed_stt_returns_no_outcome`, `failed_cleanup_returns_the_heard_text_as_raw`, `closing_the_panel_drops_a_late_outcome`, `global_cancel_stops_only_the_voice_edit`, `no_pill_while_the_panel_is_open`, `retry_last_still_has_the_first_recording`, `command_panel_records_the_corrected_text`, `ops_are_in_order_and_hold_no_text`.
- [ ] **2단계: 화면 시험을 쓴다.** `enter_is_a_newline_and_cmd_enter_inserts`, `cmd_shift_enter_inserts_and_sends`, `letters_are_never_shortcuts`, `escape_closes_one_thing_at_a_time`(설계의 네 단계), `an_outcome_is_applied_once`, `an_outcome_for_another_revision_is_dropped`, `locking_waits_for_the_composition`.
- [ ] **3단계:** 실패를 보고 구현한다. 옛 조각 시험은 같은 보장을 새 모델로 옮기고, 사라진 동작의 시험만 지운다. 무엇을 옮기고 지웠는지 보고에 적는다.
- [ ] **4단계:** 기존 `content_log` 시험에 `preview_sync`·`PreviewOutcome` 을 더해 글이 로그에 없는 것을 본다.
- [ ] **5단계:** 공통 검증을 돌리고 커밋한다. `git commit -m "Replace the segment list with an editor in the preview panel"`

---

### 작업 6: 말로 시켜서 고치기

**파일:**
- Modify: `apps/desktop/src-tauri/src/dictation/{mod,preview}.rs`, `apps/desktop/src-tauri/src/{commands,settings_screen}.rs`, `crates/runtime` 의 체인 만들기, `apps/desktop/ui/src/preview/*`, `apps/desktop/ui/src/settings/{Preferences.tsx,prefsLogic.ts}`, `apps/desktop/ui/src/format.ts`, 두 언어의 문구, `bindings.ts`(생성)
- Create: `apps/desktop/ui/src/preview/SelectionBar.tsx`, `apps/desktop/ui/src/preview/place.ts`
- Test: `dictation/tests.rs`, `preview/*.test.ts`, `settings/*.test.ts`

**인터페이스:**
- `LlmSource::edit_chain(&self, assembly, profile) -> Result<LlmChain, _>`: `command_chain` 과 같은 제공자에 칸마다 `edit_timeout_ms`, 예산 `edit_budget_ms`. 예산은 받아쓰기가 끝난 때부터 잰다.
- `preview_voice_retry(self: &Arc<Self>, purpose: EditPurpose) -> Result<(), PreviewError>`: 마지막에 알아들은 말로 다시 실행한다. 알아들은 말은 다음 수정이나 패널을 닫을 때까지 메모리에만 둔다.
- `PreviewNote` 에 `NeedsSelection`, `NothingHeard`, `VoiceFailed { heard: String, purposes: Vec<EditPurpose> }`, `LlmOff`.
- `place.ts`: `placeBar(selection: DOMRect, panel: DOMRect, bar: {width; height}): {left; top; above: boolean} | null`.

정한 것:

- 기준 프로필은 원래 발화의 것이고, 다시 정리했으면 지금 글(`sync.result`)의 프로필이다.
- 지시 둘은 체인이 모두 실패하면 `VoiceFailed` 이고 결과가 없다. 다시 녹음·커서에 추가의 실패는 작업 5의 규칙이다.
- 선택 없이 선택이 필요한 목적을 시작하면 녹음하지 않고 `NeedsSelection` 을 보인다.
- 프로필이 `llm.enabled: false` 면 지시 둘의 단추를 끄고 까닭을 보인다. 요청도 보내지 않는다.
- 패널이 열린 동안 전역 `edit_selection` 은 선택영역 수정이다.
- 선택 옆의 단추는 「수정」과 「다시 녹음」 둘이고 설계 4절 「선택한 글 옆의 단추」를 따른다. 누를 때 에디터의 포커스를 빼앗지 않는다. 아래쪽에는 「전체 내용 수정」을 둔다. 「자동 수정」은 3단계까지 보이지 않는다.
- 성공하면 바뀐 부분을 표시하고 「선택영역 수정으로 적용 · 되돌리기」를 보인다.
- 설정의 단축키 탭에 「미리보기 패널」 묶음으로 세 줄을 둔다. 제거 단추와 겹침 표시는 1단계 것을 쓴다.
- 지시로 고친 발화의 수정 행은 `use_as_example: false` 이고, 나중에 예시 후보를 고르는 쪽이 `edit_ops_json` 으로 거를 수 있게 설계 문서에 적는다.
- 로그에는 목적, 결과 종류, 제공자, 걸린 시간만 남긴다.

- [ ] **1단계: Rust 시험을 쓴다.** `a_selection_edit_changes_only_the_selection`(답이 전체 글이어도), `a_failed_instruction_never_enters_the_text`(시간 초과·빈 답·설명문·키 없음마다), `edits_use_the_long_timeout_not_the_dictation_budget`, `the_edit_chain_follows_the_current_result_profile`, `llm_off_sends_nothing`, `retry_uses_the_same_words_without_recording`, `heard_words_are_dropped_when_the_panel_closes`, `escape_during_the_llm_call_keeps_the_text`, `edit_selection_key_edits_inside_the_panel`, `instruction_text_is_not_logged_or_stored`.
- [ ] **2단계: 화면 시험을 쓴다.** `the_bar_goes_below_then_above_and_stays_inside`, `the_bar_hides_when_the_selection_scrolls_away`, `typing_hides_the_bar`, `dragging_does_not_show_the_bar`, `same_key_stops_the_recording`, `panel_shortcuts_follow_the_settings`, `llm_off_disables_two_buttons_with_a_reason`, 설정 세 줄의 저장·제거·겹침.
- [ ] **3단계:** 실패를 보고 구현한다.
- [ ] **4단계: 화면 확인.** 빌드한 화면을 가짜 명령으로 띄워 Playwright WebKit 으로 밝은·어두운 화면, 한국어·영어, 긴 글, 작은 선택을 캡처한다. 글이 겹치거나 잘리지 않는지 보고 캡처 경로를 보고에 적는다.
- [ ] **5단계:** 공통 검증을 돌리고 커밋한다. `git commit -m "Edit the previewed text by voice"`

---

### 작업 7: 문서

**파일:** `docs/adr/d-92-preview-editor-voice-edits.md`(단계 표의 2단계 상태와 구현하며 정한 것), `docs/adr/readme.md`, D-92 가 「예정」으로 적은 앞 결정의 상태 줄, `docs/guides/design/{floating-ui,hotkeys-profiles,config,providers,selection-context,storage}.md`, `docs/guides/manual-check.md`, `docs/manual/`(한국어·영어), `CHANGELOG.md`

- [ ] **1단계:** 설계 문서를 지금 동작으로 고친다. 조각 패널의 설명을 걷고, 글의 주인·되돌리기·시간 제한·새 설정·`edit_ops_json` 의 두 형식을 적는다.
- [ ] **2단계:** 매뉴얼의 미리보기·단축키 문서를 두 언어로 고친다. `CHANGELOG` 에 **`⌘Enter` 가 「입력 후 전송」에서 「입력」으로 바뀌고 전송은 `⌘⇧Enter`** 인 것과, 한 글자 키·`Space` 길게가 없어진 것을 눈에 띄게 적는다.
- [ ] **3단계:** 수동 확인에 줄을 더한다: 한글 조합 중 녹음 키·`⌘K`·`Esc`, TextEdit(커서를 읽음)와 Chrome·Orca(읽지 못함)에서 알약과 패널의 자리, 전체 화면 앱 위, 목적 셋과 되돌리기, 앱 종료 때의 기록.
- [ ] **4단계:** 링크와 문서를 읽는 시험을 확인하고 커밋한다. `git commit -m "Document the preview editor and voice edits"`

---

## 끝난 뒤

1. 구현에 참여하지 않은 리뷰어가 브랜치 전체를 검토한다. 「검토 초점」 다섯을 먼저 본다.
2. CI(Windows 포함)를 PR 에서 통과시킨다.
3. 실제 앱 확인은 사용자가 한다. 진짜 한글 입력기는 자동으로 볼 수 없으므로 병합 전에 한다.
4. 병합한다. 릴리스는 따로 정한다.

## 이 단계에서 하지 않는 것

자동 수정과 그 단추·전용 단축키, 「다른 목적으로…」(자동에만 나온다), 결정 모델, Android 의 에디터.
