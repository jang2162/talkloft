# 텍스트 입력과 포커스 앱 감지 (D-11)

- 상태: 확정 (2026-10-09)
- 관련 결정: [D-11](../decisions/D-11-text-insertion.md), [D-16 단축키와 프로필](hotkeys-profiles.md), [D-04 Handy 부품](../decisions/D-04-handy-reuse.md)
- 참고: Handy `paste_tx`, `secure_input` (main, 2026-10-08), VoiceInk `CursorPaster`, `ActiveWindowService` (main, 2026-10-01)

녹음을 시작할 때 포커스 앱을 기록해 프로필을 고르고, 처리가 끝나면 같은 앱이 아직 앞에 있을 때만 클립보드 붙여넣기로 입력한다. 클립보드는 "대상 앱이 실제로 읽었다"는 신호(읽기 영수증)를 받은 뒤 원래 내용으로 되돌린다.

## 흐름

```mermaid
sequenceDiagram
    participant U as 사용자
    participant S as 데스크톱 셸
    participant C as core
    participant T as 대상 앱
    U->>S: 녹음 단축키
    S->>S: 포커스 앱 기록 (앱 ID, 창 제목, 프로세스)
    S->>C: 녹음 시작 (프로필 결정)
    U->>S: 단축키 뗌 / 다시 탭
    C-->>S: 최종 텍스트
    S->>S: 포커스 앱이 시작 때와 같은지 확인
    alt 같은 앱
        S->>S: 클립보드 저장 → 텍스트를 "약속"으로 게시
        S->>T: 붙여넣기 키 (Cmd+V / Ctrl+V)
        T-->>S: 클립보드 읽음 (영수증)
        S->>T: Enter (프로필이 켠 경우)
        S->>S: 조용한 시간 뒤 원래 클립보드 복원
    else 다른 앱이거나 붙여넣을 수 없음
        S->>S: 텍스트를 클립보드에 남기고 알림
    end
```

## 포커스 앱 감지

녹음을 시작하는 순간 한 번 읽는다. 처리 중 계속 감시하지 않는다.

| 항목 | macOS | Windows |
| --- | --- | --- |
| 앱 ID | `NSWorkspace.frontmostApplication.bundleIdentifier` | `GetForegroundWindow` → `GetWindowThreadProcessId` → `QueryFullProcessImageNameW`의 파일 이름 |
| 창 제목 | 접근성 API(`AXFocusedWindow`의 `AXTitle`) | `GetWindowTextW` |
| 같은 앱 판정용 | 프로세스 ID | 창 핸들과 프로세스 ID |
| 필요한 권한 | 창 제목에 접근성 권한 (단축키·붙여넣기에도 필요해 추가 부담 없음) | 없음 |

- 창 제목은 프로필 매칭(`window_title`)에만 쓰고 기록이나 LLM에 보내지 않는다. 기록에는 앱 ID만 남긴다(D-10).
- 녹음 표시 창은 포커스를 빼앗지 않아야 한다. macOS는 활성화되지 않는 패널(Handy의 `tauri-nspanel` 방식), Windows는 `WS_EX_NOACTIVATE` 창을 쓴다.

## 붙여넣기

프로필의 `output.mode`가 `preview`이거나 미리보기가 뜬 경우에는, 사용자가 플로팅 UI에서 입력을 확정한 뒤 아래 과정을 시작한다([D-19](floating-ui.md)).

기본 방식은 클립보드 붙여넣기다. 문자를 한 글자씩 입력하는 방식은 한글 입력기가 켜져 있을 때 조합이 깨질 수 있어 기본값으로 쓰지 않는다.

1. 현재 클립보드 내용을 모든 형식째 저장한다.
2. 텍스트를 지연 제공 방식으로 게시한다. 실제 데이터 대신 "읽으면 주겠다"는 약속을 올려 두고, 누군가 읽는 순간 OS가 알려 준다.
    - macOS: `declareTypes:owner:` + `pasteboard:provideDataForType:` 콜백
    - Windows: `SetClipboardData(CF_UNICODETEXT, NULL)` + `WM_RENDERFORMAT` 메시지
3. 붙여넣기 키를 보낸다. macOS는 private 이벤트 소스의 `CGEvent`로 Cmd+V(현재 입력 소스를 바꾸지 않음), Windows는 `SendInput`으로 Ctrl+V.
4. 붙여넣기 키를 보낸 뒤에 들어온 읽기만 영수증으로 인정한다. 그 전의 읽기는 클립보드 관리자 같은 제3자다.
5. 마지막 영수증 뒤 200ms 동안 추가 읽기가 없으면 원래 클립보드를 복원한다. 일부 앱(Chromium 계열)은 한 번 붙여넣을 때 여러 번 읽기 때문이다.
6. 영수증이 8초 안에 오지 않으면 그때 복원한다.
7. 복원은 클립보드를 아직 우리가 갖고 있을 때만 한다(macOS `changeCount`, Windows 시퀀스 번호). 그 사이 사용자가 다른 것을 복사했으면 사용자 쪽을 살린다.

이 방식의 실패는 항상 "텍스트가 클립보드에 조금 더 오래 남는 것"이고, "옛 클립보드 내용이 붙여넣어지는 것"은 일어나지 않는다. Handy의 `paste_tx` 모듈이 이 방식을 구현하고 있어 그대로 가져온다(D-04). Handy에서는 아직 디버그 설정으로만 켜져 있으므로, 두 OS에서 앱별로 검증한 뒤 기본값으로 쓴다. 검증에서 문제가 나오는 앱은 고정 지연 복원으로 설정할 수 있게 한다.

클립보드 기록 제외:

- macOS: `org.nspasteboard.TransientType`, `org.nspasteboard.ConcealedType` 형식을 함께 올려 클립보드 관리자(Maccy 등)가 받아쓴 텍스트를 저장하지 않게 한다.
- Windows: `ExcludeClipboardContentFromMonitorProcessing`과 `CanIncludeInClipboardHistory`(값 0) 형식을 함께 올려 Windows 클립보드 기록(Win+V)에 남지 않게 한다.

## Enter 누르기

프로필의 `output.press_enter`가 켜져 있으면, 첫 영수증을 받은 뒤 Enter를 보낸다. 영수증 전에 보내면 붙여넣기보다 Enter가 먼저 처리될 수 있다. 영수증이 오지 않으면 Enter를 보내지 않는다.

## 붙여넣을 수 없는 경우

| 경우 | 동작 |
| --- | --- |
| 포커스 앱이 시작 때와 다름 | 붙여넣지 않고 텍스트를 클립보드에 남긴 뒤 알림. 프로필 `output.on_focus_change: paste`면 지금 앱에 붙여넣음 |
| Windows에서 대상이 관리자 권한 프로세스 | OS가 입력을 막으므로(UIPI) 클립보드에 남기고 알림 |
| macOS 접근성 권한 없음 | 클립보드에 남기고 권한 안내 |
| 영수증이 오지 않음 (붙여넣기를 막는 앱) | 8초 뒤 클립보드를 복원하므로 결과를 잃음. 기록에서 `paste_last`로 다시 붙여넣을 수 있음 |

마지막 경우를 위해 붙여넣기가 확인되지 않은 발화는 기록의 `status`를 `insert_unconfirmed`로 남긴다(D-10의 `status`에 값 추가).

## 프로필별 출력 설정

```yaml
output:
  press_enter: false
  on_focus_change: clipboard   # clipboard | paste
  paste_keys: null             # null이면 OS 기본(Cmd+V / Ctrl+V). 예: ctrl+shift+v
  restore: receipt             # receipt | fixed_delay
```

## 권한과 Secure Input

- macOS 첫 실행 때 마이크와 접근성 권한을 확인하고, 없으면 설정 화면을 연다(handy-keys의 `check_accessibility`, `open_accessibility_settings`).
- macOS에서 비밀번호 칸 등이 Secure Event Input을 켜면 일반 키 조합 단축키가 동작하지 않는다. 수정 키 단독 단축키(기본값 `right_option`)는 영향이 없다. 일반 조합을 쓰는 경우를 위해 Handy `secure_input`의 대체 등록 방식을 가져온다.
- Windows는 별도 권한이 없다.
