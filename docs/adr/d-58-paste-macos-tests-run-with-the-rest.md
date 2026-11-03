# D-58 `paste::macos` 시험도 전체 시험에서 빼지 않고 돈다

- 상태: 확정 (2026-11-03). 코디네이터 판단(무음 트랙 이월 정리의 「페이스트보드 확인 대기」 결과). [D-53](d-53-two-track-roadmap.md)을 보완한다(「두 트랙이 부딪히지 않게」 둘째 항목을 대체한다. 나머지 항목은 그대로다).
- 설계: [docs/guides/design/workspace.md](../guides/design/workspace.md) 「테스트와 CI」

## 결정

- 전체 시험은 언제나 제외 없이 `cargo test --workspace --no-fail-fast`로 돈다. 음성 트랙이 실제 앱을 확인하는 동안에도 무음 트랙은 `paste::macos`를 빼지 않는다.
- D-53 둘째 항목의 근거 「`paste::macos` 시험은 시스템 공유 페이스트보드를 쓴다」는 틀렸다. 지금 참인 사실은 다음과 같다.
  - 정산을 하는 두 시험(`restoring_does_not_wait_on_the_ownership_callback`, `a_copy_made_while_sending_enter_is_not_overwritten`)은 `NSPasteboard::pasteboardWithUniqueName()`으로 만든 개인 페이스트보드만 쓰고 사용자 클립보드(일반 페이스트보드)를 건드리지 않는다. 나머지 두 시험(`a_stuck_main_thread_ends_the_wait_and_frees_the_gate`, `a_task_the_main_thread_started_but_did_not_finish_is_reported_still_running`)은 페이스트보드를 쓰지 않는다.
  - 개인 페이스트보드도 시스템 페이스트보드 서버(pboard)를 거치고, 시험은 정산이 끝나기를 시간 한도(30초) 안에서 기다린다. 그래서 기계가 아주 바쁘면 늦어질 수는 있다. 두 정산 시험은 시험 전용 잠금으로 차례로 돈다.
- D-53 첫째 항목(무음 트랙은 단축키·클립보드·화면을 건드리는 확인 `registers_real_hotkeys`, `paste_probe`를 하지 않는다)은 그대로다. 그 둘은 실제 단축키·일반 페이스트보드를 쓴다.

## 근거

- 부하 아래에서 실패가 없었다. 15코어 기계에서 다른 저장소의 시험이 도는 동안 두 확인을 돌렸고(1분 부하 평균 ① 26~28, ② 27~90), ② 동안에는 다른 워크트리가 앱 크레이트를 빌드했다.

| 확인 | 명령 | 결과 |
| --- | --- | --- |
| 네 시험만 반복 | `for i in $(seq 20); do cargo test -q -p talkloft-platform --lib -- paste::macos \|\| break; done` | 20회 모두 통과 4·실패 0 |
| 전체 시험(제외 없이) | `cargo test --workspace --no-fail-fast` 3회 | 3회 모두 `test result:` 줄 66개 합계 통과 1518·실패 0·무시 55, `paste::macos` 네 시험 모두 `ok` |

- 사용자 클립보드를 건드리지 않았다. 확인 전후의 `pbpaste | shasum`이 같았다.
- 「빼고 돈다」를 두면 무음 트랙의 전체 시험 결과에 `paste::macos`가 0개 실행인 채 「실패 0」으로 찍힌다. 붙여넣기 정산을 고친 변경이 그 기간 내내 시험 없이 병합될 수 있다.

## 대가

- 기계가 위 확인보다 더 바쁘면 정산 시험이 30초 한도를 넘거나, `on_main`의 50 ms 한도를 쓰는 `a_task_the_main_thread_started_but_did_not_finish_is_reported_still_running`이 가짜 메인 스레드가 늦게 떠서 실패할 수 있다. 그때는 붙여넣기 코드 문제가 아닐 수 있다.

## 확인할 것

- `paste::macos` 시험이 실패하면 빼고 다시 돌리지 말고 출력의 패닉 문구와 걸린 시간을 판단 기록에 남긴다. 「정산이 소유권 콜백을 기다리며 멈췄다」·「정산이 끝나지 않았다」면 30초 안에 정산이 끝나지 않은 것(서버 지연 또는 진짜 멈춤), `assert_eq` 실패면 왼쪽 값으로 가른다: 첫 시험이 `KeptNewerCopy`면 정산 전에 `changeCount`가 바뀐 것, `RestoreFailed`면 복원 쓰기가 실패한 것, 둘째 시험이 `Restored`면 Enter 뒤에 다시 본 `changeCount`가 바뀐 것을 놓친 것이다. 50 ms 시험의 「시작했으면 돌고 있다고 알린다」면 부하다. 같은 원인으로 거듭 실패하면 그 진단을 근거로 새 결정을 낸다.
