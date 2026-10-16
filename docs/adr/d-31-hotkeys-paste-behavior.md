# D-31 Windows 기본 녹음 키, 다시 처리, 붙여넣기 대기와 취소

- 상태: 확정 (2026-10-15). [D-16](d-16-hotkeys-profiles.md)을 보완하고, D-16의 「Windows 기본값 `right_alt`」를 대체한다. [D-11](d-11-text-insertion.md)을 보완한다.
- 설계: [docs/guides/design/hotkeys-profiles.md](../guides/design/hotkeys-profiles.md), [docs/guides/design/text-insertion.md](../guides/design/text-insertion.md) 「붙여넣기」, [docs/guides/design/providers.md](../guides/design/providers.md) 「동시성과 취소」, [docs/guides/design/storage.md](../guides/design/storage.md) 「`utterance`」

## 결정

- Windows 기본 녹음 키는 수정 키 단독이 아닌 조합 `ctrl+alt+space`, `hybrid`로 둔다. 임시 기본값이다.
    - Windows 한국어 키보드에서 오른쪽 Alt가 한/영(VK_HANGUL)으로 들어오는지 먼저 확인한다.
    - 맞으면 handy-keys 상류에 VK_HANGUL·VK_HANJA 지원을 제안한다. 지원이 들어오면 Windows 기본 녹음 키를 다시 정한다.
- `retry_last`로 다시 처리하는 중에 `retry_last`를 또 누르면 무시한다.
- 다시 처리한 발화와 원래 발화는 잇지 않는다. 기록 화면이나 통계가 그 구분을 필요로 할 때 `utterance.retry_of` 열을 더한다.
- 앞 붙여넣기를 10초까지 기다린 뒤에는 기다리지 않고 들어간다(지금 동작).
- 붙여넣기 약속을 게시하기 직전부터 붙여넣기 키를 보낼 때까지(수 ms) 온 취소는 무시하고 붙여넣기를 마친다(지금 동작).

## 근거

- 한국어 배열에서 오른쪽 Alt는 한/영, 오른쪽 Ctrl은 한자 키를 보낼 수 있고 handy-keys의 Windows 키 표에는 둘 다 없다. 맞다면 기본 녹음 키가 동작하지 않는다. `right_ctrl`로 바꾸는 안은 같은 이유로 막힐 가능성이 높다. 수정 키끼리의 조합 중 Ctrl+Windows 키는 Windows 시스템 단축키(가상 데스크톱 전환 등)의 앞부분이라, 녹음 키로 가로채면 그 단축키들이 막힌다. 일반 키 하나가 든 `ctrl+alt+space`는 그런 앞부분이 아니다.
- `retry_last`를 연달아 누르면 같은 오디오를 여러 번 처리해 같은 텍스트가 여러 번 붙고, 오디오 복사본이 누른 횟수만큼 메모리에 쌓인다.
- 잇는 열은 store 마이그레이션이 필요하고, 지금 그 구분을 읽는 화면이 없다.
- 앞 붙여넣기의 정산이 사라지면 받아쓰기가 영영 멈추는 것을 막는 상한이다.
- 게시 뒤에도 취소를 보고 바로 복원하려면 Windows 클립보드 펌프 스레드에 「바로 복원」 경로를 새로 내야 한다. 창은 수 ms다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| Windows 기본을 `right_ctrl`로 | 한자 키(VK_HANJA)로 같은 문제가 날 가능성이 높다 |
| Windows 기본을 `ctrl+cmd`(Ctrl + Windows 키)로 | 위 근거 첫째의 시스템 단축키를 가로챈다 |
| `retry_last` 처리 중 누름을 처리 뒤에 줄 세운다 | 같은 텍스트가 여러 번 붙는 것은 같다 |
| `retry_last` 연타를 지금처럼 그대로 처리한다 | 위 근거 둘째 |
| `utterance.retry_of` 열을 지금 더한다 | 위 근거 셋째 |
| 다시 처리 표시를 `chunks_json` 등 기존 열에 싣는다 | 조회하려면 JSON을 뒤져야 하고 열의 뜻이 섞인다 |
| 앞 붙여넣기를 끝날 때까지 기다린다 | 정산이 사라지면 받아쓰기가 멈춘다 |
| 10초가 지나면 클립보드에만 남긴다 | 앞 붙여넣기가 늦을 뿐인 경우에도 입력을 잃는다 |
| 게시 뒤에도 취소를 보고 바로 복원한다 | 위 근거 다섯째 |

## 확인할 것

- `ctrl+alt+space`를 `hybrid`로 누른 채 말할 때 뗌이 제대로 오는지(Windows 실기).
- AltGr 배열(독일어 등)에서는 Ctrl+Alt가 AltGr로 읽혀 AltGr+Space가 될 수 있다. 한국어 배열은 AltGr를 쓰지 않는다.
