# 2026-11-28 기록 상태 `insert_failed` (D-78)

- 원본: [D-78](../../adr/d-78-insert-failed-status.md)(이 작업이 쓴 결정), [D-72 작업 C 판단 기록](2026-11-26-ffi-c.md) 「남은 것」의 「D-75 작업 B 전 결정 필요」와 리뷰 「고칠 것」 1, [D-75](../../adr/d-75-android-ime-app.md) 「입력」
- 트랙: 무음(실제 앱·데이터 폴더·단축키·클립보드를 건드리지 않음)

## 한 것

```mermaid
flowchart LR
    K["Kotlin<br/>report_insert(FAILED)"] --> F["ffi report_insert"]
    F -->|"insert_unconfirmed → insert_failed"| S["store<br/>update_utterance_status"]
    K2["「넣기」 뒤<br/>report_insert(INSERTED)"] --> F
    F -->|"insert_unconfirmed 또는 insert_failed → inserted"| S
    S --> ST["core stats<br/>delivered 에서 뺌 · stability.insert_failed"]
    S --> H["store history<br/>「주의 필요」 넷"]
    ST --> UI["통계 타일 「입력하지 못함」 · CLI 요약 줄"]
    H --> UI2["기록 칩 · 홈 최근 칩"]
```

- **store:** `UtteranceStatus::InsertFailed`(`insert_failed`). `ATTENTION_STATUSES` 와 `ATTENTION_WHERE` 에 더해 넷. 기록 DB 판은 올리지 않았다(`status` 는 `CHECK` 없는 TEXT).
- **ffi:** `report_insert` — `Failed` 는 `insert_unconfirmed → insert_failed`, `Inserted` 는 `insert_unconfirmed` 를 먼저, 없으면 `insert_failed` 를 `inserted` 로. store 의 `update_utterance_status(id, from, to)` 는 그대로 두고 ffi 가 같은 잠금 안에서 두 번 부른다(호출하는 곳이 하나뿐이라 store API 를 넓히지 않았다). 생성 Kotlin 바인딩(문서 주석·체크섬)을 다시 만들었다.
- **core stats:** `delivered` 는 그대로(`insert_failed` 가 목록에 없으니 입력 성공이 아니다). `Stability.insert_failed` 를 더했다 — JSON 키 목록 시험(`stability.insert_failed`)에도.
- **CLI:** `talkloft stats` 요약의 안정성 줄에 「입력하지 못함 N」. 브리프 경계에서 `apps/cli` 는 다른 워커 몫이지만 통계 보고서의 겉면이라 이 한 줄(`apps/cli/src/stats.rs`)만 고쳤다.
- **데스크톱 UI:** 품질 추이 타일 「입력하지 못함」(0 보다 크면 색), 기록 상태 칩·`historyStatus`·홈 최근 칩(실패 색, 「주의 필요」). 문구 한·영(D-70 틀).
- **문서:** D-78, 결정 로그 표(78개, D-10·D-18·D-57·D-68·D-72·D-75 상태 칸 「D-78에서 보완」), storage.md `status` 칸·「주의 필요」, stats-dashboard.md 「세는 발화」·안정성 줄·품질 추이, ffi.md 「입력과 기록」.

## 브리프·문서에 없던 판단

- **기존 상태를 쓰지 않은 까닭**(D-78 「비교」): 데스크톱 `failed` 는 전사 실패도 포함하고 `final_text` 가 NULL 이다. 「넣기」가 쓸 글이 남아야 하고, `failed → inserted` 는 전사 실패에서는 뜻이 없다. `clipboard_only` 는 입력 성공이다.
- **이름이 겹친다:** 데스크톱 알림 `Notice::InsertFailed`(`apps/desktop/src-tauri/src/events.rs`, 붙여넣기·클립보드 모두 실패 → 기록은 `failed`)가 이미 있다. 이름은 사용자가 정한 것이라 바꾸지 않고 D-78 「대가」와 storage.md `status` 칸에 적었다.
- **키보드가 내려간 경우:** D-75 「입력」의 「그 사이 `InputConnection` 이 바뀌었으면 넣지 못한 것」에 든다고 읽어 `FAILED` 를 알리는 쪽으로 D-78 결정 6 에 적었다(D-75 작업 B 가 부른다). 아무것도 알리지 않은 발화는 그대로 `insert_unconfirmed`(입력 성공).
- **데스크톱 `DictationFinished.status` 주석:** 처음에 값 목록에 `insert_failed` 를 더했다가 되돌렸다. 데스크톱 받아쓰기는 이 값을 내지 않아 이벤트 주석에 넣으면 틀린 말이다. 그래서 `bindings.ts` 는 바뀌지 않는다.
- **동기화(D-71 작업 D):** `status` 를 싣는다. 이 값을 모르는 판의 기기가 받으면 `status` 를 읽을 때 오류가 나므로, 작업 D 가 봉투 `schema` 판과 보류 규칙으로 막아야 하는지 D-78 「확인할 것」에 남겼다.

## 검증

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음.
- `cargo test --workspace --no-fail-fast`: 98 묶음, 통과 2216 · 실패 0 · 무시 58.
- UI(CI 와 같은 명령): `pnpm --filter talkloft-ui typecheck`·`lint`(종료 0)·`test`(345 통과 · 0 실패)·`build` 통과.
- `scripts/gen-ffi-bindings.sh` 로 Kotlin 바인딩 재생성, diff 커밋. JVM 바인딩 시험(`RealFfiTest`)은 돌리지 않았다 — CI `ffi-bindings` 잡이 돈다.

## 구분력

수정을 커밋한 뒤 프로덕션 코드만 하나씩 되돌려 `--no-fail-fast` 로 돌렸고, 매번 `git checkout HEAD -- <파일>` 로 복구한 뒤 `git status` 가 깨끗했다.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| ffi `Failed` 를 옛 동작(`insert_unconfirmed` 그대로) | `session_tests::a_failed_insert_is_recorded_and_a_later_insert_fixes_it`(403행, 상태) |
| ffi `Inserted` 가 `insert_failed` 에서 바꾸지 않음 | 같은 시험(412행, 「넣기」 뒤 `true`) |
| store `ATTENTION_WHERE` 에서 `insert_failed` 뺌 | `history::tests::attention_is_the_last_168_hours_of_four_statuses` |
| core `delivered` 에 `InsertFailed` 넣음 | `stats::tests::undelivered_utterances_are_left_out_of_usage_but_counted_for_stability`(128행, 횟수) |
| core `stability.insert_failed` 세지 않음 | 같은 시험(136행) |
| UI `statusChip`·`recentChip` 아이콘·`historyStatus` 의 `insert_failed` 뺌 | 세 시험(기록 상태, 상태 칩, 최근 기록 칩) |
| UI 통계 타일 「입력하지 못함」 뺌 | `quality tiles colour only what went wrong` |

시험 이름 `…of_three_statuses` 는 넷이 되어 `…of_four_statuses` 로 고쳤다.

## 남은 것

- D-75 작업 B: 키보드가 내려간 때 `FAILED` 알리기, 「넣기」 뒤 `INSERTED`, Robolectric 시험에 `insert_failed → inserted`.
- D-71 작업 D: 모르는 `status` 값을 받는 이전 판 기기(D-78 「확인할 것」).
- 사람이 확인할 것: 없음(데스크톱은 이 값을 만들지 않고, Android 키보드는 아직 없다).

## 리뷰 반영 (판정 「병합」, 사소 3건)

| 지적 | 한 것 |
| --- | --- |
| 1 CLI 안정성 줄에 시험이 없다 | `apps/cli/tests/stats.rs` `stability_line_counts_unconfirmed_and_not_inserted`: `inserted` 1·`insert_unconfirmed` 1·`insert_failed` 2 를 넣고 JSON(`summary.dictations` 2, `stability.insert_failed` 2)과 요약 줄 「붙여넣기 미확인 1, 입력하지 못함 2」를 본다. 커밋 뒤 `apps/cli/src/stats.rs` 의 「입력하지 못함 {}」를 빼면 이 시험이 실패했고, `git checkout HEAD --` 로 복구한 뒤 `git status` 가 깨끗했다 |
| 2 D-78 「대가」가 실제보다 넓다 | 「대가」를 지금 열린 길이 없다는 것과 `user_version` 으로 가를 수 없다는 것으로 좁혔다. 모르는 `status` 행 하나가 목록·통계 전체를 깨뜨리는 일반 문제와 작업 D 가 고를 두 길은 「확인할 것」에 적었다(같은 작업 안에서 아직 병합 전이라 고쳐 썼다) |
| 3 한국어 문구가 화면마다 다르다 | 이름을 D-75 「입력하지 못한 받아쓰기」에 맞춰 「입력하지 못함」 하나로(통계 타일·기록 상태·홈 칩). 기록 칩은 「키보드에서 입력하지 못했어요」로 데스크톱 `failed` 칩(「입력하지 못했어요」)과 가른다. 안내·툴팁도 「키보드에서 입력하지 못한 받아쓰기」. 영어는 이름 「Not inserted」, 칩 「The keyboard didn't insert it」, 안내·툴팁 「…the keyboard didn't/couldn't insert」 |

로컬 main(`12c6267`, D-74 D 병합) 위로 rebase 한 뒤 다시 잰 것: `cargo fmt --all --check` 통과, clippy `-D warnings` 종료 0, `cargo test --workspace --no-fail-fast` 99 묶음 통과 2243 · 실패 0 · 무시 58, UI `typecheck`·`lint`·`test`(345 · 0 실패)·`build` 종료 0, `scripts/gen-ffi-bindings.sh` 뒤 Kotlin 바인딩 diff 없음·porcelain 깨끗, `export_bindings` 뒤 `bindings.ts` diff 없음.
