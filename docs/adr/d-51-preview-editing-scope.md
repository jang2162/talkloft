# D-51 미리보기 편집(5단계)의 이번 범위

- 상태: 확정 (2026-11-02). 사용자 결정(패널 기능, 녹음 중 `Tab`, `preview_on_change` 조건, 패널 위치 기억, 프로필 화면의 입력 방식 칸). 작업 나누기는 코디네이터 판단. [D-19](d-19-floating-ui.md)를 보완한다. [D-47](d-47-feature-first-roadmap.md) 순서 3이다. [D-61](d-61-preview-reclean-and-respeak.md)에서 보완(B 작업의 다시 정리·다시 말하기 세부). [D-68](d-68-desktop-ui-redesign.md)에서 보완(패널 키 안내는 키캡 넷과 `?` 겹침, 문장 안 차이 표시). [D-92](d-92-preview-editor-voice-edits.md)로 일부 대체(입력 방식 둘, `Tab` 은 녹음 중에만 등록. 문장 조각 편집을 글 전체 에디터로 바꿈).
- 설계: [docs/guides/design/floating-ui.md](../guides/design/floating-ui.md), [docs/guides/design/config.md](../guides/design/config.md) 「설정 화면: 프로필」

## 결정

- 미리보기 패널은 설계([floating-ui](../guides/design/floating-ui.md) 「미리보기 패널」)의 조작을 모두 만든다: 문장 조각 표시와 원문 펼쳐 보기, 크게 바뀐 조각 표시, `↑` `↓`, `E`·클릭 고치기(한글 입력기), `R` 원문으로, `Delete` 지우기, `⌘E` 전체 편집, `Enter` 입력, `⌘Enter` 입력 후 Enter, `Esc` 취소, `ⓘ` 트레이스 요약, `1`~`9` 다른 프로필로 다시 정리, 다시 말하기(`Space` 길게·녹음 단축키).
- 녹음 중 `Tab`으로 이번 발화만 미리보기로 바꾸는 것을 넣는다. `Tab`은 `cancel`처럼 녹음·처리 중에만 등록한다.
- `preview_on_change`는 설계대로 말투 등급이 바뀌었거나 출력 검사·실패로 폴백했을 때만 미리보기를 띄운다.
- 패널 위치를 앱별로 기억하는 것은 뒤로 넘긴다. 이번에는 커서 아래(넘치면 위)에 펼친다.
- 설정 화면 「프로필」에 입력 방식(`output.mode`: 바로 입력·항상 미리보기·바뀌었을 때만) 칸을 더한다.
- 작업은 둘로 나눈다. A: 패널 창과 포커스, 입력 방식 판정과 `Tab`, 기본 조작·조각 표시·`ⓘ`, 기록(`output_mode`, `preview_ms`, `preview_edit_count`, 수정 로그 `preview_edit`), 프로필 칸. B(A 병합 뒤): `1`~`9` 다시 정리, 다시 말하기.

## 근거

- 사용자 결정(2026-11-02).
- 다시 말하기와 다시 정리는 녹음·정리 흐름을 패널 안에서 다시 부르므로 패널과 기본 흐름이 먼저 있어야 한다. 나누면 같은 파일을 두 워커가 동시에 고치지 않는다.

## 대가

- 패널 위치가 앱마다 기억되지 않아 매번 커서 근처에 뜬다.
