# 미리보기 에디터 1단계(작은 정리) 구현 계획

> 실행: 작업마다 워커 하나가 이 워크트리에서 순서대로 한다. 단계는 체크박스로 따라간다.

**목표:** 입력 방식을 둘로 줄이고, 녹음 알약에서 미리보기 전환과 「완료」를 할 수 있게 하고, 단축키 제거 단추를 둔다.

**구조:** 설정(`config`)이 옛 값 해석과 새 단축키의 겹침을 정하고, `platform` 의 단축키 라우터가 「녹음 중」과 「처리 중」에 가로챌 키를 나눈다. 앱의 `Dictation` 에 「이번만 미리보기 켜고 끄기」와 「녹음 끝내기」를 하나씩 두고 단축키와 알약 단추가 함께 부른다. 미리보기 패널은 이 단계에서 바꾸지 않는다.

**기술:** Rust(config·core·platform·ffi·앱 Tauri), TypeScript(React), specta·UniFFI 바인딩, AppKit(objc2).

**설계:** [미리보기 에디터와 음성 수정](../specs/2026-12-20-preview-editor-design.md) 1절·2절·7절, 5절 「단축키」 가운데 녹음 중 두 키. 계획과 설계가 다르면 설계를 따르고 보고한다.

## 전역 제약

- 받아쓴 내용은 `Sensitive<String>` 으로 다루고 로그에 남기지 않는다.
- 앱은 저장된 설정 값을 사용자 모르게 고쳐 쓰지 않는다(D-27). 옛 값은 읽을 때 해석한다.
- 업데이트 뒤 이미 저장된 설정을 읽지 못하는 일이 없어야 한다.
- 알약을 눌러도 대상 앱의 포커스와 활성 상태가 바뀌지 않는다(D-38). 전체 화면 앱 위에도 뜬다.
- 화면 문구는 한국어·영어 사전에 함께 넣는다. 코드 주석은 그 파일의 관례(대개 한국어)를 따른다.
- `bindings.ts` 와 Kotlin 바인딩은 생성물이다. 손으로 고치지 않고 `cargo run -p talkloft-app --example export_bindings`, `scripts/gen-ffi-bindings.sh` 로 다시 만든다.
- cargo 는 `--all-features` 없이 돌린다. Node 는 `pnpm` 만 쓴다.
- 실제 앱을 띄우거나 마이크·화면·에뮬레이터를 쓰지 않는다. 실제 앱 확인은 모든 작업이 끝난 뒤 따로 한다.

작업마다 커밋 전에 돌리는 것(아래에서 「공통 검증」):

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --no-fail-fast
pnpm --filter talkloft-ui typecheck && pnpm --filter talkloft-ui lint && pnpm --filter talkloft-ui test
```

통과만 적지 않고 실행된 시험 수를 함께 보고한다.

## 검토 초점

1. `Enter` 를 조금 길게 눌러 녹음을 끝냈을 때, 가로채기가 풀린 뒤의 키 반복이 대상 앱에 `Enter` 로 들어가지 않는다(작업 2).
2. 키를 뗐다는 알림이 오지 않아도 다른 앱의 `Enter` 가 계속 막히지 않는다(작업 2).
3. 녹음 키를 누른 채 알약의 「완료」로 끝낸 뒤 키를 떼도, 두 번 끝나거나 새 녹음이 시작되지 않는다(작업 3).
4. `cancel: tab` 을 쓰던 사용자가 업데이트하면 설정이 그대로 읽히고 `Tab` 은 여전히 취소다(작업 3).
5. 녹음이 막 끝난 순간 누른 알약 단추가 오류를 내거나 다음 녹음을 바꾸지 않는다(작업 5).

---

### 작업 1: 입력 방식을 둘로 줄인다

**파일:**
- 수정: `crates/config/src/profiles.rs`, `crates/config/src/settings/edit.rs`, `crates/config/src/settings/export.rs`, `crates/config/defaults/profiles.yaml`, `packs/en/eval/config/profiles.yaml`
- 수정: `crates/core/src/preview.rs`, `crates/core/src/trace/tests.rs`
- 수정: `crates/ffi/src/session.rs`, `crates/ffi/src/preview.rs`, `crates/ffi/src/session_tests.rs`, 생성물 `crates/ffi/bindings/kotlin/`
- 수정: `apps/desktop/src-tauri/src/{playground.rs,settings_screen/profiles.rs}` 와 그 시험, `dictation/tests.rs`, 생성물 `apps/desktop/ui/src/bindings.ts`
- 수정: `apps/desktop/ui/src/i18n/{ko,en}/settings/{profiles,playground}.ts`, `settings/profilesLogic.test.ts`
- 수정: `apps/android/core-bridge/.../Dictation.kt`(주석), `apps/android/app/src/test/.../KeyboardControllerTest.kt`

**내는 것:** `OutputMode { Auto, Preview }`(config), `InsertMode { Auto, Preview }`(ffi). `core::preview::output_mode(mode: ProfileOutputMode, this_time: bool) -> OutputMode` — 트레이스를 더는 보지 않으므로 인자를 뺀다.

- [ ] **실패하는 시험을 쓴다.**
  - config `preview_on_change_reads_as_preview`: 본문 `output: { mode: preview_on_change }` 인 프로필을 읽으면 `OutputMode::Preview` 이고 진단이 없다.
  - config `reading_the_old_mode_does_not_rewrite_the_row`: 옛 값이 든 `Settings` 를 읽어 검증한 뒤에도 저장 값은 `"preview_on_change"` 다.
  - config `saving_a_profile_key_rewrites_the_old_mode`: 옛 값이 든 프로필 둘 중 하나에 `SetProfileKey { path: "name", .. }` 를 얹으면 그 프로필만 `"preview"` 가 된다.
  - config `export_writes_the_new_mode`: 옛 값이 든 설정을 내보낸 `profiles.yaml` 에 `mode: preview` 가 있고 `preview_on_change` 가 없다.
  - config `only_the_coding_profile_previews_by_default`: 기본 프로필 가운데 AI 코딩 도구만 `Preview`, 나머지는 `Auto`.
- [ ] **돌려서 실패를 본다:** `cargo test -p talkloft-config --no-fail-fast`.
- [ ] **구현한다.**
  - `Preview` 에 `#[serde(alias = "preview_on_change")]` 를 달고 `PreviewOnChange` 를 지운다. 이 별칭은 옛 판 앱과의 동기화 때문에 계속 둔다는 까닭을 주석 한 줄로 남긴다.
  - `edit.rs` 에 `pub(super) fn normalize_profile(body: &mut Map<String, Value>)`(옛 `output.mode` 를 `"preview"` 로)를 두고, 프로필 본문 하나를 바꾸는 `Change`(`SetProfileKey`·`RemoveProfileKey`·`SetProfileHotkey`·`SetProfileSttModel`)와 `export.rs` 의 `stored_tree` 가 부른다.
  - core 의 `tone_changed`·`fell_back` 은 `output_mode` 만 쓰면 지운다. 트레이스의 `tone_shift` 와 폴백 기록은 건드리지 않는다.
  - `preview_on_change` 만 보던 시험은 지우고, `auto` 는 폴백해도 바로 입력하고 `preview` 는 늘 미리보기라는 시험으로 바꾼다.
- [ ] **화면 문구를 고친다.** 프로필 화면: 「바로 입력」·「미리보기」(영어 `Type right away`·`Preview`). 플레이그라운드는 같은 두 이름이다.
- [ ] **두 바인딩을 다시 만들고**, 저장소에 남은 `preview_on_change`·`PREVIEW_ON_CHANGE` 가 별칭, 그 시험, `docs/` 뿐인지 `git grep -n -i preview_on_change` 로 본다.
- [ ] **공통 검증**과 `cd apps/android && ./gradlew --console=plain testDebugUnitTest` 를 돌린다.
- [ ] **커밋:** `Reduce the output modes to auto and preview`

### 작업 2: 녹음 중과 처리 중에 가로챌 키를 나눈다

**파일:**
- 수정: `crates/platform/src/hotkey/{router,service}.rs`, `crates/platform/src/secure_input.rs`
- 수정: `apps/desktop/src-tauri/src/dictation/mod.rs`(`busy_level`), `dictation/tests.rs`

**내는 것:**

```rust
pub enum HotkeyBusy {
    Idle,        // 없음
    CancelOnly,  // cancel: 처리 중이거나, 미리보기 패널이 키를 잃었다
    Recording,   // cancel, Preview
    Selection,   // Recording + DropSelection
}
```

`HotkeyBusy::All` 은 없어진다. 라우터는 `set_busy(&mut self, busy: HotkeyBusy, at: Instant)`, `sweep(&mut self, now: Instant)`.

- [ ] **실패하는 시험을 쓴다.** 라우터 시험은 기존 `FakeRegistrar` 를 쓴다.
  - `processing_intercepts_only_cancel`: `Recording` → `CancelOnly` 에서 `tab` 은 내려가고 `escape` 는 같은 등록으로 남는다.
  - `a_held_busy_key_stays_registered_until_release`: `Recording` 에서 `tab` 을 누른 채 `set_busy(Idle)` 하면 등록이 남는다. 그동안 명령은 나오지 않고, `Released` 가 오면 내려간다.
  - `a_held_busy_key_is_released_after_two_seconds`: 뗌이 오지 않아도 `sweep(at + 2s)` 에서 내려간다. `at + 1.9s` 에서는 남는다.
  - `a_lingering_key_is_reused_by_the_next_recording`: 남아 있는 동안 다시 `Recording` 이 되면 새로 등록하지 않고 그 등록을 쓴다. 거절도 없다.
  - 앱 `busy_level` 시험: 키를 뗀 뒤 처리하는 동안은 `CancelOnly`, 녹음 중은 `Recording`, 선택 텍스트를 넣은 녹음은 `Selection`.
- [ ] **돌려서 실패를 본다:** `cargo test -p talkloft-platform --no-fail-fast`.
- [ ] **구현한다.**
  - 바쁠 때만 등록하는 키는 모두 같은 규칙을 따른다. 눌린 채로 내려야 하면 `lingering` 으로 옮기고, 뗌이나 2초(`HELD_KEY_LIMIT`) 가운데 먼저 오는 때에 내린다. 까닭(키 반복이 대상 앱으로 샌다)을 주석으로 적는다.
  - `set_bindings` 도 눌린 키에 같은 규칙을 쓴다.
  - 서비스 루프는 한 바퀴마다 `sweep(Instant::now())` 를 부른다.
  - 기존 시험의 `All` 은 상황에 맞게 `Recording` 이나 `CancelOnly` 로 고친다. 처리 중의 기대값은 `CancelOnly` 다.
- [ ] **공통 검증**을 돌린다.
- [ ] **커밋:** `Intercept recording-only keys only while recording`

### 작업 3: `Enter` 로 끝내기와 미리보기 켜고 끄기

**파일:**
- 수정: `crates/config/src/{hotkey,config_file,load,validate,lib}.rs`, `crates/config/src/settings/export.rs`
- 수정: `crates/platform/src/hotkey/router.rs`(`HotkeyBusy::allows`)
- 수정: `apps/desktop/src-tauri/src/shell/hotkeys.rs`, `dictation/mod.rs`, `dictation/tests.rs`

**쓰는 것:** 작업 2의 `HotkeyBusy`.

**내는 것:**

```rust
// config
pub struct HotkeysConfig { /* … */ pub preview_once: Option<HotkeyBinding>, pub finish_recording: Option<HotkeyBinding> }
pub enum HotkeyAction { /* … */ Preview, Finish, DropSelection }
pub enum YieldedTo { Hotkey(HotkeyOrigin), DropSelection }
pub struct YieldedHotkey { pub action: HotkeyAction, pub keys: String, pub to: YieldedTo }
impl ConfigSet { pub fn yielded_hotkeys(&self) -> Vec<YieldedHotkey>; }   // hotkeys() 는 이것들을 뺀다
// app
impl Dictation {
    pub fn toggle_preview_this_time(&self);
    pub fn finish_recording(self: &Arc<Self>, at: Instant) -> Option<JoinHandle<Processed>>;
}
```

| 설정 키 | 동작 | 기본값(macOS·Windows) | Android |
| --- | --- | --- | --- |
| `hotkeys.preview_once` | `Preview` | `tab` | 없음 |
| `hotkeys.finish_recording` | `Finish` | `enter` | 없음 |

겹침 규칙(설계 5절 「단축키」):

- 두 키가 다른 단축키나 고정 키 `backspace` 와 함께 눌리는 표기(`Overlap::Same`)면 **두 키가 진다.** 설정은 오류 없이 읽히고(경고만), 진 키는 등록하지 않는다. 둘끼리 겹치면 `finish_recording` 이 진다.
- 두 키는 `cancel` 처럼 수정 키 없는 단독 키를 받는다(`typing_key_refusal` 을 걸지 않는다). 나머지 단축키의 검증은 그대로다.

- [ ] **실패하는 시험을 쓴다.**
  - config: 기본값 표, `null` 이면 등록 목록에 없음, 내보내고 다시 읽어도 같음.
  - config `a_stored_cancel_on_tab_wins_over_the_default_preview_key`: `cancel: tab` 만 저장된 설정은 오류 진단이 없고, `hotkeys()` 에 `Cancel` 은 있고 `Preview` 는 없으며, `yielded_hotkeys()` 가 `hotkeys.cancel` 을 가리킨다.
  - config `a_profile_hotkey_wins_over_finish_recording`: 둘 다 `f5` 면 오류가 없고 `Finish` 가 빠진다.
  - config `backspace_is_kept_for_dropping_the_selection`: `preview_once: backspace` 는 `YieldedTo::DropSelection`.
  - 라우터: `Recording`·`Selection` 에서 `Finish` 가 등록되고 `CancelOnly`·`Idle` 에서는 아니다.
  - 앱 `enter_finishes_and_inserts`: `auto` 프로필에서 시작 → `Finish` → 한 번 입력되고 `record_style` 은 `Tapped`, 단축키 쪽 `recording_ended` 가 불린다.
  - 앱 `enter_opens_the_preview_when_previewing`: 이번만 미리보기를 켜고 `Finish` 하면 패널이 열리고 붙여넣기는 없다.
  - 앱 `finishing_while_the_record_key_is_held_ends_once`: 시작 → `finish_recording` → 녹음 키의 `Stop` 이 와도 발화는 하나이고 새 녹음이 없다. 라우터에서도 `recording_ended` 뒤의 뗌은 명령을 내지 않는다.
  - 앱 `finish_without_a_recording_does_nothing`: 녹음 중이 아니면 `None`.
  - 앱 `preview_key_toggles`: 두 번 누르면 바로 입력한다. 프로필이 `preview` 이거나 명령 방식·다시 말하기 녹음이면 눌러도 바뀌지 않는다.
  - 앱 `enter_finishes_a_respeak`: 패널의 다시 말하기 녹음도 `Finish` 로 끝난다.
- [ ] **돌려서 실패를 본다.**
- [ ] **구현한다.** `finish_recording` 은 기존 `stop(at, RecordStyle::Tapped)` 를 부르고 `hotkeys.recording_ended()` 로 녹음 단축키 상태를 되돌린다. `with_preview` 는 `DropSelection` 만 더하게 줄이고 이름을 `with_drop_selection` 으로 바꾼다. `PREVIEW_KEYS` 는 지운다.
- [ ] **공통 검증**을 돌린다.
- [ ] **커밋:** `Finish recording with Enter and make the preview key a setting`

### 작업 4: 설정 화면의 새 단축키 줄과 제거 단추

**파일:**
- 수정: `apps/desktop/src-tauri/src/{settings_screen.rs,commands.rs}`, `settings_screen/{field_error.rs,profiles.rs,tests.rs,profiles/tests.rs}`, `shell/key_capture.rs`
- 수정: `crates/platform/src/hotkey/{record,mod}.rs`, `crates/platform/src/lib.rs`
- 수정: `apps/desktop/ui/src/settings/{HotkeyRecorder.tsx,Preferences.tsx,Profiles.tsx,logic.ts,prefsLogic.ts}` 와 그 시험, `settings/screen.ts`, `i18n/{ko,en}/`, `styles.css`, 생성물 `bindings.ts`

**쓰는 것:** 작업 3의 `yielded_hotkeys()`.

**내는 것:** `HotkeyName::{PreviewOnce, FinishRecording}`, `HotkeyField.yields_to: Option<YieldView>`, `FieldErrorCode::HotkeyTaken { by: YieldView }`, `record_hotkey()`(인자 없음). `YieldView` 는 `Hotkey { name: HotkeyName } | Profile { id } | DropSelection` 이다.

| 줄 | 한국어 | 영어 |
| --- | --- | --- |
| `preview_once` | 이번만 미리보기 | Preview this one |
| `finish_recording` | 녹음 끝내고 제출 | Finish and submit |

- [ ] **실패하는 시험을 쓴다.**
  - `HotkeyName::ALL` 은 여덟이고 두 줄이 `cancel` 바로 뒤에 온다.
  - 두 줄에 `tab`·`enter` 를 저장할 수 있고 `paste_last` 에 `tab` 은 여전히 `TypingKey` 로 거부된다.
  - 새로 저장하는 값이 겹치면 어느 쪽을 저장하든 `HotkeyTaken` 으로 거부하고 아무것도 쓰지 않는다: `preview_once: escape`, `cancel: tab`, `finish_recording: backspace`, 프로필 단축키를 `finish_recording` 과 같은 `f5` 로.
  - `cancel: tab` 이 이미 저장돼 있으면 `preview_once` 줄의 `yields_to` 가 `Hotkey { name: Cancel }` 다. 이때 다른 칸은 저장된다.
  - 기록기: 수정 키 없는 `Delete` 가 `Done` 이고 설정 표기는 `delete` 다.
  - UI: `record` 줄에만 제거 단추가 없다. 키가 없는 줄에는 제거 단추가 없다. 기록 문구에 `Delete` 안내가 없다.
- [ ] **돌려서 실패를 본다.**
- [ ] **구현한다.**
  - `Captured::None`·`RecordedHotkey::None`·`ComboStep::None`, `capture_keys` 의 `none` 인자, `recordingWithNone` 문구를 지운다.
  - `KeycapRow` 의 `onNone` 은 `onRemove` 로 바꾸고 키캡 오른쪽에 ✕ 단추를 둔다. 접근성 이름은 한국어 「<줄 이름> 단축키 제거」, 영어 `Remove the shortcut for <name>`. 기록 중에는 숨긴다. 누르면 바로 기존 `no_hotkey` 를 저장하고 포커스는 키캡으로 간다.
  - 진 줄에는 까닭을 보인다. 한국어 「<상대 이름>과 같은 키라서 지금은 쓰지 않아요」, 영어 `Not used now: same key as <name>`. 거부 문구는 「<상대 이름>에서 이미 쓰는 키예요」, `Already used by <name>`.
  - 첫 실행 안내에는 제거 단추를 넣지 않는다.
- [ ] **바인딩을 다시 만들고 공통 검증**과 `pnpm --filter talkloft-ui build` 를 돌린다.
- [ ] **커밋:** `Add a remove button to shortcuts and settings for the recording keys`

### 작업 5: 누를 수 있는 녹음 알약

**파일:**
- 수정: `apps/desktop/src-tauri/src/{events.rs,commands.rs,lib.rs}`(명령 등록은 `lib.rs`), `shell/{mod,pill,preview_panel}.rs`, `dictation/mod.rs`, `dictation/tests.rs`
- 만든다: `apps/desktop/src-tauri/src/shell/nonactivating.rs` — 창을 활성화하지 않는 패널로 바꾸는 공통 부분(`preview_panel.rs` 에서 옮긴다)
- 수정: `apps/desktop/ui/src/pill/{Pill.tsx,view.ts,view.test.ts}`, `i18n/{ko,en}/pill.ts`, `styles.css`, 생성물 `bindings.ts`

**쓰는 것:** 작업 3의 `toggle_preview_this_time`·`finish_recording`.

**내는 것:**

```rust
pub enum PillOutput { Auto, ThisTime, Always }
pub struct PillKeys { pub preview: Option<String>, pub finish: Option<String> }
PillState::Recording { /* … */ output: Option<PillOutput>, keys: PillKeys }
impl PillState { pub fn accepts_clicks(&self) -> bool }   // Recording 만 true
// 명령: pill_toggle_preview(), pill_finish()
```

`output` 은 명령 방식이면 `Always`, 패널의 다시 말하기면 `None` 이다. `keys` 는 녹음을 시작할 때의 구성에서 실제로 등록되는 키이고, 없거나 겹쳐서 진 키는 `None` 이다.

- [ ] **실패하는 시험을 쓴다.**
  - 앱: 프로필 `auto` 는 `Auto`, 켜면 알약이 `ThisTime` 으로 다시 오고 다시 누르면 `Auto`. 프로필 `preview` 와 명령 방식은 `Always`, 다시 말하기는 `None`.
  - 앱: 선택 텍스트가 늦게 채워지거나 릴레이가 모델을 올려 알약이 다시 와도 `output` 이 유지된다.
  - 앱 `a_late_pill_click_changes_nothing`: 녹음이 끝난 뒤의 두 명령은 오류가 없고, 다음 녹음의 `output` 은 `Auto` 다.
  - `accepts_clicks`: 네 상태 중 `Recording` 만 `true`.
  - UI `pillView`: `auto` 는 단추, `this_time` 은 켜진 단추(`aria-pressed`), `always` 는 「미리보기로 열려요」 글, `null` 은 아무것도 없음. 키가 `null` 이면 키캡이 없다.
- [ ] **돌려서 실패를 본다.**
- [ ] **구현한다(상태와 화면).**
  - `PillState::Recording` 을 만드는 네 곳을 `Active` 에서 만드는 함수 하나로 모은다.
  - 단추는 「미리보기」(`Preview`)와 「완료」(`Done`)다. 키 표기는 `format.ts` 의 `keyLabel` 을 쓰고, 알약에서만 수정 키 없는 `enter` 를 `↵` 로 줄인다.
  - 창은 440×60 이다. 이름은 줄임표로 줄고 단추·시간은 줄지 않는다. 영어 문구, 긴 프로필 이름, 선택 텍스트 칩이 함께 있어도 겹치지 않게 한다.
- [ ] **구현한다(창).**
  - 알약 창을 활성화하지 않는 패널로 바꾼다. 키 윈도와 메인 윈도가 될 수 없는 클래스(`TalkloftPillPanel`)를 쓰고, 미리보기 패널의 키·입력기 훅은 달지 않는다. 일반 창은 눌렀을 때 앱이 활성화되므로 처음부터 패널로 한다.
  - 첫 클릭이 바로 단추에 가게 `accept_first_mouse(true)` 를 준다.
  - `Pill::show` 에서 `set_ignore_cursor_events(!state.accepts_clicks())` 를 부른다. `queued` 잠금을 쥔 채 순서대로 부르되, `place_and_show` 의 ⚠ 를 지킨다.
  - Windows 는 지금의 `WS_EX_NOACTIVATE` 를 그대로 쓴다.
  - `pill.rs` 머리 주석을 바뀐 동작에 맞게 고친다.
- [ ] **바인딩을 다시 만들고 공통 검증**과 `pnpm --filter talkloft-ui build` 를 돌린다. 창 동작은 시험으로 볼 수 없으므로 「확인하지 못한 것」에 적는다.
- [ ] **커밋:** `Let the recording pill toggle the preview and finish`

### 작업 6: 문서와 결정

**파일:**
- 만든다: `docs/adr/d-91-preview-editor-voice-edits.md`(쓰기 직전에 main 과 열린 브랜치에서 빈 번호를 다시 본다. 2026-12-20 에는 D-90 이 마지막이었다)
- 수정: `docs/adr/readme.md`
- 수정: `docs/guides/design/{floating-ui,hotkeys-profiles,config,onboarding,storage,ffi,android}.md`, `docs/guides/manual-check.md`
- 수정: `docs/manual/{ko,en}/how-to/{review-before-typing,set-up-profiles}.md`

- [ ] **결정 문서를 쓴다.** 승인된 설계 전체를 결정으로 적고 단계마다 구현 상태(1단계 구현, 2~4단계 예정)를 둔다. 설계의 「문서와 결정」 목록에 있는 앞 결정과의 관계를 적고, 결정 로그 표의 그 줄들에도 보완 표시를 한다. 앞 결정의 본문은 고쳐 쓰지 않는다.
- [ ] **설계 문서를 1단계 동작에 맞춘다.** 아직 만들지 않은 에디터·음성 수정은 지금 동작처럼 쓰지 않는다.
- [ ] **매뉴얼 두 언어를 고친다.** 입력 방식 둘, 알약의 두 단추, 녹음 중 `Enter`(다른 앱에서 쓸 수 없다는 것까지), 단축키 바꾸기와 제거. 패널의 문장별 키는 2단계 전까지 그대로 둔다.
- [ ] **수동 확인에 줄을 더한다.** 통과 기준까지 적는다.
  - 알약 단추: TextEdit·Chrome·전체 화면 앱 위에서 첫 클릭에 동작하고, 대상 앱의 커서와 활성 상태가 그대로다. 처리 중과 알림일 때는 클릭이 아래 창으로 간다.
  - 녹음 중 `Enter`: 채팅 앱에서 길게(1초) 눌러도 전송되지 않고, 끝난 직후의 새 `Enter` 는 대상 앱에 간다. 한글을 조합하던 중에도 본다.
  - 단축키 제거: ✕ 를 누르면 바로 「없음」이고, 기록 중 `Delete` 는 거부 문구가 보인다.
- [ ] **검증:** 고친 문서의 상대 링크가 모두 있는 파일을 가리키는지 보고, `git grep -n '바뀌었을 때만\|Only when changed' -- docs apps` 에 지금 동작을 설명하는 줄이 남지 않았는지 본다.
- [ ] **커밋:** `Document the two output modes and the recording keys`

---

## 마무리

1. 새 리뷰어가 브랜치 전체를 설계와 대조해 본다. 위 「검토 초점」 다섯을 반드시 본다.
2. 실제 앱 확인은 사용자와 때를 맞춰 한다(음성 트랙, D-53). 알약을 눌러도 포커스가 옮겨 가지 않는지가 병합 조건이다.
3. 병합은 1과 2를 지난 뒤에 한다. 2단계 계획은 병합한 코드를 보고 쓴다.
