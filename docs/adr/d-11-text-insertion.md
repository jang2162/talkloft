# D-11 OS별 텍스트 입력과 포커스 앱 감지

- 상태: 확정 (2026-10-09). [D-31](d-31-hotkeys-paste-behavior.md)에서 보완(앞 붙여넣기 대기 상한, 게시 직후 취소). [D-38](d-38-macos-accessory-pill-full-screen.md)에서 보완(macOS 녹음 표시 창은 활성화하지 않는 일반 창 + Accessory 정책)
- 설계: [docs/guides/design/text-insertion.md](../guides/design/text-insertion.md)

## 결정

- 포커스 앱은 녹음을 시작할 때 한 번 읽는다. macOS는 번들 ID(`NSWorkspace`)와 접근성 API 창 제목, Windows는 실행 파일 이름(`GetForegroundWindow`)과 창 제목을 쓴다.
- 입력은 클립보드 붙여넣기(macOS Cmd+V, Windows Ctrl+V)로 한다. 한 글자씩 입력하는 방식은 한글 입력기와 충돌할 수 있어 쓰지 않는다.
- 클립보드는 고정 지연이 아니라 대상 앱의 읽기 영수증을 받은 뒤 복원한다(Handy `paste_tx` 방식). 사용자가 그 사이 다른 것을 복사했으면 복원하지 않는다.
- 처리가 끝났을 때 포커스 앱이 시작 때와 다르면 붙여넣지 않고 클립보드에만 남긴 뒤 알린다. 프로필에서 바꿀 수 있다.
- 받아쓴 텍스트는 클립보드 관리자와 Windows 클립보드 기록에 남지 않게 표시한다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| 고정 지연 뒤 클립보드 복원 (VoiceInk, Handy 기본) | 대상 앱이 늦게 읽으면 옛 클립보드 내용이 붙여넣어짐 |
| 키 입력으로 한 글자씩 입력 | 한글 입력기 조합과 충돌, 긴 텍스트에서 느림 |
| 포커스가 바뀌어도 지금 앱에 붙여넣기 (VoiceInk 방식) | 엉뚱한 앱(메신저 등)에 텍스트가 들어갈 위험 |

## 검증할 것

- Handy에서 `paste_tx`는 아직 디버그 설정으로만 켜져 있다. 주요 대상 앱(터미널, VS Code·Cursor, Slack, 브라우저, 메일)에서 두 OS 모두 영수증이 오는지 확인하고, 안 되는 앱은 `restore: fixed_delay`로 설정한다.
