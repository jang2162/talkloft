# D-64 미리보기 패널은 닫을 때 애니메이션 없이 바로 내린다

- 상태: 확정 (2026-11-16). 사용자 결정. [D-63](d-63-keys-after-the-preview-panel-leaves-the-screen.md)을 보완한다(패널이 화면 목록에서 빠지기까지 걸리는 시간). [D-92](d-92-preview-editor-voice-edits.md)로 일부 대체(녹음 알약도 닫힘 애니메이션을 끔).
- 설계: [docs/guides/design/floating-ui.md](../guides/design/floating-ui.md) 「미리보기 패널」

## 결정

- macOS 미리보기 패널의 `NSWindow.animationBehavior` 를 `NSWindowAnimationBehaviorNone` 으로 둔다. 패널을 활성화되지 않는 키 패널로 바꿀 때(`convert_to_key_panel`) 한 번 둔다. `orderOut` 은 페이드 없이 패널을 바로 내린다.
- 띄울 때도 AppKit 자동 애니메이션이 없다. 기본값에서도 띄울 때 페이드가 없었으므로 띄우는 모습은 같다.
- 녹음 알약 창은 바꾸지 않는다.
- D-63 의 화면 목록 확인(5ms 마다, 상한 0.5초)과 상한을 넘겼을 때의 키 붙잡기는 그대로 둔다.
- 앱 로그 `preview panel converted` 에 `animation_behavior` 를 남긴다(`2` 가 None, `0` 이 기본값).

## 근거

- **닫힘 페이드가 D-63 의 기다림을 늘린다.** `animationBehavior` 가 기본값이면 AppKit 이 창 모양을 보고 자동 애니메이션을 고르고, 이 패널에는 `orderOut` 에 페이드가 걸린다. 윈도 서버가 보는 패널 알파가 닫은 직후부터 0 까지 떨어지고, 그 뒤에야 화면 목록에서 빠진다. D-63 은 빠질 때까지 키를 붙잡으므로 미리보기 입력이 매번 그만큼 늦고, 0.5초 상한의 여유도 그만큼 줄어든다.
- **잰 값.**
  - 실제 앱(웹뷰를 품은 패널, 패널 창의 알파를 5ms 마다): 페이드 약 170ms, 닫은 뒤 화면 목록에서 빠지기까지 264~278ms. 상한까지 여유는 약 230ms 다. 앱 밖에서 패널 창 번호로 `CGWindowListCopyWindowInfo(kCGWindowListOptionIncludingWindow)` 의 `kCGWindowAlpha` 와 `CGWindowListCreate(OnScreenOnly)` 를 읽어 다시 잴 수 있다. 끈 뒤에는 앱 로그 `preview panel off screen before the keys` 의 `waited_ms` 가 같은 시간이다.
  - 프로브(`cargo run -p talkloft-app --example preview_panel_probe -- fade`, 같은 두 값을 1ms 마다): 기본값 창은 알파가 닫은 뒤 6~15ms 에 1 밑으로 내려가 216~229ms 에 0 이 되고, 260~273ms 에 화면 목록에서 빠진다. 끈 창(`converted`)은 알파가 1 밑으로 내려가는 일 없이 7~14ms 에 빠진다. 프로브는 1ms 마다 런 루프를 돌리므로 그 몫이 들어 있다.
  - 두 측정의 페이드 길이가 다른 것(약 170ms 와 약 210ms)은 재는 간격과 창의 차이로 본다. 빠지기까지의 시간은 둘이 맞는다.
- **D-63 근거의 「보통 수 ms」는 맞지 않았다.** D-63 은 패널이 메인 런 루프가 한 번 돌면 내려간다고 봤다. 기본값에서는 닫힘 페이드가 끝난 뒤에야 내려간다. 애니메이션을 끄면 런 루프가 돌면 내려가는 쪽이 되어, 기다리는 시간은 수 ms~수십 ms 다(메인 스레드가 바쁘면 더 길다).
- **띄우는 쪽은 바뀌지 않는다.** 프로브에서 기본값 창과 끈 창 모두 화면 목록에 오른 순간 알파가 이미 1 이고(`min_alpha=1.00`), 오르는 데 걸린 시간(8~20ms)도 같다.
- **`animationBehavior` 를 고른 까닭.** 그 창의 AppKit 자동 애니메이션을 끄는 공개 속성이다. 패널을 만들 때 한 번 두면 닫는 자리(`hide`)를 고칠 것이 없다.

## 검토한 대안

- **0.5초 상한을 늘린다.** 실패는 줄지만 입력이 매번 늦는 것은 그대로다.
- **화면 목록 대신 알파가 0 이 된 것을 본다.** 줄이는 것은 페이드 뒤의 40~90ms 뿐이다. 키 포커스가 넘어갔다고 보는 기준(D-63)도 흔들린다.
- **닫기 직전에 `alphaValue` 를 0 으로 두거나 `NSAnimationContext` 의 길이를 0 으로 두고 `orderOut` 한다.** AppKit 이 닫힘 페이드를 어느 경로로 돌리는지에 기대야 한다. `animationBehavior` 는 그것을 끄라고 둔 속성이다.

## 대가

- 패널이 서서히 사라지지 않고 바로 사라진다.
- 패널에 걸리던 다른 AppKit 자동 애니메이션이 있었다면 함께 꺼진다. 띄울 때는 기본값에서도 없었다.
- `cargo test` 로는 이 설정을 볼 수 없다(메인 스레드 창이 필요하다). 프로브 `fade`·`flags` 의 `converted` 줄과 앱 로그 `animation_behavior=2` 로 본다.
- 프로브의 창은 같은 클래스 변환을 한 빈 창이고 키 윈도로 만들지 않는다. 웹뷰를 품고 키 윈도가 된 실제 패널에서 같은지는 앱 확인으로 본다.

## 확인할 것

- [manual-check.md](../guides/manual-check.md) 「선택 텍스트 (맥락: 복사 키 대체)」의 「패널이 내려간 뒤에 키」: 닫을 때 패널이 페이드 없이 바로 사라지고, 로그 `preview panel off screen before the keys` 의 `waited_ms` 가 수 ms~수십 ms 다. 앱을 띄울 때의 로그 `preview panel converted` 가 `animation_behavior=2` 다.
