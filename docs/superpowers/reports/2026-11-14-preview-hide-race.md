# 미리보기 패널을 닫은 뒤 키를 보내는 경쟁 판단 기록 (D-63)

- 브랜치: `fix/preview-hide-race` (기준 main `82fd6cb`)
- 트랙: 음성 트랙(D-53). 실제 앱은 띄우지 않았다. 앱 확인은 병합 뒤 코디네이터가 한다.
- 결정: [D-63](../../adr/d-63-keys-after-the-preview-panel-leaves-the-screen.md)(코디네이터 판정, 사용자가 추천안을 맡김)

## 증상

[선택 텍스트 A 판단 기록](2026-11-13-selection-a.md) 「D-62 병합 뒤 실제 앱 확인 (2026-11-14)」. VS Code 에서 줄을 선택하고 받아쓴 뒤 미리보기에서 바로 `Enter` 를 눌렀다. 네 번 중 첫 번째 한 번은 화살표도 Cmd+V 도 VS Code 에 들어가지 않았다. 그런데 기록은 `inserted` 였다.

사용자 로그(`app-20261114.log`)의 네 회차는 이렇다. 내용은 없고 시각만 있다.

| 발화 | `preview closed` → 게시 | → 화살표(`selection kept`) | → 붙여넣기 키 로그 | 「읽음」 | 결과 |
| --- | --- | --- | --- | --- | --- |
| `01M7BHW1…J41M5N` | 3.0ms | 3.4ms | 134ms | 붙여넣기 키 뒤 **403ms** | 실패 |
| `01M7BJ0D…S48ZWYKX` | 33ms | 45ms | 177ms | 101ms | 통과 |
| `01M7BJ1Y…DJC0J2S` | 7ms | 8ms | 139ms | 101ms | 통과 |
| `01M7BJ2K…0730ZZ9ZW` | 10ms | 13ms | 145ms | 101ms | 통과 |

## 경로 표: 미리보기 `Enter` 에서 붙여넣기 키까지 (고치기 전)

| # | 단계 | 자리 | 스레드 | 동기·비동기 | 무엇을 기다리고, 무엇을 기다리지 않는가 |
| --- | --- | --- | --- | --- | --- |
| 1 | 패널 `Enter` → `preview_submit` | 앱 `Dictation::preview_submit` | 명령 스레드 | 동기(블로킹) | 맨 앞 앱을 한 번 읽어 다른 앱이면 묻는다. 결정을 흐름에 보내고 바로 돌아간다 |
| 2 | 결정 받음, 패널 닫기 요청 | `run_preview` → `UiEvents::preview(None)` → `PreviewPanel::set(None)` | tokio 작업 | 비동기 | `run_on_main_thread(hide)` 로 **넣기만** 하고 돌지 않은 채 돌아간다 |
| 3 | `orderOut` | `preview_panel::hide` | 메인 | 메인에서 동기 | AppKit 창 상태만 바로 바뀐다. **윈도 서버 반영·키 포커스 이전은 기다리지 않는다** |
| 4 | 원래 앱 되살리기(「원래 앱에 넣기」이고 다른 앱으로 갔을 때만) | `Dictation::reactivate` | 블로킹 스레드 | 블로킹 | 활성화 요청 뒤 맨 앞 앱이 원래 앱인지 50ms × 10(최대 0.5초). 맨 앞 앱만 본다 |
| 5 | 입력 옵션(화살표·띄어쓰기), 패널 차례 | `process` → `deliver` | tokio 작업 | 비동기 | 패널 차례(`turn`)를 쥐고 들어간다 |
| 6 | 같은 앱 판단 | platform `TextInserter::insert` | 블로킹 스레드 | 블로킹 | 맨 앞 앱(접근성 창 제목 0.25초 상한)을 읽어 붙여넣을지 정한다 |
| 7 | 앞 거래 기다림 | `paste::transact` | 블로킹 스레드 | 블로킹 | 앞 붙여넣기 정산(최대 10초), 취소 |
| 8 | 거래를 메인에 넘김 | `paste::macos::paste` → `on_main` | 블로킹 스레드 | 블로킹 | `run_on_main_thread(run)` 을 넣고 **5초 안에 시작**하기를, 그다음 끝나기를 기다린다 |
| 9 | 게시 | `MacTx::publish` | 메인 | 동기 | 클립보드 저장, 약속 게시 |
| 10 | 키 직전 같은 대상 확인 | `PasteGuard::before_chord` | 메인 | 동기 | `NSWorkspace.frontmostApplication` 의 pid 만 본다. **키 포커스는 보지 않는다** |
| 11 | 오른쪽 화살표(D-62) | `paste::keep_selection` | 메인 | 동기 | CGEvent 를 넣고 30ms 쉰다(메인 스레드에서) |
| 12 | Cmd+V | `MacTx::send_chord` | 메인 | 동기 | enigo 가 약 100ms 누른다(메인 스레드에서) |
| 13 | 정산 | `spawn_waiter` | 대기 스레드 | 비동기 | 약속을 **누가 읽든** 영수증. 200ms 조용하면 복원, `inserted` |

## 원인

**확정한 것(코드):**

1. **`orderOut` 이 늦게 돈 것은 아니다.** 2의 `hide` 와 8의 `run` 은 둘 다 Tauri `run_on_main_thread` → tauri-runtime-wry `send_user_message` → tao `EventLoopProxy::send_event`(같은 채널)다. 채널은 먼저 넣은 것부터 돈다. 2가 8보다 먼저 넣으므로 3(`orderOut`)은 늘 11(화살표)보다 먼저 돈다. 코디네이터 추정의 앞부분(「아직 orderOut 이 돌지 않았다」)은 아니다.
2. **3과 9~12 사이에 런 루프가 돌지 않을 수 있다.** tao 0.37.1 `app_state.rs` `handle_user_events` 는 채널을 `try_iter()` 로 비운다. 비우는 동안 새로 들어온 작업도 같은 차례에 돈다. 실패 회차는 닫기에서 게시까지 3ms 였다. `hide` 를 넣은 뒤 3ms 안에 `run` 이 들어갔으니, 둘이 같은 차례에 이어서 돌았을 가능성이 크다. 그러면 `orderOut` 부터 Cmd+V 를 뗄 때까지 약 130ms 동안 메인 스레드는 런 루프로 돌아가지 않는다. 통과 회차는 8~45ms 라 그 사이에 런 루프가 돌았을 수 있다.
3. **기존 대상 확인이 놓친 까닭.** 10은 맨 앞 앱 pid 만 본다. 패널은 활성화되지 않는 패널이라 맨 앞 앱을 바꾸지 않는다. 그래서 패널이 키를 쥐고 있어도 맨 앞 앱은 VS Code 이고, 확인은 통과한다. 4의 되살리기도 맨 앞 앱만 기다린다.

**추정(실제 앱 없이 확정하지 못함):**

4. 런 루프가 돌기 전에는 윈도 서버가 패널을 내리고 키 포커스를 VS Code 에 돌려주지 않았다. 그동안 HID 로 넣은 화살표와 Cmd+V 는 아직 키 포커스를 쥔 우리 프로세스로 갔다. AppKit 이 창 순서 변경을 언제 윈도 서버에 보내는지 공개 문서는 찾지 못했다.
5. 403ms 뒤 「읽음」은 대상 앱이 아니다(VS Code 는 네 회차 모두 101ms). 두 가능성이 있다. 하나는 우리 프로세스에 쌓인 Cmd+V 를 런 루프가 돈 뒤 숨은 패널 웹뷰가 처리하며 우리 약속을 읽은 것이다. 다른 하나는 그 직후 앞에 온 다른 앱(Orca)이 읽은 것이다. 어느 쪽이든 영수증은 누가 읽었는지 모르므로 `inserted` 로 남았다.

다른 원인 후보와 판단:

- *대상 앱이 아직 앞에 오지 않음.* 이 회차는 「원래 앱에 넣기」가 아니었다(되살리기 없음). 패널은 맨 앞 앱을 바꾸지 않으므로 VS Code 는 녹음 내내 맨 앞 앱이었다. 10도 통과했다. 원인으로 보지 않았다.
- *입력기.* 오른쪽 화살표와 Cmd+V 는 입력기가 조합하지 않는 키다. 통과 회차와 입력 소스가 같았다. 원인으로 보지 않았다.
- *Orca 가 앞으로 온 것.* 만약 10 직후 Orca 가 앞에 왔다면 키는 Orca 로 갔을 것이다. 우리 코드로는 10 뒤의 변화를 막을 수 없다. 다만 실패 회차만 간격이 3ms 로 짧았다는 것은 4의 설명과 더 잘 맞는다. 이번 고침은 4를 막는다. Orca 가 원인이었다면 앱 확인에서 다시 나올 것이다.

## 고친 것

- **platform `window::on_screen(번호)`** — `CGWindowListCreate(OnScreenOnly)` 로 윈도 서버의 화면 목록에 그 창 번호가 있는지 본다. 메인 스레드가 아니어도 된다. 목록을 받지 못하면 `None`.
- **앱 `PreviewPanel`** — 띄울 때(`show_as_key`) 창 번호(`windowNumber`)를 기억한다. `off_screen()` 은 띄운 적이 없으면 `true`, 화면 목록에 없으면 `true`, 있거나 목록을 못 받으면 `false` 다. `UiEvents::preview_off_screen` 으로 받아쓰기에 낸다(기본 `true`, 시험용 구현).
- **앱 `Dictation::panel_off_screen`** — 입력 결정이면 패널을 닫은 뒤 블로킹 스레드에서 5ms 마다 `preview_off_screen` 을 본다. 상한은 0.5초(`PANEL_OFF_SCREEN_LIMIT`·`PANEL_OFF_SCREEN_POLL`). 메인 스레드를 쥐지 않으므로 그동안 런 루프가 돌아 윈도 서버에 반영된다. 내려가면 info `preview panel off screen before the keys` 와 `waited_ms`, 못 내려가면 warn `keys held: the preview panel did not leave the screen in time` 과 `reason="panel_still_on_screen"`·`waited_ms` 를 남긴다.
- **순서** — 숨김 → 화면에서 빠짐 확인 → (원래 앱 되살리기) → 입력. 상한을 넘기면 되살리기를 하지 않는다.
- **키 붙잡기** — `Previewed::Insert::hold_keys` → platform `InsertOptions::hold_keys`. `insert::plan_with_options` 가 다른 판단보다 먼저 `ClipboardOnly(KeysHeld)` 로 정한다. 기존 클립보드에만 남기기 길(앞 거래 기다림·취소 확인 포함)로 간다. 앱은 `KeysHeld` 를 `ClipboardReason::PasteFailed`(「붙여넣지 못해 클립보드에만 남겼어요」)로 알리고, 기록은 `clipboard_only` 다.
- **문서** — D-63 새로 씀. D-19 상태 줄, 결정 로그 표(머리 문단·D-19 행·D-63 행), `floating-ui.md` 「포커스 처리」 macOS 행, `text-insertion.md` 「붙여넣을 수 없는 경우」 행 하나, `manual-check.md` 「선택 텍스트 (맥락: 복사 키 대체)」.

바뀐 파일:

- `crates/platform/src/window.rs`(새), `crates/platform/src/lib.rs`, `crates/platform/src/insert.rs`, `crates/platform/examples/paste_probe.rs`
- `apps/desktop/src-tauri/src/dictation/mod.rs`, `apps/desktop/src-tauri/src/dictation/tests.rs`, `apps/desktop/src-tauri/src/shell/preview_panel.rs`, `apps/desktop/src-tauri/src/shell/ports.rs`
- `docs/adr/d-63-keys-after-the-preview-panel-leaves-the-screen.md`(새), `docs/adr/d-19-floating-ui.md`, `docs/adr/readme.md`, `docs/guides/design/floating-ui.md`, `docs/guides/design/text-insertion.md`, `docs/guides/manual-check.md`, 이 문서

## 시험

- 앱 `the_keys_wait_until_the_panel_is_off_screen` — 패널이 세 번 「아직 있음」 뒤 내려가면, 차례가 `hide → on_screen ×3 → off_screen → insert` 이고 `hold_keys` 없이 붙인다.
- 앱 `the_original_app_comes_back_after_the_panel_is_off_screen` — 「원래 앱에 넣기」는 `hide → on_screen → off_screen → activate → insert`.
- 앱 `a_panel_that_stays_on_screen_holds_the_keys` — 끝까지 내려가지 않으면 0.5초 뒤, 붙이지 않고 원래 앱도 가져오지 않고 클립보드에만 남는다. 상태 `clipboard_only`, 알약 알림 `ClipboardOnly { PasteFailed }`.
- 앱 `clipboard_reasons_map_one_to_one` — `KeysHeld` → `PasteFailed` 를 더했다.
- platform `held_keys_leave_the_text_on_the_clipboard` — 같은 앱이 앞에 있어도 `hold_keys` 면 붙이지 않고 클립보드에만 남긴다(`KeysHeld`).
- platform `window::tests::a_window_that_does_not_exist_is_not_on_screen` — 없는 창 번호는 화면에 없다. 연기 시험이다(GUI 세션이 없으면 판정하지 않는다).
- 시험 틀: `FakeOutput`·`FakeUi` 가 차례 기록(`order`)을 나눠 쓴다. `FakeOutput::insert` 는 platform `plan_with_options` 를 그대로 쓴다.

**시험할 수 없는 것:** 실제 키 창 전환, 윈도 서버가 패널을 내린 것과 키 포커스를 넘긴 것이 같은 순간인지, `PreviewPanel::off_screen`·`show_as_key` 의 창 번호. 실제 창이 있어야 해서 앱 확인으로 닫는다. 대신 `window::on_screen` 의 해석만 이 기계의 윈도 서버로 한 번 맞춰 봤다. Swift `CGWindowListCopyWindowInfo` 로 화면에 있는 창(112161)과 없는 창(112193)을 골라 임시 시험을 돌렸고, `Some(true)`·`Some(false)` 가 나왔다. 임시 시험은 지웠다.

## 검증

- `cargo fmt --all --check`: 통과
- `cargo clippy --workspace --all-targets -- -D warnings`: 통과(`--all-features` 없이)
- `cargo test --workspace --no-fail-fast`: 1680 통과, 0 실패, 56 무시. `paste::macos` 5개 실행
- UI `pnpm test`: 153 통과, 0 실패. `pnpm typecheck`·`pnpm lint`: 통과
- 바인딩: 바뀐 명령·타입이 없어 다시 만들지 않았다(`bindings.ts` 변화 없음)
- Windows: `cargo check -p talkloft-platform --target x86_64-pc-windows-msvc` 통과. 앱 전체는 `aws-lc-sys` C 빌드 때문에 이 기계에서 교차 확인하지 못했다. Windows 쪽 `show_as_key`(0 반환)·`window_off_screen`(늘 `true`)은 손으로 봤고 CI 에 맡긴다

## 구분력

고친 곳을 하나씩 되돌려 새 시험이 실패하는지 봤다. 원본은 스크래치 복사본으로 되돌리고 `cmp` 로 같은지 확인했다.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| 기다림 없음(`hold_keys = false`, 확인 안 함) | 새 앱 시험 3개 모두(`hide → insert` 로 바로 감 — 이번 버그의 모양) |
| `options.hold_keys` 를 넘기지 않음 | `a_panel_that_stays_on_screen_holds_the_keys` |
| 붙잡았어도 원래 앱을 되살림 | `a_panel_that_stays_on_screen_holds_the_keys` |
| platform 이 `hold_keys` 를 무시 | `held_keys_leave_the_text_on_the_clipboard`, `a_panel_that_stays_on_screen_holds_the_keys` |

`PreviewPanel::off_screen`(실제 창 번호와 윈도 서버 판정)을 되돌리는 것은 잡지 못한다. 실제 창이 있어야 한다.

## 앱 확인에서 볼 것

재현 절차(D-62 확인과 같다):

1. 미리보기를 켜지 않은 프로필(`auto`)로 VS Code 를 앞에 둔다. 한 줄 안의 낱말 몇 개를 선택한다.
2. 녹음 키로 받아쓴다. 복사 키 대체로 선택을 읽고(`selection read by the copy fallback … applied=true`) 미리보기가 강제된다(`preview forced: the selection is not in an editable field`).
3. 패널이 뜨면 아무 데도 클릭하지 않고 `Enter`.
4. **열 번 이상** 되풀이한다(고치기 전에는 네 번 중 한 번이었다).

볼 것:

- 매번 선택한 글자가 남고 결과가 그 바로 뒤에 붙는다.
- 로그 차례가 `preview closed` → `preview panel off screen before the keys waited_ms=…` → `published transcript` → `selection kept before the chord collapse=ArrowKey` → `paste chord sent` → `clipboard read 101ms after chord`(VS Code 는 늘 약 101ms) 다. `waited_ms` 값을 적어 둔다. 패널 닫힘 애니메이션을 끈 뒤([D-64](../../adr/d-64-preview-panel-closes-without-animation.md)) 기대값은 `waited_ms` 가 수 ms~수십 ms 다. 200ms 를 넘기면 닫힘 페이드가 돈 것이다(앱을 띄울 때의 `preview panel converted` 가 `animation_behavior=2` 인지 본다).
- `keys held: the preview panel did not leave the screen in time` 가 나오면 그 회차는 VS Code 에 아무것도 들어가지 않는다. 「붙여넣지 못해 클립보드에만 남겼어요」 알림이 뜨고, 기록은 `clipboard_only` 이며, `pbpaste` 가 결과여야 한다.
- 여전히 키가 들어가지 않은 회차가 있으면, 그 회차의 `waited_ms` 와 「읽음」 ms 를 적는다. 화면 목록에서 빠진 것과 키 포커스가 넘어간 것이 같은 순간이 아니라는 뜻이고, D-63 「대가」의 셋째 줄이 걸린 것이다.
- 다른 앱으로 간 뒤 「원래 앱에 넣기」(TextEdit 등)도 한 번 본다. `preview panel off screen` 줄이 되살리기보다 먼저 나온다.
- 그동안 Orca 등 다른 앱이 앞으로 오지 않게 한다. 실패 회차 직후 Orca 가 앞에 있었다. 그것이 원인이었다면 이 고침으로는 막지 못하고 다시 나온다.

## 병합 뒤 실제 앱 확인 (2026-11-14)

main `4cb9720` 빌드로 봤다. 받아쓰기는 `say -v Yuna` 를 스피커로 틀어 내장 마이크로 받았다.

- **VS Code 선택 → 미리보기에서 바로 `Enter`: 14회 중 14회 통과**(설정 창을 열어 둔 3회 포함, `Enter` 까지 0~2초로 바꿔 가며). 매회 파일을 저장해 읽어 선택이 남고 결과가 바로 뒤에 붙은 것을 확인했다. 「읽음」은 매번 100~101ms 였고 `keys held` 는 없었다.
- **TextEdit 회귀: 3회 중 3회 통과**(접근성 경로 2회는 선택 뒤 공백 하나, 선택 없는 미리보기 1회).
- **패널이 화면 목록에서 빠지는 데 매번 264~278ms 가 걸렸다.** 패널 창의 알파를 5ms 마다 재 보니 닫은 직후부터 약 170ms 동안 1.00 → 0.00 으로 떨어지고(닫힘 페이드), 그 약 90ms 뒤 화면 목록에서 빠졌다. 「보통 수 ms」라는 D-63 의 짐작과 다르다. 이 시간만큼 미리보기 입력이 늦고, 0.5초 상한의 여유는 약 230ms 다. 패널의 닫힘 애니메이션은 `shell/preview_panel.rs` 의 패널 설정이 따로 정하지 않는다.
- **덤:** VS Code 14회 중 5회, 로컬 정리 모델(gemma-4-e4b, minimal)이 결과 앞에 사전 낱말을 늘어놓았다(「알파, 베타, React, useEffect, …」). 선택 텍스트 맥락과 사전 용어가 함께 들어갈 때의 정리 품질 문제로 보이며 확인하지 않았다.

## D-64 패널 닫힘 애니메이션 끄기

- 브랜치: `fix/preview-no-close-fade` (기준 main `5d859d4`). 음성 트랙. 실제 앱은 띄우지 않았다. 앱 확인은 병합 뒤 코디네이터가 한다.
- 결정: [D-64](../../adr/d-64-preview-panel-closes-without-animation.md)(사용자 결정, 「(가) 패널 닫힘 애니메이션 끄기」). D-63 을 보완한다.

### 고친 것

- **앱 `convert_to_key_panel`** — 패널을 키 패널로 바꿀 때 `setAnimationBehavior(NSWindowAnimationBehaviorNone)` 을 한 번 둔다(`PANEL_ANIMATION`). `hide` 는 그대로 `orderOut` 만 부른다. 로그 `preview panel converted` 에 `animation_behavior` 를 더했다(`2` 가 None).
- **녹음 알약 창**은 건드리지 않았다. D-63 의 5ms 확인·0.5초 상한도 그대로다.
- **프로브 `preview_panel_probe -- fade`(새 모드)** — `convert_to_key_panel` 로 바꾼 빈 창(`converted`)과, 바꾼 뒤 `animationBehavior` 만 기본값으로 되돌린 창(`default`)을 번갈아 다섯 번씩 띄우고 내린다. 런 루프를 1ms 씩 돌리며 윈도 서버가 보는 알파(`CGWindowListCopyWindowInfo` 의 `kCGWindowAlpha`)와 화면 목록(`window::on_screen`)을 본다. 키 윈도로 만들지 않는다. `flags` 모드도 `converted: animation_behavior=` 를 적는다.

### 프로브로 잰 것

`cargo run -p talkloft-app --example preview_panel_probe -- fade` 를 고치기 전·뒤, 설정 줄을 뺀 채로 돌렸다.

| 창 | 닫을 때 알파가 1 밑으로 | 알파 0 | 화면 목록에서 빠짐 | 띄울 때 가장 낮은 알파 |
| --- | --- | --- | --- | --- |
| 기본값(`default`, 고치기 전 `converted` 포함) | 6~15ms | 216~229ms | 260~273ms | 1.00 |
| None(고친 `converted`) | 내려가지 않음 | - | 7~14ms | 1.00 |

- 앱 확인의 264~278ms 와 프로브 기본값의 260~273ms 가 맞는다. 페이드 길이는 앱(5ms 마다) 약 170ms, 프로브(1ms 마다) 약 210ms 로 다르다. 재는 간격과 창(웹뷰 유무·키 윈도 여부)의 차이로 본다.
- **여는 쪽은 바뀌지 않는다.** 두 창 모두 화면 목록에 오른 순간 알파가 이미 1 이고, 오르는 데 8~20ms 로 같다. 기본값에서도 띄울 때 페이드가 없었다.

### 시험

- **단위 시험은 더하지 못했다.** `animationBehavior` 를 보려면 실제 `NSWindow` 가 있어야 하고, 창은 메인 스레드에서만 만들 수 있다. `cargo test` 는 시험을 메인 스레드가 아닌 스레드에서 돌린다. 상수 하나를 비교하는 시험은 구분력이 없어 두지 않았다.
- 대신 프로브가 잡는다. `convert_to_key_panel` 의 설정 줄을 빼고 돌리면 `converted: animation_behavior=0` 이고 `converted` 의 빠짐이 260~268ms 로 돌아간다. 원본을 스크래치 복사본으로 되돌리고 `cmp` 로 같은지 확인했다.

### 검증

- `cargo fmt --all --check`: 통과
- `cargo clippy --workspace --all-targets -- -D warnings`: 통과(`--all-features` 없이)
- `cargo test --workspace --no-fail-fast`: 1680 통과, 0 실패, 56 무시. `paste::macos` 5개 실행
- UI `pnpm test`: 153 통과, 0 실패. `pnpm typecheck`·`pnpm lint`: 통과

### 바뀐 파일

- `apps/desktop/src-tauri/src/shell/preview_panel.rs`, `apps/desktop/src-tauri/examples/preview_panel_probe.rs`
- `docs/adr/d-64-preview-panel-closes-without-animation.md`(새), `docs/adr/d-63-keys-after-the-preview-panel-leaves-the-screen.md`(상태 줄), `docs/adr/readme.md`(머리 문단·D-63 행·D-64 행), `docs/guides/design/floating-ui.md`(관련 결정·「미리보기 패널」), `docs/guides/manual-check.md`(「선택 텍스트 (맥락: 복사 키 대체)」), 이 문서(「앱 확인에서 볼 것」의 `waited_ms` 기대값, 이 절)

### 앱 확인에서 볼 것

- 앱을 띄울 때 로그 `preview panel converted` 가 `animation_behavior=2` 다.
- 미리보기에서 `Enter` 하면 패널이 페이드 없이 바로 사라진다. 로그 `preview panel off screen before the keys` 의 `waited_ms` 가 수 ms~수십 ms 다(200ms 를 넘기면 페이드가 돈 것이다).
- 패널이 뜰 때의 모습은 고치기 전과 같다.
- 녹음 알약의 뜨고 지는 모습은 고치기 전과 같다.
- D-63 확인(VS Code 선택 → 미리보기 `Enter` 열 번 이상, 매번 선택 뒤에 결과)도 다시 본다. 패널이 빨리 빠지는 만큼 키가 일찍 나가므로, 화면 목록에서 빠진 것과 키 포커스가 넘어간 것이 같은 순간인지(D-63 「대가」 셋째 줄)가 다시 걸릴 수 있다.

## D-64 병합 뒤 실제 앱 확인 (2026-11-16)

main `316769f` 빌드로 봤다. 앱 로그에 `animation_behavior=2`(None).

- **VS Code 선택 → 미리보기에서 바로 `Enter`: 15회 중 15회 통과**(설정 창을 열어 둔 3회 포함, `Enter` 까지 0~2초). 매회 파일을 저장해 읽어 선택이 남고 결과가 바로 뒤에 붙은 것을 봤다. `keys held` 는 없었다.
- **TextEdit 회귀: 3회 중 3회 통과.**
- **`waited_ms` 는 8~22ms** 로 D-64 의 기대(수 ms~수십 ms) 안이다. 앱 밖에서 패널 알파를 5ms 마다 재 보니 1.00 에서 중간값 없이 바로 화면 목록에서 빠졌고(닫은 뒤 10~47ms), 다시 뜬 회차는 없었다. 스크린숏에서도 흐린 단계 없이 사라졌다.
- 프로브 측정 범위(리뷰어 재측정 기본값 258.8~266.0ms, None 7.4~11.7ms)는 구현자의 260~273ms·7~14ms 와 결론이 같다.
