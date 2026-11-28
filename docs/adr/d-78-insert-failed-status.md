# D-78 입력 칸에 넣지 못한 발화는 `insert_failed` 로 기록한다

- 상태: 확정 (2026-11-28). 사용자 결정: Android 키보드가 「받아쓴 글을 입력 칸에 넣지 못했다」고 알린 발화(`report_insert(FAILED)`)에 새 기록 상태 `insert_failed` 를 둔다. 통계에서 실패로 세고, 나중에 「입력하지 못한 받아쓰기 · 넣기」([D-75](d-75-android-ime-app.md))로 넣으면 `inserted` 로 바꾼다. [D-10](d-10-storage-schema.md)(`utterance.status`)·[D-18](d-18-stats-dashboard.md)·[D-57](d-57-stats-computation.md)(입력 성공)·[D-68](d-68-desktop-ui-redesign.md)(「주의 필요」)·[D-72](d-72-android-ffi-boundary.md)(`report_insert`)·D-75(「입력」)를 보완한다.
- 원본: [D-72 작업 C 판단 기록](../superpowers/reports/2026-11-26-ffi-c.md) 「남은 것」의 「D-75 작업 B 전 결정 필요」와 리뷰 「고칠 것」 1(넣지 못했다고 알린 발화가 「입력 성공」에 든다).
- 설계: [저장소](../guides/design/storage.md) `utterance.status`·「수정을 어떻게 수집하나」, [사용 통계 대시보드](../guides/design/stats-dashboard.md) 「세는 발화」·「지표」·「화면」, [FFI](../guides/design/ffi.md) 「입력과 기록」
- 판단 기록: [2026-11-28 insert_failed](../superpowers/reports/2026-11-28-insert-failed.md)

## 결정

1. **`utterance.status` 에 `insert_failed` 를 더한다.** 넣을 글이 있었고(`final_text` 가 있다) 앱이 입력 칸에 넣지 못했다고 알린 발화다. 지금 이 값을 쓰는 것은 Android 의 `report_insert(FAILED)` 하나다. 데스크톱 받아쓰기는 이 값을 쓰지 않는다(붙여넣기를 못 하면 클립보드에 남기거나(`clipboard_only`) 둘 다 못 하면 `failed` 다).
2. **바뀌는 길은 셋이다.** 처리가 끝난 때 `insert_unconfirmed` 로 쓰는 것(D-72)은 그대로다.

    ```mermaid
    stateDiagram-v2
        [*] --> insert_unconfirmed: 처리 끝(넣을 글이 있음)
        insert_unconfirmed --> inserted: report_insert(INSERTED)
        insert_unconfirmed --> insert_failed: report_insert(FAILED)
        insert_failed --> inserted: 「넣기」 뒤 report_insert(INSERTED)
    ```

    - `insert_failed` 에 다시 `FAILED` 가 오면 바꾸지 않는다(`false`, 이미 알린 발화). `inserted` 에 오는 알림도 바꾸지 않는다.
    - 「넣기」(D-75 「입력」 3)는 같은 `report_insert(id, INSERTED)` 를 부른다. 새 FFI 함수를 두지 않는다.
3. **통계에서 `insert_failed` 는 「입력 성공」이 아니다.** `empty`·`cancelled`·`failed` 와 같이 사용량·절약 시간·패턴·품질·속도·사전에서 빠지고, 안정성·비용(모든 발화)에는 든다. 안정성에 `insert_failed` 건수를 따로 싣고(`insert_unconfirmed` 건수 옆), 데스크톱 통계 화면의 품질 추이 타일에 「입력하지 못함」을 더한다(0 보다 크면 색). CLI 요약 줄과 MCP `get_stats` 도 같은 보고서를 받는다.
4. **「주의 필요」에 넣는다.** 「주의 필요」는 최근 7일의 `clipboard_only`·`insert_unconfirmed`·`insert_failed`·`failed` 넷이다. 기록 화면의 상태 칩·필터 칩·내비 배지, 홈의 최근 기록 칩이 같은 넷을 본다. 데스크톱이 이 값을 쓰지 않아도 동기화(D-71 작업 D)로 받은 Android 발화가 데스크톱 기록·통계에 보이므로 데스크톱 화면에도 문구를 둔다(한·영, D-70).
5. **기록 DB 판을 올리지 않는다.** `status` 는 제약(`CHECK`)이 없는 TEXT 이고 새 열도 없다. 이 판을 아는 앱만 이 값을 쓴다.
6. **넣지 못한 것의 범위는 D-75 「입력」 그대로다.** `commitText` 가 `false` 이거나 그 사이 `InputConnection` 이 바뀌었으면 `FAILED` 다. 처리 중 키보드가 내려가 넣지 못한 발화도 연결이 바뀐 경우라 `FAILED` 를 알린다(D-75 작업 B). 앱이 알리기 전에 죽은 발화처럼 아무것도 알리지 않은 발화는 `insert_unconfirmed` 로 남고, 데스크톱의 영수증 없는 붙여넣기처럼 「입력 성공」에 든다.

## 이미 있는 상태를 쓰는 쪽과 비교

| 쪽 | 무엇이 맞지 않는가 |
| --- | --- |
| `insert_unconfirmed` 그대로(D-72 C 가 한 것) | 「확인하지 못함」과 「넣지 못했다고 앎」이 갈리지 않는다. 앱이 실패를 알렸는데도 「입력 성공」에 들어 사용량·절약 시간이 실제보다 많다(사용자가 고르지 않은 쪽) |
| `failed` | 데스크톱의 `failed` 는 전사 실패와 「붙여넣기·클립보드 쓰기가 모두 실패」이고 `final_text` 가 NULL 이다(storage.md). 넣지 못한 발화는 넣을 글이 있어 나중의 「넣기」가 그 글을 쓴다 — `final_text` 를 지우면 넣을 것이 없고, 남기면 「`failed` 면 `final_text` NULL」이 깨진다. 「넣기」 뒤 `failed → inserted` 는 전사 실패에서는 뜻이 없는 길이다. 기록 화면의 「다시 받아쓰기·텍스트 가져가기」 안내도 서로 다르다 |
| `clipboard_only` | 「클립보드에 남겨 사용자가 붙여 넣는다」라 「입력 성공」에 든다. Android 는 클립보드에 남기지 않는다(D-75 7) |
| 새 값 `insert_failed`(고른 쪽) | 「넣을 글이 있고 넣지 못했다」를 하나로 가리키고, 기존 값의 뜻·통계 판정을 건드리지 않는다 |

## 근거

- 사용자가 정한 것은 「넣지 못했다고 알린 발화는 실패로 센다」와 「넣기로 넣으면 성공으로 바뀐다」 둘이다. 상태 하나로 둘 다 표현되고, 「넣기」는 이미 있는 `report_insert(INSERTED)` 의 길을 그대로 쓴다.
- 판 올리기가 없으므로 백업(distribution.md 「버전과 호환」)도 마이그레이션도 없다. 같은 기기의 DB 를 이 값을 모르는 이전 앱이 읽는 것은 되돌리기라 지원하지 않는다(같은 절).

## 대가

- 이전 판의 앱은 `insert_failed` 를 읽지 못한다(`status` 를 읽을 때 모르는 값 오류). 지금 그 길은 열려 있지 않다 — 데스크톱은 이 값을 만들지 않고 Android 는 배포된 판이 없어 같은 기기의 되돌리기가 생기지 않으며, 기록 동기화(D-71 작업 D)는 이 결정 뒤에 만들어지므로 기록을 받는 판은 모두 이 값을 안다. 기록 DB 판을 올리지 않았으므로 이 값을 아는 판과 모르는 판을 `user_version` 으로는 가를 수 없다.
- 데스크톱 알림(`Notice`, events.rs)에도 같은 이름 `insert_failed` 가 있다. 그쪽은 「붙여넣지도 클립보드에 남기지도 못했다」이고 기록에는 `failed` 로 남는다. 알림 종류와 기록 상태는 다른 이름 공간이라 섞이지 않지만, 읽는 사람이 둘을 같은 것으로 볼 수 있다 — 코드와 문서에서 기록 상태를 말할 때는 `utterance.status` 의 `insert_failed` 라고 적는다.
- 알리지 않은 발화는 여전히 「입력 성공」에 든다. 알리지 못한 것과 넣은 것을 가르려면 Kotlin 이 다음 실행 때 남은 `insert_unconfirmed` 를 정리하는 길이 필요하고, 이 결정은 그것을 두지 않는다.

## 확인할 것

- **D-71 작업 D(기록 동기화):** 모르는 `status` 행 하나가 기록 목록·통계 전체를 깨뜨릴 수 있는 일반 문제는 작업 D 가 다룬다. store 는 행 하나의 `status` 를 읽지 못하면 목록(`history_utterances`)과 통계 행 읽기 전체를 오류로 돌린다. `insert_failed` 는 작업 D 보다 먼저 들어와 해당하지 않지만, 그 뒤에 `utterance.status` 에 값을 더하면 그 값을 모르는 판의 기기가 동기화로 받을 수 있다. 작업 D 는 둘 중 하나를 정한다: 기록 몫 봉투의 `schema` 를 기록 DB `user_version` 과 따로 두는 값 판으로 하고 `status` 에 값을 더할 때 올려 더 새 판의 기록 봉투를 D-71 「판」대로 보류하거나, store 가 모르는 `status` 를 오류 대신 읽을 수 있는 값으로 받는다.
- D-75 작업 B 가 키보드가 내려간 때(결정 6)와 「넣기」의 `report_insert` 를 이대로 부르는지, Robolectric 시험(D-75 「시험과 확인」 입력 줄)에 `insert_failed → inserted` 를 넣는지.

## 다른 문서에 넣은 문장

확정된 결정 문서(D-10·D-18·D-57·D-68·D-72·D-75)는 고쳐 쓰지 않고 결정 로그 표의 상태 칸에 「D-78에서 보완」을 붙였다. 설계 문서에는 다음을 고쳤다.

- [저장소](../guides/design/storage.md) `utterance.status`: 값 목록에 `insert_failed`, D-72 C 가 적은 「넣지 못했다고 알린 발화는 `insert_unconfirmed` 로 남아 입력 성공에 든다」를 이 결정의 규칙으로. 「수정을 어떻게 수집하나」의 「주의 필요」 넷.
- [사용 통계 대시보드](../guides/design/stats-dashboard.md) 「세는 발화」·「지표」 안정성 줄·「화면」 품질 추이 타일.
- [FFI](../guides/design/ffi.md) 「입력과 기록」: `FAILED` 면 `insert_failed`, 「넣기」 뒤 `INSERTED` 면 `inserted`.
