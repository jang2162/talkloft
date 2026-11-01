# D-16 녹음 단축키와 프로필

- 상태: 확정 (2026-10-09). [D-28](d-28-profiles-dictionary-stt-timeout.md)(기본 프로필이 없을 때)·[D-31](d-31-hotkeys-paste-behavior.md)(`retry_last` 연타)·[D-36](d-36-settings-recovery-export-typing-keys.md)(늘 등록되는 단축키는 입력 키를 받지 않음)·[D-52](d-52-preview-cancel-keeps-result.md)(`paste_last`·`fix_last`가 미리보기에서 취소한 발화도 고름)에서 보완. Windows 기본 녹음 키 `right_alt`는 D-31로 대체됨
- 설계: [docs/guides/design/hotkeys-profiles.md](../guides/design/hotkeys-profiles.md)

## 결정

VoiceInk 방식을 따른다.

- 녹음 단축키 동작은 `hybrid`(기본), `push_to_talk`, `toggle`, `double_tap` 중 고른다. `hybrid`는 0.5초 이상 누르면 누르는 동안만 녹음하고, 짧게 누르면 다시 누를 때까지 녹음한다.
- 단축키는 일반 조합, 수정 키 단독(좌우 구분), 마우스 버튼을 모두 허용한다. 기본값은 macOS `right_option`, Windows `right_alt`.
- 프로필(VoiceInk의 Mode)마다 전용 단축키, 대상 앱, STT 제공자·언어, LLM 체인·스타일·지시문, 출력 방식을 따로 둔다.
- 프로필 선택 순서: 전용 단축키 → 포커스 앱 매칭 → 기본 프로필.
- 전역 단축키로 `cancel`, `paste_last`, `retry_last`, `fix_last`를 둔다.

## 근거

- VoiceInk에서 실제로 써 본 방식이고, 짧은 말과 긴 말을 단축키 하나로 모두 처리할 수 있다.
- handy-keys가 좌우 구분 수정 키, 누름·뗌 이벤트, 단축키 가로채기를 macOS·Windows에서 지원해 그대로 구현할 수 있다.

## 영향

- 로컬 STT 엔진은 모델 하나만 올려 두므로, 다른 STT 모델을 쓰는 프로필은 녹음 시작 때 모델을 바꿔 올린다. 첫 조각이 로딩 시간만큼 늦어지므로 프로필끼리 모델 공유를 권장한다.
- `retry_last`를 위해 마지막 발화의 오디오 하나를 메모리에만 둔다. 디스크에는 저장하지 않는다.

## 참고

- VoiceInk `RecordingShortcutManager.swift`, `ModeConfig.swift` (main, 2026-10-01)
- [handy-keys README](https://github.com/handy-computer/handy-keys)
