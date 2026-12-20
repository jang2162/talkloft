# D-38 macOS 녹음 알약과 다른 앱의 전체 화면

- 상태: 확정 (2026-10-25), [D-88](d-88-reopen-opens-settings.md)에서 보완 (2026-12-18). [D-19](d-19-floating-ui.md)(녹음 알약 창의 종류)·[D-11](d-11-text-insertion.md)(녹음 표시 창이 포커스를 빼앗지 않는 방식)을 보완한다. [D-92](d-92-preview-editor-voice-edits.md)로 일부 대체(녹음 알약은 활성화하지 않는 `NSPanel` 이고 녹음 중 클릭을 받음).
- 설계: [docs/guides/design/floating-ui.md](../guides/design/floating-ui.md) 「포커스 처리」·「위치」, [docs/guides/design/text-insertion.md](../guides/design/text-insertion.md) 「포커스 앱 감지」

## 결정

- macOS 앱의 활성화 정책은 늘 Accessory다. 두 곳에 건다. 하나만으로는 안 된다.
    - 번들 `Info.plist`의 `LSUIElement` = 참. 실행 전에 적용돼 시작할 때 Dock 아이콘이 잠깐도 보이지 않는다.
    - 이벤트 루프를 돌리기 전(`App::run` 앞)에 `set_activation_policy(Accessory)`. 창 라이브러리(tao 0.37)는 실행 직후(`applicationDidFinishLaunching`) 정책을 다시 적용하고 기본값이 Regular라, 이것이 없으면 `LSUIElement`를 덮어쓴다. `setup` 안에서 걸면 tao가 Regular를 적용한 뒤에 바뀌어 그 사이 Dock 아이콘이 보인다.
- 녹음 알약은 창을 만든 직후 `collectionBehavior`에 `CanJoinAllSpaces | FullScreenAuxiliary`를 켠다. 셋 중 하나만 줄 수 있는 전체 화면 플래그라 `FullScreenPrimary`·`FullScreenNone`은 끈다. 창 레벨은 `NSScreenSaverWindowLevel`(1000)로 올린다.
- 알약은 여전히 활성화하지 않는다. 키·메인 창이 될 수 없는 일반 창(`focusable(false)`)을 `orderFrontRegardless`로만 띄우고, 커서 이벤트를 무시한다.
- 사람이 연 창(트레이 「설정 열기」·「기록」·준비 상태, `fix_last` 편집 창, 첫 실행 안내, 시작 오류 창)은 열 때 `set_focus`로 앱을 활성화해 앞으로 가져온다. 이미 열린 창이든 새로 만든 창이든 같다. Accessory 앱은 트레이 메뉴를 눌러도 활성화되지 않고 창 라이브러리는 새 창을 키 창으로만 만들어, 이것이 없으면 새 창이 다른 앱 창 뒤에 뜬다.
- 키 입력을 받는 미리보기 패널(5단계)은 그때 nonactivating `NSPanel`로 만든다. 1단계 녹음 알약은 키 입력을 받지 않아 `NSPanel`로 바꾸지 않는다.
- Windows는 바뀌지 않는다(알약은 `WS_EX_NOACTIVATE` + `SW_SHOWNOACTIVATE`).

## 근거

- 일반 창에 `CanJoinAllSpaces`만 켠 알약은 다른 앱이 전체 화면으로 도는 Space 위에 보이지 않았다.
- macOS 10.14부터 Regular 앱의 창은 다른 앱의 전체 화면 Space 위에 올라가지 않는다.
    - 애플 DTS 답변([개발자 포럼 826308](https://developer.apple.com/forums/thread/826308)): 「macOS doesn't layer regular foreground apps above other apps' full-screen Spaces」. 처방은 Accessory 정책이고, 창 레벨은 `.floating`(3)·`.statusBar`(25)가 다른 앱의 전체 화면 콘텐츠 아래라 `.screenSaver`(1000)가 필요하다고 했다. 앞으로 올릴 때 앱을 활성화하는 일반 창은 전체 화면 앱을 Space에서 빼낼 수 있다며 nonactivating `NSPanel`도 권했다.
    - Electron `NativeWindowMac::SetVisibleOnAllWorkspaces`([소스](https://github.com/electron/electron/blob/main/shell/browser/native_window_mac.mm)): 「Apple changed the underlying functionality of NSWindows starting with 10.14 to disallow NSWindows from floating on top of fullscreen apps」라며 Dock을 숨기고(UIElement로 전환) `CanJoinAllSpaces`·`FullScreenAuxiliary`를 켠다. `NSPanel`도, 창 레벨 변경도 쓰지 않는다.
    - AppKit 문서 [`fullScreenAuxiliary`](https://developer.apple.com/documentation/appkit/nswindow/collectionbehavior-swift.struct): 「The window displays on the same space as the full screen window」.
- 창 레벨은 근거가 갈린다(DTS는 1000, Electron은 그대로). 높은 쪽을 골라 수동 확인 한 번으로 판정했다. 이 결정의 빌드로 다른 앱의 전체 화면 Space 위에 알약이 보이는 것을 사람이 확인했다.
- DTS가 `NSPanel`을 권한 이유는 앞으로 올릴 때의 활성화다. 알약은 `orderFrontRegardless`로 띄워 앱을 활성화하지 않으므로 그 이유를 피해 간다. 전체 화면 위 표시도 `NSPanel` 없이 확인됐다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| 지금 창에 `FullScreenAuxiliary`만 더한다 | Regular 앱이면 그 플래그가 있어도 다른 앱의 전체 화면 위에 올라가지 않는다(DTS·Electron 공통) |
| 설정 창이 열려 있을 때만 Regular로 바꾼다 | 녹음은 설정 창이 열려 있을 때도 한다. 그동안 알약이 다시 전체 화면 위에서 사라진다. Electron 문서도 정책을 바꿀 때마다 창과 Dock이 잠깐 숨는다고 적었다 |
| 지금 `NSPanel`로 바꾼다(새 의존성 `tauri-nspanel`) | 1단계 알약은 키 입력을 받지 않아 일반 창으로 포커스를 지킨다. Accessory 정책 + 레벨로 전체 화면 표시가 확인됐다. 키 입력이 필요한 미리보기 패널(5단계) 때 들인다 |
| 창 레벨을 25(`NSStatusWindowLevel`)나 101(팝업 메뉴)로 둔다 | DTS가 25까지는 다른 앱의 전체 화면 콘텐츠 아래라고 했고, 25와 1000 사이 값이 충분하다는 근거가 없다 |

## 대가

- Dock 아이콘, 앱 메뉴 막대, Cmd+Tab 목록의 Talkloft 항목이 없다. 앱에 들어가는 길은 트레이 아이콘이다.
- 메뉴 막대가 보이지 않아도 Tauri 기본 메뉴는 남아 있어, 설정 창 입력 칸의 Cmd+A·C·X·V·Z는 그 Edit 항목의 키 등가로 받는다고 본다(아래 「확인할 것」).
- 창 레벨 1000의 부작용: 알약이 보이는 동안(녹음 중과 알림이 떠 있는 몇 초) 메뉴 막대·Dock·시스템 모달·인증·암호 대화 상자·알림 배너 위에 그려져 그 위를 가린다. 대체 위치(활성 화면 아래쪽 가운데)는 Dock과 겹친다. 커서 이벤트는 무시하므로 아래 창의 클릭은 막지 않는다. 잠금 화면보다는 낮고, 화면 보호기와는 같은 레벨이다.
- `tauri dev`처럼 번들 없이 띄우면 `Info.plist`가 없어 시작할 때 Dock 아이콘이 잠깐 보일 수 있다. 수동 확인은 번들로 한다.

## 확인할 것

- [수동 확인](../guides/manual-check.md)에서 아직 결과를 받지 않은 줄:
    - 「녹음 알약 (전체 화면 Space)」의 나머지: 전체 화면 앱에서 받아쓴 텍스트가 그 앱에 입력되는지(알약이 포커스를 빼앗지 않는지), 알약이 무엇을 가리는지, 일반 데스크톱에서 예전처럼 보이는지(「녹음 알약」·「녹음 알약 (캐럿 위치)」).
    - 「Dock 아이콘 없음」(시작할 때와 「앱 다시 시작」 뒤).
    - 「트레이로 연 창이 앞으로 옴」. macOS 14부터의 협조적 활성화에서 `activateIgnoringOtherApps`가 거절되는지는 코드로 확정하지 못했다.
    - 「설정 창 복사·붙여넣기」.
- 배선은 시험이 잡지 못한다. 알약 생성 때의 `collectionBehavior`·창 레벨 적용, `run` 앞의 `set_activation_policy`, 새 창의 `set_focus`를 하나씩 지워도 시험이 모두 통과한다. 시험은 값(플래그 계산, 레벨 상수, 정책 상수, `Info.plist`의 `LSUIElement`)만 본다. 그래서 앱 로그 두 줄과 수동 확인이 보증이다.
    - `app activation policy` 줄의 `activation_policy`가 `accessory`.
    - `pill collection behavior` 줄의 `collection_behavior`에 `0x1`(`CanJoinAllSpaces`)·`0x100`(`FullScreenAuxiliary`) 비트가 켜져 있고 `window_level`이 `1000`. 경고 `pill collection behavior not set`이 있으면 적용되지 않은 것이다.
- 미리보기 패널(5단계)을 `NSPanel`로 만들 때 녹음 알약도 같은 패널로 옮길지 다시 본다.
