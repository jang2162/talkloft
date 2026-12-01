# D-82: 받은 기록은 재는 값 지표에서 뺀다

- 범위: 기록 동기화(D-71 작업 D)로 받은 발화의 빈 재는 값을 통계가 0 으로 세어 「절약한 시간」이 부풀고 「미리보기에서 고친 비율」이 줄던 것([통계 대시보드](../../guides/design/stats-dashboard.md) 「기록에 값이 비는 경우」).
- 결정: [D-82](../../adr/d-82-stats-skip-unmeasured-rows.md)(사용자 결정 2026-12-01: 재는 값이 없는 행을 그 지표에서 건너뜀, 측정 열은 동기화하지 않음).
- 무음 트랙. 실제 앱·실제 데이터 폴더·단축키·화면을 건드리지 않았다. 띄운 것 없음.

## 한 것

| 자리 | 내용 |
| --- | --- |
| `crates/core/src/stats/mod.rs` | `measured(r)`(= `audio_ms` 가 있음). `Usage` 에 `measured_chars`·`unmeasured`, 절약한 시간과 그 타이핑 추정은 `measured_chars` 로. `Saved.unmeasured`, `Quality.preview_unmeasured`(미리보기 분모에서 뺀 수). 요약·지난 기간·`--by` 묶음이 같은 `Usage` 를 써 함께 바뀐다 |
| `crates/core/src/stats/tests.rs` | 시험 도우미 `row()` 의 기본 `audio_ms` 를 `Some(0)`(이 기기의 발화)으로, 받은 발화 도우미 `received()`. 새 시험 셋: 받은 발화는 절약 시간(지난 기간·묶음 포함)에서 빠지고 횟수·글자·수정·패턴·일별에는 듦, 이 기기 발화(빈 미리보기 열)는 그대로, 받은 미리보기 발화는 미리보기 비율 분모에서 빠짐. JSON 키 목록에 둘 |
| `crates/store/src/history_sync_tests.rs` | `received_utterances_reach_the_stats_rows_without_measurements`: `put_received` 로 받은 발화는 통계 행에 `audio_ms` 없이, 이 기기 발화가 같은 판으로 돌아와도 `audio_ms` 가 남음 |
| 데스크톱 UI | `statsLogic.ts` 의 타입 두 칸, `unmeasuredNote(n)`(0 이면 `null`), 「미리보기 수정」 타일의 `detail`, `Stats.tsx` 의 절약한 시간 팝오버에 한 줄. i18n `stats.unmeasured`(한·영, 영어는 단수·복수). 시험: 타일 안내 있음·없음, 한·영 문구 |
| 문서 | D-82, 결정 로그(82개, D-18·D-57·D-71 상태 칸, 표 줄), stats-dashboard.md(관련 결정, 절약 시간·품질 계산 칸, 「기록에 값이 비는 경우」의 「두 지표는 틀어진다」를 새 규칙으로), sync.md 「받은 기록이 쓰이는 곳」 |

## 브리프에 없던 판단

- **받은 행은 `audio_ms` 가 빈 것으로 가른다.** 이 기기의 발화를 기록하는 운영 코드의 길은 `Trace::to_new_utterance` 하나뿐이고(`insert_utterance` 의 다른 부름은 시험), 그 길은 상태와 상관없이 `f.audio_ms = Some(..)` 다(`crates/core/src/trace.rs`). 받은 발화는 `put_received` 가 동기화 열만 넣어 비고, 이 기기 발화가 돌아와도 트레이스 열을 덮지 않는다. 고르지 않은 길: 이 기기 `device_id` 와 비교(기록 DB 는 이 기기 ID 를 모르므로 CLI·MCP·앱·FFI 의 통계 조회마다 넘겨야 함), 지표마다 그 열의 NULL(이 기기도 `latency_ms`·`preview_ms` 가 빌 수 있어 옛 기록 결과가 바뀜), 받은 행 표시 열(기록 DB 판 올림 필요). 결정이 「재는 값이 없는 행」이라 값으로 가르는 편이 뜻과 같다.
- **절약한 시간의 타이핑 추정 글자 수도 재는 발화의 것만 센다.** 빼는 쪽(말한·대기·미리보기)만 건너뛰면 부풀림이 그대로다. `summary.chars` 는 모든 입력 성공 발화 그대로다 — 그래서 팝오버의 「타이핑했다면」은 입력한 글자 카드와 맞지 않을 수 있고, 안내 한 줄이 그 차이를 말한다.
- **다른 지표는 고치지 않았다.** 속도 백분위(`filter_map`), 말투(`tone_shift`·`ending_changes` 있어야), 출력 검사·사전(JSON 있어야), 비용(`llm_provider` 있어야), LLM 시간(`llm_sent`), 폴백(LLM 을 부른 발화만), 제공자 실패(빈 열이면 거짓)는 이미 빈 값을 건너뛴다. 말한 시간 합(`spoken_ms`)은 받은 발화가 0 을 더할 뿐 부풀지 않는다. 앱·프로필별 지연 평균도 값이 있는 것만.
- **화면 안내를 넣었다.** 절약한 시간은 카드 하나의 숫자라, 받은 발화가 많으면 「입력한 글자」에 비해 작아 보이는 까닭을 알려야 한다. 카드 자체가 아니라 정보 단추 안 팝오버(식 아래)와 「미리보기 수정」 타일의 작은 줄(폴백 사유와 같은 `detail` 자리)에 둔다. 0 이면 보이지 않는다.
- **CLI 글 출력(`apps/cli/src/stats.rs`)은 고치지 않았다.** 경계 밖이고 `--json`·MCP 에는 두 수가 실린다.

## 구분력

수정을 커밋(`e5245a8`)한 뒤 되돌려 봤다. 복구는 `git checkout HEAD -- <파일>`, 끝에 `git status` 깨끗함.

- `measured` 가 늘 참이게(옛 동작) → core 시험 2개 실패(`received_utterances_are_left_out_of_saved_time_but_counted_for_usage`, `received_previews_are_left_out_of_the_preview_edit_rate`), 20개 통과.
- 「미리보기 수정」 타일의 `detail` 을 `null` 로 → UI 시험 1개 실패(371 통과).
- 리뷰 뒤 더함(`b6d3513`): 팝오버 본문을 `SavedBreakdown` 으로 떼어 내보내고 `render.test.ts` 에서 한·영으로 그린다(`unmeasuredNote` 는 한 번만 부름). 그 줄을 지우면 1개 실패, 0건에도 줄을 그리게 하면 1개 실패(각각 372 통과).
- store 시험은 지금의 구분 전제(받은 발화는 `audio_ms` 가 빔)를 고정하는 시험이라 되돌릴 수정이 없다.

## 검증

- `cargo fmt --all --check` 통과.
- `cargo clippy --workspace --all-targets -- -D warnings` 통과.
- `cargo test --workspace --no-fail-fast`: 106개 시험 바이너리, 2443 통과, 0 실패, 66 무시. D-58 대로 제외 없이.
- `mise exec -- pnpm --filter talkloft-ui typecheck`·`lint`·`test`(리뷰 뒤 373 통과, 0 실패)·`build` 통과. main(`e1f285a`)이 움직이지 않아 rebase 하지 않았다.
- 바인딩: `cargo run -p talkloft-app --example export_bindings`·`scripts/gen-ffi-bindings.sh` 를 다시 돌려 diff 없음(통계 보고서는 JSON 문자열로 건너가 생성 타입에 없다).

## 사람이 확인할 것

- 기록 동기화를 켠 두 기기에서, 받은 기록이 있는 기간의 통계 탭: 절약한 시간 정보 단추 안의 한 줄과 「미리보기 수정」 타일의 작은 줄이 보이는지, 받은 기록이 없는 기간에는 숨는지(한·영).

## 남은 것

- `talkloft stats` 글 출력에 뺀 수를 적을지(지금은 JSON 에만).
- 이 기기의 기록을 쓰는 새 길(가져오기 등)이 생기면 `audio_ms` 를 채워야 한다(D-82 「대가」).
