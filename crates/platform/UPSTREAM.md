# UPSTREAM — Handy `paste_tx`, `secure_input`

`src/paste/`와 `src/secure_input.rs`는 Handy의 영수증 붙여넣기와 Secure Input 대체 등록 코드를 가져온 것이다(D-04, workspace.md 「가져온 코드 관리」).

| 항목 | 값 |
| --- | --- |
| 원본 저장소 | <https://github.com/cjpais/Handy> |
| 원본 커밋 | `48a3d8e9ee456c1c6a3b7223779271c457890b4d` (커밋 일자 2026-10-10, audio·engine과 같은 커밋) |
| 가져온 날짜 | 2026-10-14 |
| 라이선스 | MIT, Copyright (c) 2025 CJ Pais. 전문은 저장소 루트 `THIRD_PARTY_NOTICES.md` 「Handy」 절 |

| 원본 경로 (`src-tauri/src/`) | 옮긴 곳 |
| --- | --- |
| `paste_tx/mod.rs`, `paste_tx/macos.rs`, `paste_tx/windows.rs` | `src/paste/mod.rs`, `src/paste/macos.rs`, `src/paste/windows.rs` |
| `secure_input.rs` | `src/secure_input.rs` |
| `input.rs`의 `send_paste_ctrl_v`와 macOS `command_v_key`(배열에 맞는 Cmd+V 키 찾기), `clipboard.rs`의 `send_return_key`(Enter만) | `src/paste/chord.rs` |

`paste_tx/`와 `secure_input.rs`를 가져온 그대로의 사본은 처음 넣은 커밋(`Import Handy paste_tx and secure_input verbatim at 48a3d8e`)에 있다. talkloft가 바꾼 것은 그 커밋과의 diff로 본다. `chord.rs`는 원본 두 파일에서 함수 몇 개만 떼어 온 것이라 그대로의 사본을 따로 두지 않았다. 원본과는 아래 「상류 변경 확인」의 경로로 비교한다.

```sh
git log --format=%H -1 --grep 'Import Handy paste_tx and secure_input verbatim' -- crates/platform/src
git diff <위 해시> -- crates/platform/src/paste crates/platform/src/secure_input.rs
```

## 가져오지 않은 것

| 원본 | 이유 |
| --- | --- |
| `secure_input.rs`의 Tauri 명령(`get_secure_input_status`, `run_keyboard_diagnostic`), specta 타입, 트레이·이벤트 발행, Tauri 관리 상태 | platform은 Tauri에 의존하지 않는다. 상태는 [`FallbackReport`]·[`SecureInputEvent`]로 돌려주고 화면 표시는 데스크톱 앱이 한다 |
| `secure_input.rs`의 키보드 진단(`run_keyboard_diagnostic`)과 `note_recorder_blocked` | Handy 디버그 창과 단축키 녹화 UI용이다. talkloft 설계에 해당 화면이 없다 |
| `input.rs`의 `paste_text_direct`, `send_paste_shift_insert` 등 나머지 | 한 글자씩 입력은 쓰지 않는다(D-11). 다른 붙여넣기 키는 프로필 `output.paste_keys`로 고른다 |
| `clipboard.rs`의 고정 지연 붙여넣기(`paste_via_clipboard`) | 기본은 영수증 복원이다. `restore: fixed_delay`는 `paste/`의 같은 트랜잭션 안에서 처리한다(아래) |

## talkloft가 바꾼 것

| 파일 | 바꾼 것 | 이유 |
| --- | --- | --- |
| 모든 파일 | 맨 위에 출처·저작권 두 줄 주석 | 원본 파일에는 저작권 주석이 없다. 가져온 코드임을 파일만 열어도 알게 한다(규칙 15) |
| 모든 파일 | `log::` → `tracing::` | 로그는 `tracing` 하나(workspace.md 「공통 규칙」). 남기는 값은 changeCount·시간·결정뿐이고 텍스트·클립보드 내용은 남기지 않는다(logging.md) |
| `paste/macos.rs` | Tauri `AppHandle::run_on_main_thread` → [`MainThread`] trait | platform은 Tauri에 의존하지 않는다. 이미 메인 스레드에서 불리면 바로 실행해 스스로를 기다리는 교착을 막는다 |
| `paste/macos.rs` | 이전 클립보드 저장을 Tauri 클립보드 플러그인(텍스트 아니면 이미지 하나) → `NSPasteboard`의 모든 항목·모든 형식 저장·복원 | text-insertion.md 「붙여넣기」 1단계 「모든 형식째 저장」. Windows 쪽은 원래 모든 형식을 저장한다. 형식 하나가 64 MB를 넘으면 건너뛴다(Windows와 같은 한도) |
| `paste/macos.rs`, `paste/windows.rs` | Tauri `EnigoState` → 크레이트 안의 `EnigoSlot`(처음 쓸 때 만듦, 권한 요청 창을 띄우지 않는 설정) | 위와 같음. 권한을 언제 물을지는 첫 실행 안내가 정한다 |
| `paste/mod.rs` 외 | 정산 판단(Enter를 보낼지, 복원할지)을 `plan_settle`로 떼어 두 OS가 같이 쓴다 | 규칙 7(영수증 뒤, 아직 우리 것일 때만 복원)을 클립보드 없이 시험하기 위해서다 |
| `paste/mod.rs` 외 | 정산 결과 `PasteSettlement`(영수증 여부, Enter, 복원 결과)를 채널로 돌려준다(`PasteInFlight`) | 영수증이 오지 않은 발화를 기록에 `insert_unconfirmed`로 남겨야 한다(text-insertion.md) |
| `paste/mod.rs` 외 | `restore: fixed_delay` 추가: 약속 대신 텍스트를 바로 올리고 `FIXED_RESTORE_DELAY`(1초) 뒤 복원. Enter는 지연 뒤에 보낸다 | D-11 「영수증이 안 오는 앱은 fixed_delay」. 약속을 제대로 읽지 못하는 앱이 대상이라 바로 올린다 |
| `paste/macos.rs`, `paste/windows.rs` | `ClipboardHandling::CopyToClipboard`(정산 때 텍스트를 표시 없이 남김)를 걷고, 클립보드에만 남기는 길 `copy_concealed`를 따로 둠 | talkloft에는 그 설정이 없다. 포커스가 바뀌었을 때 클립보드에 남기는 텍스트도 기록 제외 표시를 단다(D-11) |
| `paste/mod.rs`, `paste/macos.rs`, `paste/windows.rs` | `Paster::copy_to_clipboard_marked`(쓴 뒤의 `changeCount`·클립보드 순번 `ClipboardMark` 를 돌려줌)와 `Paster::clear_if_unchanged`(그 뒤 아무것도 쓰지 않았을 때만 비움)를 더함. 둘 다 붙여넣기 거래 잠금을 지난다 | 동기화 연결 코드(동기화 키가 든다, D-71)를 복사한 뒤 시간이 지나면 지운다. 더 새 복사는 건드리지 않는 규칙이 붙여넣기 복원과 같다 |
| `paste/macos.rs`, `paste/windows.rs` | Enter 키 종류 설정(`AutoSubmitKey`) 제거, Enter만 | 프로필 설정은 `output.press_enter` 하나다 |
| `paste/macos.rs` | Objective-C 클래스 이름 `HandyPasteProvider` → `TalkloftPasteProvider`, Windows 창 클래스 `HandyPasteTxWindow` → `TalkloftPasteTxWindow` | 프로세스 전역 이름이라 출처와 섞이지 않게 한다 |
| `paste/windows.rs` | 앞 트랜잭션을 정리할 때(`flush_pending`)도 같은 정산 함수를 쓰고, 정리된 쪽 타이머는 다시 정산하지 않고 끝낸다 | 정산 보고를 한 번만 보내기 위해서다 |
| `paste/windows.rs` | 포인터 비교를 `std::ptr::eq`로 | 워크스페이스 clippy(`-D warnings`) |
| `paste/mod.rs`, `paste/macos.rs`, `paste/windows.rs` | 한 트랜잭션을 `PasteTx` 단계(게시 → 키 → 대기)로 나누고 `drive`가 순서를 정한다. **붙여넣기 키를 보내지 못하면 이전 클립보드를 복원하지 않고** 텍스트를 바로(기록 제외 표시와 함께) 남긴 뒤 `PasteError::ChordFailed`를 돌려준다. 그래서 `TxState.injection_failed`와 `FAILED_INJECTION_TIMEOUT`의 짧은 복원 길은 talkloft에서 타지 않는다 | Handy는 키 입력 실패 0.5초 뒤 복원해, 텍스트가 대상 앱에도 클립보드에도 남지 않았다(규칙 10). Windows UIPI가 `SendInput`을 막을 때 이 길로 간다. 시험 `failed_chord_leaves_the_text_instead_of_restoring` |
| `paste/windows.rs` | `set_unicode_text`가 실패를 `Err`로 돌려주고, 바로 쓰는 게시·클립보드에만 남기기는 숨은 창을 소유자로 클립보드를 연다(`write_concealed`) | 실패를 삼키면 클립보드를 비운 채 성공으로 보고했다. 소유자가 NULL이면 `EmptyClipboard` 뒤 `SetClipboardData`가 실패한다고 문서에 있다 |
| `paste/chord.rs` | 프로필 `output.paste_keys`(예 `ctrl+shift+v`)를 보내는 `PasteChord::Custom` 추가. 글자·숫자·스페이스·(Windows) Insert만 받는다 | Handy의 붙여넣기 방법 선택(`PasteMethod`)을 talkloft 설정으로 바꿨다 |
| `secure_input.rs` | Tauri 단축키 대체 등록 → [`FallbackRegistrar`] trait, Handy 설정의 단축키 목록 → config `RegisteredHotkey` | workspace.md 「가져온 코드 관리」 「Tauri 단축키 대체 등록 부분을 trait으로 분리」 |
| `secure_input.rs` | 감시 스레드의 상태 전이를 `SustainTracker`로 떼어 시각을 넘겨받게 함 | 3초 유지 경계를 OS 없이 시험하기 위해서다 |
| `secure_input.rs` | Handy 전용 조건(`transcribe_with_post_process`, 키보드 구현 선택) 제거 | talkloft에 없는 설정이다 |
| `paste/mod.rs`, `paste/macos.rs`, `paste/windows.rs` | 붙여넣기 거래를 프로세스 전체에서 하나씩 돌린다(`TxGate`). 다음 붙여넣기와 클립보드에만 남기기는 앞 거래가 정산(영수증 대기·Enter·복원)을 마칠 때까지 기다린다. 잠금 허가는 정산 보고(`Reporter`)와 함께 다니다 정산을 보낼 때(또는 거래가 버려질 때) 풀린다. `GATE_WAIT_LIMIT`(10초)를 넘으면 기다리지 않고 들어가고, 그때만 원래의 `flush_pending`이 앞 거래를 정리한다 | Handy는 새 거래가 앞 거래를 영수증 전에 정리(`flush_pending`)해 앞 대상이 옛 클립보드를 붙여넣을 수 있었다. 정리 없이 겹치면 뒤 거래가 앞 발화 텍스트를 「원래 클립보드」로 저장해 사용자가 복사해 둔 것이 사라진다. 시험 `a_second_paste_waits_for_the_first_restore_before_saving_the_clipboard` |
| `paste/mod.rs`, `paste/macos.rs`, `paste/windows.rs` | `PasteGuard`: 잠금을 얻은 뒤 클립보드를 건드리기 전에 취소를 묻고(취소면 `PasteError::Cancelled`, 클립보드 그대로), 이전 클립보드를 저장하고 게시한 뒤 키를 보내기 직전에 포커스를 다시 묻는다. 앱이 바뀌었으면 키를 보내지 않고 텍스트를 클립보드에 남긴다(`PasteError::Withdrawn`) | 규칙 7. 이전 클립보드 저장이 다른 앱의 약속 데이터를 그 자리에서 만들게 해 포커스 확인과 키 사이가 벌어지고, 앞 거래를 기다리는 몇 초 동안 취소나 앱 전환이 생길 수 있다. 시험 `changed_focus_before_the_chord_leaves_the_text_without_pasting`, `cancelled_while_waiting_touches_nothing` |
| `secure_input.rs` | `SecureInputMonitor::start`가 감시 스레드를 띄우지 못하면 `io::Result`로 돌려준다 | Handy는 `.ok()`로 삼켜, 일반 조합 단축키의 대체 등록이 없는 채로 아무 보고 없이 지나갔다 |
| `secure_input.rs` | 대체 경로로 눌린 단축키(`SecureInputFallback::note_edge`)는 더는 필요 없어져도(Secure Input 꺼짐, `cancel` 내림) 뗌이 올 때까지 등록을 내리지 않는다. 그동안 보고(`FallbackReport`)에는 넣지 않는다 | Carbon은 누름을 받은 등록에만 뗌을 보내고 handy-keys는 자기가 본 누름에만 뗌을 낸다. 누른 채 Secure Input이 꺼질 때 등록을 내리면 뗌이 어디에도 오지 않아 push-to-talk 녹음이 끝나지 않는다. 누름은 횟수로 세어, 앞 뗌이 늦게 적히는 사이 다시 누른 키는 마지막 뗌까지 남는다. 시험 `a_held_shadow_outlives_secure_input_until_released`, `a_press_between_a_release_and_its_late_note_keeps_the_shadow` |
| `secure_input.rs` | 바쁠 때만 쓰는 단축키(`cancel`·`preview_once`·`finish_recording`·선택 텍스트 빼기)는 뗌을 기다리는 시간이 필요 없어진 때부터 2초(`HELD_KEY_LIMIT`)까지다. 앱이 `sweep_due` 때에 `sweep`을 부른다. 녹음 단축키에는 한도가 없다. 시각을 받으려고 상태를 바꾸는 함수에 `at`을 더했다 | 뗌 알림을 잃으면 `Enter` 같은 단독 키가 모든 앱에서 막힌 채 남는다. 시험 `a_held_busy_shadow_is_dropped_after_two_seconds`, `the_limit_also_holds_after_secure_input_ends`, `a_held_record_shadow_has_no_limit` |
| `paste/macos.rs` | `settle`은 정산 계획(`plan_settle`)을 정하자마자 `TxState` 잠금을 풀고 Enter·복원을 한다. 잠금이 독이 들었어도 그 값으로 정산하고(경고 한 줄), 이미 정산된 거래는 `debug`로 남긴다. 복원할 페이스트보드를 인자로 받는다(운영은 늘 general). 메인 스레드 정산 작업의 시작·끝을 `debug`로 남긴다 | Handy는 잠금을 바로 풀었는데 talkloft가 정산 판단을 떼면서(`89b2699`) 복원 끝까지 쥐었다. 약속을 걷는 `clearContents`가 같은 스레드에서 제공자의 `pasteboardChangedOwner:`를 동기로 부르고 그 콜백이 같은 잠금을 잡아, 메인 스레드가 스스로를 기다리며 멈췄다(2026-10-18. 그 뒤 `run_on_main_thread` 작업이 모두 멈춘다). 독이 든 잠금에서 그냥 빠지면 보고자(와 순서표)를 쥔 채 남는다. 시험 `restoring_does_not_wait_on_the_ownership_callback`(고유 이름 페이스트보드라 사용자 클립보드는 건드리지 않는다) |
| `paste/mod.rs` | `PasteInFlight::wait`가 정산을 `SETTLE_WAIT_LIMIT`(`RESTORE_TIMEOUT` + `QUIET_PERIOD` + 2초 = 10.2초)까지만 기다리고, 넘으면 경고 한 줄과 함께 「정산 안 됨」(`None`)으로 돌아온다 | 주석은 「최대 8초」를 약속했는데 구현은 `recv()`라 정산이 사라지면 받아쓰기가 영영 끝나지 않았다. 늦은 정산은 그대로 돌아 순서표를 놓고, 끝내 오지 않으면 다음 붙여넣기가 `GATE_WAIT_LIMIT` 뒤 넘겨받는다. 시험 `a_settlement_that_never_comes_ends_the_wait_within_the_limit`, `after_an_unsettled_paste_the_next_one_takes_the_gate` |
| `secure_input.rs` | 감시 스레드 로그에서 Secure Input을 쥔 프로세스 이름을 빼고 pid만 남긴다 | 앱 이름은 트레이에만 보이고 로그에는 남기지 않는다(구현 안내 규칙 3의 취지) |
| `paste/macos.rs` | 붙여넣기·클립보드에만 남기기가 메인 스레드 작업을 `MAIN_THREAD_LIMIT`(5초)까지만 기다린다(`on_main`). 그때까지 시작하지 않은 작업은 거두어 버리고(실린 순서표가 함께 풀린다) `PasteError::Abandoned`, 시작했지만 끝나지 않은 붙여넣기는 정산 채널(`PasteInFlight`)로 넘겨 「확인 안 됨」으로 끝나게 한다 | 시간 제한 없는 `recv()`라 메인 스레드가 멈추면 그 붙여넣기와, 순서표 때문에 뒤 붙여넣기도 영영 기다렸다(2026-10-18 무한 「처리 중」과 같은 계열). 버리지 않으면 메인 스레드가 늦게 돌아왔을 때 실패로 보고한 붙여넣기가 실제로 돈다. 시험 `a_stuck_main_thread_ends_the_wait_and_frees_the_gate`, `a_task_the_main_thread_started_but_did_not_finish_is_reported_still_running` |
| `paste/macos.rs` | 정산이 Enter를 보낸 뒤 복원하기 직전에 changeCount를 다시 보고, 바뀌었으면 복원하지 않는다(`KeptNewerCopy`). Enter 보내기는 `settle`에 닫힘으로 넘긴다 | 규칙 7. 처음 본 뒤 Enter 를 보내는 사이에 복사된 것을 Enter 전에 본 값으로는 모른다. Enter 에 대상 앱이 반응해 복사하는 것은 대개 복원 뒤라 그 복사가 남는다. 닫힘으로 넘겨 실제 키 입력 없이 시험한다. 시험 `a_copy_made_while_sending_enter_is_not_overwritten` |
| `paste/macos.rs` | 정산 대기 스레드가 독이 든 잠금으로 빠지는 두 자리에 경고 한 줄을 남긴다 | Handy는 말없이 빠져, 정산이 다음 붙여넣기의 `flush_pending`(`GATE_WAIT_LIMIT` 뒤)으로 밀린 까닭이 로그에 없었다 |
| `paste/mod.rs` | 시험용 생성자 `PasteInFlight::with_limit`은 `test-support` 기능(다른 크레이트의 dev-dependencies)이나 이 크레이트 시험에서만 보인다 | 공개 API에 시험용 길을 두지 않는다 |
| `secure_input.rs` | Secure Input 이 켜져 있는 동안 매 폴링마다 쥔 프로세스를 다시 찾아, 마지막으로 보낸 것과 다르면 `SecureInputChange::HolderChanged`로 알린다(`HolderWatch`). 찾기는 명령을 띄우지 않고 레지스트리 뿌리의 `IOConsoleUsers`를 IOKit 으로 읽어 pid 를 얻고, 이름은 `proc_pidpath`로 얻는다. 프로세스가 끝났으면 영어 `(process no longer running)` 대신 `HOLDER_GONE`(「이미 끝난 프로세스」)을 이름으로 준다 | Handy는 켜진 순간에만 찾아, 쥔 앱이 바뀌어도 트레이에 옛 이름이 남았다. Handy처럼 `ioreg`·`ps`를 띄우면 뿌리만 읽어도(`ioreg -d 1 -l -w 0`) 조회 한 번에 프로세스 2개·약 12~20 ms 라, 「보안 키보드 입력」을 늘 켜 두는 사용자는 몇 시간씩 매초 프로세스 2개를 띄운다. 직접 읽으면 프로세스 없이 한 번에 약 22 µs 다(Secure Input 을 켜고 50번 조회해 잰 값. 띄운 수는 `PATH` 앞에 기록용 `ioreg`·`ps` 래퍼를 두고 셌다). 이름은 트레이에 그대로 보이므로 한국어 화면 문구로 바꿨다. 시험 `a_new_holder_while_enabled_replaces_the_old_name`, `a_disabled_secure_input_is_not_looked_up`, `the_pid_comes_from_the_first_session_that_has_one`, `a_process_is_named_by_its_binary_until_it_is_gone`, `the_lookup_agrees_with_ioreg_and_ps`(Secure Input 을 세션 전체에 잠깐 켜므로 `--ignored` 로만 돈다). 이름은 실행 파일 경로에서 얻으므로, 심볼릭 링크로 띄웠거나 프로세스 제목을 바꾸는 도구는 `ps -o comm=`과 다른 이름(링크 대상·실제 실행 파일)이 나온다. 쥔 앱으로 잡히는 GUI 앱은 같다. |
| 여러 파일 | 시험 추가, `cargo fmt` 줄바꿈 | |

`paste/`의 영수증 판단(`evaluate`, 조용한 시간 200ms, 시한 8초, 키 입력 실패 시 0.5초, 붙여넣기 키 누름 100ms)과 macOS 약속·Windows 지연 렌더링 방식은 바꾸지 않았다.

## 상류 변경 확인 (분기마다, D-04 운영 원칙)

```sh
git -C <Handy 클론> log --oneline 48a3d8e9ee456c1c6a3b7223779271c457890b4d..origin/main -- \
  src-tauri/src/paste_tx src-tauri/src/secure_input.rs src-tauri/src/input.rs \
  src-tauri/src/clipboard.rs src-tauri/Cargo.toml
```

[`MainThread`]: src/main_thread.rs
[`FallbackReport`]: src/secure_input.rs
[`SecureInputEvent`]: src/secure_input.rs
[`FallbackRegistrar`]: src/secure_input.rs
