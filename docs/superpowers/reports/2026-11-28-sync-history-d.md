# D-71 작업 D(받아쓰기 기록 동기화) 판단 기록

[D-71](../../adr/d-71-self-hosted-sync.md) 「구현 나누기」의 D 를 하며 내린 판단을 남긴다. 사용자 결정 1(b)대로 기록 동기화는 기본 꺼짐이고, 켜면 `device`·`utterance`·`correction` 의 정한 열만 간다. 설계는 [동기화](../../guides/design/sync.md) 「받아쓰기 기록 몫」이 원본이고 이 작업이 새로 썼다. 무음 트랙이고 실제 앱·실제 데이터 폴더를 쓰지 않았다.

## 범위

| 자리 | 한 것 |
| --- | --- |
| `talkloft-store` | 기록 몫 행 `HistoryRow`(`SyncedUtterance`·`SyncedCorrection`·기기 이름), 판만 읽기 `history_stamps`, 받은 판 쓰기 `Store::write_history`·`HistoryWrite::put_received`, 동기화용 연결 `Store::open_for_sync`, 기록 값 판 `HISTORY_SYNC_SCHEMA_VERSION`(1), 설정 DB `sync_row` 의 기록 몫 읽기·쓰기(`history_sync_rows`·`set_history_sync_row`, 설정 몫 `sync_rows` 는 설정 컬렉션만), 고치는 쓰기의 시각 `max(지금, updated_at + 1)`(`update_utterance_status`·톰스톤·`restore_device`), 오류 `InvalidHistoryRow` |
| `talkloft-sync` | 몫 `Scope::History`(기본 꺼짐, `Scope::SETTINGS`), 기록 봉투 `seal_history`·`Opened::History`(값 목록·칸·ID 검사), 값 판을 컬렉션마다 견줌, `merge_stamps`, 풀·얹기(기기 → 발화 → 수정, 500행씩)·푸시·`pending_history`·`pending_count`, `sync_now_with_history`·`sync_first_with_history`, `SyncError::HistoryUnavailable` |
| `talkloft-host` | `SyncDriver` 가 기록 DB 를 따로 열어 넘김, 상태의 올리지 못한 수에 기록 몫, `SyncOutcome::changed_history`(`changed_settings` 는 기록을 세지 않음), `SyncProblem::HistoryUnavailable` |
| 앱 셸·UI | `SyncScope::History`, 바인딩 재생성, 「동기화」 화면의 몫 목록(연결 흐름 ② 포함)에 기록 몫과 대가 문장(`scopeNote`, 보류가 아니면 늘 보임), 한·영 문구, 오류 문구 `history_unavailable` |
| CLI | 시험만(`talkloft sync status --json` 의 몫 넷, 기록 꺼짐) |
| 문서 | sync.md 「받아쓰기 기록 몫」 외, storage.md 「운영」, stats-dashboard.md 「기록에 값이 비는 경우」 |

## 브리프·설계에 없던 판단

- **기록 DB 판을 올리지 않았다.** 충돌 규칙은 `(updated_at, updated_by)` 인데 기록 DB 에는 `updated_by` 가 없다. 코드의 쓰기 길을 모두 보니 기록 행은 그 행을 만든 기기만 쓴다(수정은 새 행, `status` 는 만든 기기의 `report_insert`, 다른 기기 발화를 지우는 길은 없음 — `delete_utterance`·`delete_correction` 을 부르는 곳이 시험뿐). 그래서 `updated_by = device_id` 로 두어도 판 순서가 전순서다. 봉투를 열 때 기기 행은 `key == updated_by` 를 본다. 다른 기기가 고치는 쓰기를 더하면 그때 판을 올려야 한다는 것을 store 모듈 설명·sync.md·storage.md 에 적었다.
- **D-78 의 두 길 가운데 「기록 몫 봉투의 값 판을 따로 두고 올리면 보류」를 골랐다.** 다른 길(store 가 모르는 `status` 를 읽을 수 있는 값으로 받음)은 `UtteranceStatus` 에 모르는 값 칸을 더해 통계·화면·바인딩까지 퍼지고, 모르는 값을 옛 판이 받아 두는 것은 D-71 「판」(옛 판으로 덮지 않는다)과도 맞지 않는다. 더해서 **같은 판인데 값 목록 밖의 값**이 든 봉투도 `unreadable` 로 보류해, 어느 경우에도 모르는 값이 기록 DB 에 들어가지 않게 했다. 값 목록을 시험(`history_sync_value_lists_are_pinned_to_the_value_version`)으로 고정해 값을 더하고 판을 안 올리면 깨진다.
- **기록 행의 맞춘 판은 설정 DB 의 `sync_row` 표에 둔다.** 기록 DB 에 두면 그 DB 판을 올려야 하고, 「연결 끊기」·되감긴 서버·몫 켜기가 두 DB 를 따로 지워야 한다(못 지우면 다른 서버로 다시 붙었을 때 기록 행이 「이미 올린 것」으로 보여 영영 안 올라간다). 대가는 기록 DB 커밋과 한 트랜잭션이 아닌 것인데, 적지 못하면 순번도 안 올라 다음 풀이 같은 판을 다시 받아 적으므로 수렴한다. 이 판보다 옛 앱으로 판을 내리면 옛 `sync_rows` 가 모르는 컬렉션으로 오류를 낸다(판을 내리는 경우만, 고치지 않음).
- **받은 기록은 500행씩 나눠 커밋한다.** 첫 동기화의 수만 행을 한 트랜잭션으로 얹으면 받아쓰기의 기록 쓰기가 잠금을 기다린다(`busy_timeout` 5초). 기록 행에는 몫 안의 참조 검증이 없어 나눠도 반쯤 틀린 상태가 없다.
- **가리키는 기기·발화가 없는 받은 행은 기록 몫을 `rejected` 로 보류한다.** 외래 키 오류로 두면 동기화 전체가 매번 실패한다. 정직한 서버에서는 기기 → 발화 → 수정 순서로 올리고 얹으므로 생기지 않는다.
- **첫 동기화 「서버 값으로 바꾸기」는 기록 몫에 걸지 않는다(합친다).** 기록 행은 ID 가 기기마다 달라 같은 키의 「이 기기 값」이 없고, 바꾸기를 걸면 서버에 없는 이 기기의 받아쓴 글을 지운다. 미리보기도 설정 몫만 센다.
- **새 발화는 5초 뒤 동기화를 부르지 않는다.** D-71 「언제 도는가」의 5초 뒤는 동기화 몫의 설정이 바뀔 때다. 받아쓰기 흐름(`dictation/`)은 음성 트랙 몫이라 건드리지 않았다. 다른 기기 기록은 앱 시작·창 열기·지금 동기화·15분마다 온다.
- **기록 몫이 켜졌는데 기록 DB 를 열지 못하면 동기화를 멈춘다(`history_unavailable`).** 받고 건너뛰면 순번이 지나가 그 행들이 다시 오지 않는다. 꺼져 있으면 기록 DB 없이 돈다.
- **대가 문장은 기록 몫 줄 아래에 늘 보인다(켜기 확인 창은 두지 않았다).** D-71 은 「연결 흐름 ②가 기록은 꺼짐과 그 대가 문장을 보인다」이다. 같은 `ScopeList` 가 ②와 연결 뒤 화면에 쓰이므로 두 자리 모두에 보인다. 보류면 보류 사유가 그 자리를 쓴다.

## 대가 (사람이 정할 것 하나)

- **통계가 받은 발화에서 틀어진다.** D-71 의 열 목록에 재는 값(`audio_ms`·`latency_ms`·`preview_ms`·`preview_edit_count` 등)이 없어 받은 발화는 이것들이 비어 있다. 통계(`crates/core/src/stats` 의 `unwrap_or(0)`)는 빈 값을 0으로 더하므로 **절약한 시간이 받은 발화만큼 크게** 나오고, **미리보기에서 고친 비율은 낮게** 나온다. 설계대로라 코드는 고치지 않고 stats-dashboard.md 「기록에 값이 비는 경우」에 적었다. 고칠 길은 둘이다: ① 재는 값(내용이 아닌 숫자)을 동기화 열에 더한다(D-71 의 열 목록을 넓히는 새 결정, 기록 값 판 2) ② 통계가 시간·미리보기 지표를 그 값이 있는 발화로만 센다(stats 설계 변경). 어느 쪽인지는 사용자 결정이다.
- 서버는 봉투의 컬렉션 이름(`utterance` 등)을 평문으로 보므로 기록을 켰는지, 언제 몇 행이 오는지 안다(D-71 「대가」의 「언제 얼마나 받아쓰는지가 보인다」와 같다).

## D-71 「확인할 것」의 답

- **첫 올리기 크기와 시간:** 발화 36,500행 + 수정 3,650행 + 기기 2행(40,152행)을 메모리 서버로 올리기 0.29초, 다른 기기가 받아 얹기 0.97초, 봉투 글자 약 3,600만 자(release, 네트워크 없음). HTTP 로는 500행씩 81번 요청이다. 실제 서버·네트워크 시간은 재지 않았다(사람이 확인할 것). 다시 재기: `cargo test -p talkloft-sync --release --lib -- --ignored first_upload_of_a_year --nocapture`.
- **보존 기간 정리:** `retention_days` 의 실제 지우기는 아직 구현되어 있지 않다(설정 값만 있다). 만들 때의 규칙을 sync.md 에 정했다: 지우기는 각 기기의 것, 정리한 기기는 기간보다 오래된 받은 행을 얹지 않는다(안 그러면 처음부터 다시 받을 때 돌아온다), 서버 봉투를 지우는 요청은 프로토콜에 없어 프로토콜 판의 몫이다. D-71 의 「지금 안」(마지막으로 가진 기기가 정리할 때 서버 봉투도 지움)은 서버 지우기 요청이 필요해 이번에 하지 않았다.
- **D-78 「확인할 것」의 첫 줄:** 위 「브리프·설계에 없던 판단」 둘째 항목.

## 검증

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `scripts/check-forbidden-deps.sh` 통과.
- `cargo test --workspace --no-fail-fast`: 101 묶음, 통과 2291·실패 0·무시 59(`test result` 줄의 합. `... ok` 줄로 다시 세면 2290 — 앞 작업이 적은 한 줄 섞임과 같다). 무시가 하나 는 것은 새 측정 시험 `first_upload_of_a_year_of_history` 다.
- 새 시험: store `history_sync` 7개, sync `history_tests` 10개(+측정 1개 무시)와 `scope` 1개, host `sync` 2개, CLI `sync` 단언, UI `syncLogic` 1개.
- UI(CI 와 같은 명령): `pnpm --filter talkloft-ui typecheck`·`lint`·`test`(346 통과, 실패 0)·`build` 통과.
- 바인딩 재생성(`cargo run -p talkloft-app --example export_bindings`): `SyncScope` 에 `"history"` 가 는 diff 를 커밋했다.

### 구분력 (커밋한 코드를 하나씩 되돌려 돌림, 복구는 `git checkout HEAD --`, 끝에 `git status` 깨끗)

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| 기록 봉투의 판을 설정 DB 판과 견줌 | `a_newer_history_value_version_holds_only_the_history_scope` |
| 읽지 못한 기록 봉투를 보류하지 않음 | `an_unknown_value_in_a_same_version_envelope_is_held_as_unreadable`, `a_newer_history_value_version_holds_only_the_history_scope` |
| 기록 몫을 기본 켜짐으로 | `history_is_off_until_someone_turns_it_on`, `history_is_off_until_turned_on_and_nothing_of_it_leaves_before`, `turning_history_off_stops_it_and_turning_it_on_fetches_it_again` |
| 가리키는 행 검사를 뺌 | `a_correction_whose_utterance_never_arrived_holds_history_instead_of_failing` |
| `status` 바꾸기 시각을 지금으로 | `local_writes_never_move_a_row_back_in_time` |
| 설정 몫 `sync_rows` 가 기록 컬렉션도 읽음 | `history_sync_rows_share_the_settings_sync_row_table_but_not_its_reader` |
| `UtteranceStatus` 에 값 하나를 더함(값 판 그대로) | `history_sync_value_lists_are_pinned_to_the_value_version` |
| 보류된 기록 몫도 올림 | `a_newer_history_value_version_holds_only_the_history_scope` |
| 기록 DB 없음 검사 셋을 뺌 | `a_history_scope_without_a_history_database_refuses_to_sync` |
| 받은 기록도 설정 변경으로 셈 | `received_history_arrives_through_the_driver_once_both_turn_it_on` |
| UI 가 기록 몫 대가 문장을 안 보임 | `the history part always carries its cost sentence unless a hold explains it` |
| 첫 동기화 바꾸기 고리에 기록 몫을 넣음 | **실패하지 않음** — 기록 몫의 설정 테이블이 비어 빈 설정 트랜잭션 하나가 더 돌 뿐 동작이 같다. 이 기기 기록이 남는 것은 `replacing_with_server_values_on_first_sync_keeps_this_devices_history` 가 본다 |

## 사람이 확인할 것

실제 앱을 띄우지 않았다(무음 트랙).

- **두 기기 기록 동기화:** 두 기기를 연결한 뒤 한쪽 「동기화」 화면에서 「받아쓰기 기록·수정 로그」를 켜고(대가 문장이 보이는지, 최소 창 폭 560px 에서 줄바꿈) 다른 쪽도 켠다. A 에서 받아쓴 뒤 B 에서 「지금 동기화」 → B 의 기록 화면에 A 의 발화가 보이는지(선택 텍스트·트레이스 없음), B 에서 그 발화를 고치면 A 의 기록에 수정이 오는지. 기록 화면이 열린 채 동기화되면 다시 열어야 보이는지(기록 화면은 동기화 이벤트로 다시 읽지 않는다).
- **첫 올리기:** 오래 쓴 기기에서 기록 몫을 켰을 때 실제 서버로 올리는 시간과, 그동안 받아쓰기의 기록 쓰기가 막히지 않는지.
- **통계:** 받은 발화가 든 통계 화면의 절약한 시간·미리보기 고친 비율(위 「대가」).
- **Android:** ffi 는 `SyncDriver` 를 그대로 쓰므로 기록 몫이 함께 생긴다. Android 화면의 몫 목록(있다면)에 기록 몫 문구가 필요한지.

## 남은 것

- 위 「대가」의 통계 결정.
- 보존 기간 정리를 만들 때 sync.md 의 규칙, 서버 봉투 지우기(프로토콜 판).
- 기록 화면·통계 화면이 동기화로 받은 기록을 바로 다시 읽게 하는 것(`changed_history` 를 앱 셸 이벤트로 잇기). 지금 `SyncChanged` 는 동기화 화면만 다시 그린다.
- 다른 기기의 발화를 지우는 쓰기를 더하려면 기록 DB 판(`updated_by`)과 기록 값 판을 함께 올린다.

## 지침 보고

- 브리프의 「D-78 리뷰 보고서의 문장」과 D-78 「확인할 것」이 같은 두 길을 적어 판단은 쉬웠다. 지침의 틀린 곳은 찾지 못했다.
- 계약의 UI 포맷 확인: `oxfmt` 가 저장소에 설치되어 있지 않아(`pnpm exec oxfmt` → 명령 없음) UI 포맷은 `lint` 로만 봤다. 계약 「검증」 절에 UI 포맷 명령을 적으려면 「UI 포맷은 CI 의 UI 잡에 없어 `lint` 로만 본다」를 넣는다.

## 리뷰 반영 (2026-11-28)

리뷰 판정 「병합」(막을 것 없음)의 반영 셋과 main(D-73 E 병합) 위로 다시 얹기다. 글자 충돌은 없었다.

- **이월 1 — 행 하나를 잃은 서버의 영원한 보류:** 회복 길이 실제로 풀린다. 시험 `reconnecting_the_device_that_has_the_lost_row_uploads_it_again_and_releases_the_hold`: 순번은 두고 발화 행 하나만 잃은 서버에서 A 의 평소 동기화는 그 행을 다시 올리지 않고(A 의 `sync_row` 가 「올렸음」), B 는 `rejected` 로 보류되어 자기 기록도 올리지 않는다. A 가 연결 끊기 → 다시 연결 → 기록 몫 다시 켜기(끊기가 몫 켜짐도 지운다)를 하면 A 의 기록이 모두 다시 올라가고(서버에 있던 행은 한 번 거절된 뒤 같은 판으로 맞춰짐) B 의 다음 동기화가 보류를 풀고 기다리던 B 의 기록도 오른다. 이 할 일을 sync.md 「받아쓰기 기록 몫」의 얹기 항목과 「동기화」 화면 보류 문구(한·영 `held.history_missing`, 기록 몫의 `rejected` 에만, 설정 몫의 「이 기기에서 고치면」 문구 대신)에 적었다. 기록 몫의 `rejected` 는 가리키는 행이 없을 때뿐이라 이 문구로 바꿔도 다른 사유를 가리지 않는다.
- **시험 틈 셋과 카나리아:** `an_extra_field_in_a_history_body_is_unreadable`(`UtteranceBody` 의 `deny_unknown_fields`), `rows_pulled_in_reverse_reference_order_are_applied_referenced_first`(`apply_history` 의 표 순서 정렬), `a_device_row_written_by_another_device_is_unreadable`(기기 행 `key == updated_by`), `only_the_d71_columns_of_an_utterance_ever_reach_an_envelope`(발화의 모든 열을 구조체 리터럴로 채운 카나리아 — 열이 늘면 컴파일이 깨진다. 꺼짐이면 기록 봉투 0, 켜면 D-71 열의 값만).
- **nit — 터무니없이 옛 `created_at`:** 기록만 남긴다. 봉투에서 거르면(`Malformed`) 시계가 틀린 정직한 기기 하나가 다른 모든 기기의 기록 몫을 영원히 보류시킨다 — 그 기기의 로컬 기록도 같은 시각으로 쓰이므로 받는 쪽만 거르는 것은 맞지 않다. 통계 daily 가 옛 칸을 만들지 않게 하는 것은 통계 쪽 판단이고, 통계 측정 열 결정(위 「대가」)과 함께 보는 것이 맞다. 남은 것에 둔다.

### 리뷰 반영 검증 (다시 얹은 트리)

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`(경고 0), `scripts/check-forbidden-deps.sh` 통과.
- `cargo test --workspace --no-fail-fast`: 101 묶음, 통과 2307·실패 0·무시 59(`test result` 줄의 합. `... ok` 줄로 다시 세면 2306, 앞과 같은 한 줄 섞임).
- 바인딩 재생성: diff 없음. UI(CI 와 같은 명령) `typecheck`·`lint`·`test`(346 통과, 실패 0 — 기존 시험에 단언을 더함)·`build` 통과.
- 구분력(커밋한 코드를 되돌려 돌림, `git checkout HEAD --` 로 복구, 끝에 `git status` 깨끗):

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| `UtteranceBody` 의 `deny_unknown_fields` 를 뺌 | `an_extra_field_in_a_history_body_is_unreadable` |
| `apply_history` 가 순번으로만 정렬 | `rows_pulled_in_reverse_reference_order_are_applied_referenced_first`, `reconnecting_the_device_that_has_the_lost_row_uploads_it_again_and_releases_the_hold` |
| 기기 행 `key == updated_by` 검사를 뺌 | `a_device_row_written_by_another_device_is_unreadable` |
| 봉투에 D-71 밖의 열 값을 섞음 | `only_the_d71_columns_of_an_utterance_ever_reach_an_envelope` |
| 「연결 끊기」가 `sync_row` 를 남김 | `reconnecting_the_device_that_has_the_lost_row_uploads_it_again_and_releases_the_hold` |

- 남은 것에 더함: 옛 `created_at` 의 통계 칸(위 nit). 행 하나를 잃은 서버의 보류를 저절로 푸는 길(예: 보류된 기기가 서버에 「다시 올려 달라」를 알리는 것)은 프로토콜 몫이라 두지 않았다 — 지금은 사람이 위 할 일을 한다.
