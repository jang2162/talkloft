# D-59 미리보기 패널이 열린 동안 전역 `cancel`을 등록해 패널을 닫는다

- 상태: 확정 (2026-11-11). 사용자 결정(권장안 ①). [D-16](d-16-hotkeys-profiles.md) 「`cancel`은 녹음·처리 중에만 등록」과 [D-51](d-51-preview-editing-scope.md)의 패널 단축키 규칙을 보완한다. 결과의 처리는 [D-52](d-52-preview-cancel-keeps-result.md) 그대로다.
- 설계: [docs/guides/design/floating-ui.md](../guides/design/floating-ui.md) 「포커스 처리」, [docs/guides/design/hotkeys-profiles.md](../guides/design/hotkeys-profiles.md) 「전역 단축키 목록」

## 결정

- 미리보기 패널이 열려 있으면 다른 녹음·처리가 없어도 전역 `cancel` 단축키(기본 `escape`)를 등록한다. 미리보기 `Tab`(녹음 중 이번만 미리보기)은 등록하지 않는다.
- 패널이 열린 동안 전역 `cancel`을 누르면 패널 `Esc`와 같게 닫는다. 결과는 기록에 「취소」(`cancelled`, `final_text` = 패널의 결과)로 남고 `paste_last`로 붙는다(D-52). 다른 녹음·처리는 끊지 않는다.
- 패널의 결정은 한 번만 보낸다. 전역 `cancel`이 등록된 동안은 같은 키의 패널 `Esc`보다 전역 단축키가 먼저 받고, 패널이 닫히기 전에 다시 누르거나 패널 `Esc`가 함께 와도 아무것도 하지 않는다 — 패널 뒤에서 기다리던 다음 발화를 취소하지 않는다.
- 녹음 단축키·`paste_last`·`retry_last`의 거절은 그대로다(녹음 단축키 자리는 B의 다시 말하기에서 다시 정한다).
- 자리: platform 단축키 등록에 단계를 하나 더 둔다. `HotkeyBusy`(`Idle`·`CancelOnly`·`All`)를 `HotkeyRouter::set_busy`·`HotkeyService::set_busy`·`SecureInputFallback::set_busy`(macOS Secure Input 대체 등록)가 받는다. `CancelOnly`는 `cancel`만, `All`은 `cancel`과 미리보기 `Tab`을 등록한다. 단계가 바뀌어도 양쪽에서 등록되는 `cancel`은 내리지 않고 그대로 둔다. 데스크톱 앱은 받아쓰기 상태에서 단계를 정한다(`State::busy_level`: 녹음이나 패널 말고 처리 중인 발화가 있으면 `All`, 패널만 열려 있으면 `CancelOnly`, 아니면 `Idle`). 단축키 목록 바꾸기와 단축키 칸 기록은 `CancelOnly`일 때도 미룬다(`BindingSync`).

## 근거

- 패널이 키를 잃으면(다른 앱을 다녀옴) 클릭하기 전에는 닫을 길이 없고, 그동안 녹음 단축키도 거절된다(2026-11-11 실제 앱 확인에서 관찰). 전역 단축키는 키 윈도와 상관없이 온다.
- 화면에 닫기 단추를 두는 안은 마우스가 필요하다.
- `Tab`을 함께 등록하면 패널 안의 `Tab`(대상 묻기 단추 고르기)과 다른 앱의 `Tab`을 가로챈다. 그래서 단계를 나눈다.

## 검토한 대안

- 위쪽 줄에 닫기 단추(안 ②): 키가 막혀도 동작하지만 마우스가 필요하다. 사용자가 고르지 않았다.
- platform을 고치지 않고 패널이 열릴 때 앱이 미리보기 `Tab`을 뺀 단축키 목록을 다시 넘긴 뒤 바쁨을 켜는 안: 패널마다 등록을 통째로 바꾸고, 녹음 중 미룬 목록(`BindingSync`)과 얽힌다.

## 대가

- 패널이 열려 있는 동안은 `cancel` 키(기본 `escape`)가 다른 앱에서도 잡힌다. 패널을 연 채 다른 앱에서 `Esc`를 누르면 그 앱이 아니라 패널이 닫힌다.
- 패널만 열린 동안에도 단축키 목록 바꾸기와 단축키 칸 기록이 패널이 닫힐 때까지 미뤄진다.

## 확인할 것

- 수동 확인 「미리보기 (전역 `cancel` 로 닫기)」: 패널을 연 채 다른 앱으로 간 뒤 전역 `cancel` → 패널이 닫히고, 기록에 「취소」, `paste_last`로 패널의 결과가 붙는다. 다른 앱에서 `Tab`은 막히지 않는다.
