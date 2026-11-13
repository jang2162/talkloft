# 통계 화면 결함 셋 (2026-11-13)

[통계 판단 기록](2026-11-03-stats-dashboard.md) 「실제 앱 확인 (2026-11-13)」의 8·9번(늦은 반영), 6번(속도 그래프 잘림), 덤(「LLM p50 0ms」)을 고친 기록이다. 무음 트랙. 브랜치 `fix/stats-refresh`, 기준 main `d2aa798`.

## 만든 것

- **설정을 바꾸면 보고서를 다시 읽는다.** `Stats` 는 받아쓰기가 끝났을 때(`dictation-finished`)에 더해 설정 알림(`config-reloaded`)에도 보고서를 다시 읽는다(`statsLogic.ts` `listenForStatsRefresh`). 「내 타이핑 속도」 저장과 「기본값으로」가 성공(`saved`)하면 결과를 받은 자리에서 다시 읽는다(`afterTypingSave`, `TypingSpeed` 의 `onSaved`). 거절·오류면 읽지 않는다.
- **LLM 시간 백분위는 LLM 요청을 실제로 보낸 발화만 센다.** core `stats::compute` 의 `speed.llm_ms` 가 입력 성공 발화 중 `llm_sent` 인 것만 넣는다: `llm_provider` 가 있거나, `llm_attempts_json` 에 `skipped_budget` 이 아닌 시도가 있다. CLI `talkloft stats`(사람용 줄 「LLM p50」과 `--json`)·MCP `get_stats`·앱 화면이 모두 이 함수 하나를 쓰므로 같이 바뀐다.
- **속도 그래프.** 선과 표식을 안쪽 칸(`lineFrame`)에 그린다. 사방에 표식 반지름 + 1(4) 만큼 띄워 양 끝·위아래 끝 점이 잘리지 않는다. 목표선이 있으면 오른쪽에 64 너비의 라벨 자리를 따로 두고, 「목표 2.00초」를 목표선 끝 오른쪽에 선과 같은 높이로 놓는다(`dominantBaseline="middle"`). 목표선은 그림 칸 너비만큼만 긋는다. 날짜 눈금도 그림 칸의 양 끝에 맞췄다. 색은 그대로 `--muted`·`--chart-*` 토큰이라 밝은·어두운 모양이 함께 따라간다.
- **설계 문서.** `stats-dashboard.md` 「지표」의 속도 행에 LLM 시간 규칙을, 「화면」에 다시 읽는 때(타이핑 속도 저장·기본값으로·`config-reloaded`)를 적었다.

## 브리프에 없던 판단

- **가르는 열은 `llm_attempts_json`(+ `llm_provider`)이다. 안정성의 「LLM 을 부른 발화」와 다르다.** 안정성은 `llm_provider` 가 있거나 사유가 `fallback_*` 인 발화를 센다. 이 정의에는 `fallback_no_provider`(체인이 비어 요청 없음)와 예산이 끝나 한 칸도 부르지 못한 `fallback_budget` 이 들어간다. 둘 다 `trace.rs` 가 `llm_ms` 를 0 근처로 남기므로(정리 단계에 들어가기만 하면 `llm` 이 채워진다) 그 정의로 가르면 「0ms」가 그대로 남는다. 「요청을 실제로 보냄」을 직접 담은 열은 시도 목록(`{provider, outcome, elapsed_ms}`)뿐이라 그것을 썼다. 결과를 낸 제공자가 있으면 시도 목록을 읽지 않고도 보낸 것으로 본다. 안정성의 정의는 폴백 비율의 분모라 그대로 두었다(브리프 범위 밖). 두 수가 다르다는 것을 시험(core·CLI)이 함께 단언한다.
- **`fallback_budget` 중 한 칸도 부르지 못한 발화도 뺀다.** 브리프는 `fallback_no_provider` 를 예로 들었다. 앞 칸이 실패한 뒤 예산이 끝난 `fallback_budget` 은 요청을 보냈으므로 센다.
- **보내고 실패해 원문으로 입력한 발화(`fallback_timeout` 등)는 센다.** 사용자가 LLM 을 기다린 시간이기 때문이다.
- **타이핑 속도를 저장하면 두 번 읽는다.** 쓰기 경로(`Services::write_settings`)가 저장마다 `config-reloaded` 를 내므로, 알림으로 한 번, 결과를 받고 한 번 읽는다. 앞 요청의 응답은 `latestOnly` 가 버린다. 브리프의 「저장이 성공하면 다시 읽는다」를 알림 전달(`emit` 실패는 무시된다)에 기대지 않고 지키려고 둘 다 두었다. 그 사이 「통계를 계산하는 중이에요」가 잠깐 보일 수 있다.
- **「기본값으로」도 다시 읽는다.** 타이핑 속도가 바뀌는 것은 같다.
- **화면 밖 변경은 이미 있는 `config-reloaded` 를 쓴다.** 새 이벤트를 만들지 않았다. 이 알림은 설정 화면·첫 실행 안내·YAML 가져오기(`settings_screen/commands.rs` 의 `Edit::Import` → `write`)·API 키 넣기와, 2초마다 보는 다른 프로세스(CLI)의 변경(`poll_settings`)에서 온다. 바뀐 키는 싣지 않으므로 `stats.*` 가 아닌 설정이 바뀌어도 보고서를 다시 읽는다(통계 탭이 열려 있을 때만). 다시 읽은 설정이 틀려 적용하지 못했을 때(`applied: false`)도 읽지만 보고서는 설정 DB 를 직접 읽으므로 해가 없다.
- **품질 추이 그래프도 같은 여백을 받는다.** `Lines` 하나를 함께 쓴다. 비율 1.0(위 끝)이나 첫날 점이 반쯤 잘리던 것도 함께 고쳐진다. 목표선이 없으면 오른쪽 라벨 자리는 두지 않는다.

## 검증

| 무엇 | 결과 |
| --- | --- |
| `cargo fmt --all --check` | 종료 코드 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 종료 코드 0 |
| `cargo test --workspace --no-fail-fast` | 종료 코드 0. 시험 바이너리 69개, **통과 1609, 실패 0**, 무시 55. 통과 수는 `test result` 줄 합계와 `... ok` 줄 수(1608 + 출력이 끼어 다음 줄로 밀린 `ok` 1)로 두 번 셌다 |
| 새 Rust 시험 | core `stats::tests::llm_time_counts_only_utterances_that_sent_a_request`, CLI `tests/stats.rs` `llm_time_leaves_out_utterances_without_a_request` — 2개, 위 1609 안에 든다 |
| `apps/desktop/ui`: `pnpm test` | **151 통과**, 실패 0(새 3개) |
| `pnpm typecheck`·`pnpm lint` | 종료 코드 0 둘 다 |
| 바인딩 | 명령·이벤트 타입과 그 문서 주석은 바꾸지 않았다. `cargo run -p talkloft-app --example export_bindings` 를 돌려 `bindings.ts` 가 그대로인 것(`git status` 에 없음)을 봤다 |
| 실제 앱·데이터 폴더·설정 DB | 띄우지도 건드리지도 않았다. CLI 시험은 임시 데이터 폴더만 쓴다 |

## 구분력

프로덕션 코드만 되돌리고 `--no-fail-fast` 로 돌렸다. 되돌린 뒤 작업본으로 복원하고 `git status` 에 이 작업의 파일만 남은 것을 봤다.

| 되돌림 | 실패한 시험 |
| --- | --- |
| core `stats/mod.rs` 를 `HEAD` 로(백분위가 `llm_ms` 를 모두 넣음) | core `llm_time_counts_only_utterances_that_sent_a_request`(n 4, p50 0), CLI `llm_time_leaves_out_utterances_without_a_request` |
| `listenForStatsRefresh` 가 `dictationFinished` 만 듣게 | `the report is read again when dictation finishes and when settings change elsewhere` |
| `afterTypingSave` 가 다시 읽지 않게 | `saving the typing speed reads the report again only when it was saved` |
| `lineFrame` 을 옛 기하로(여백 0, 라벨 x = 오른쪽 끝) | `line chart marks stay inside the chart and clear of the target label` |

**시험이 보지 않는 것.** `Stats.tsx` 의 연결(효과에서 `listenForStatsRefresh(events, read)` 를 부르는 것, `TypingSpeed` 가 `afterTypingSave(r, onSaved)` 를 부르는 것, `Lines` 가 `lineFrame` 의 칸에 그리는 것)만 되돌리면 실패하는 시험이 없다. UI 시험은 순수 함수만 돌리고(`node --test`) 화면을 그리는 시험 틀이 없다. 아래 「앱 화면 확인」이 그 몫이다.

## 앱 화면 확인 (병합 뒤 사람이 볼 것)

1. 「통계」를 연 채 「내 타이핑 속도」를 바꾸고 칸을 벗어나면, 기간을 바꾸지 않아도 「절약한 시간(추정)」 카드와 식 줄(「타이핑 속도 분당 …자」)이 새 값으로 바뀐다. 「기본값으로」도 같다. 0·빈칸을 넣으면 저장하지 않고 수치도 그대로다.
2. 통계 탭을 연 채 터미널에서 `talkloft settings import` 로 `stats.prices`(또는 `stats.typing_cpm`)를 바꾼 YAML 을 가져오면, 기간을 바꾸지 않아도 2초쯤 뒤 비용(또는 절약 시간)이 바뀐다. 「가져오기·내보내기」 탭에서 가져온 뒤 통계 탭으로 돌아와도 비용이 보인다(탭을 옮기면 새로 읽으므로 이것은 이번 수정 없이도 맞았다).
3. 「오늘」에 LLM 요청을 보내지 않은 발화(체인 없음, 또는 Anthropic 을 체인에 두고 키를 넣지 않음)만 있으면 속도 줄의 「LLM p50」이 「–」다. LLM 으로 정리한 발화가 있으면 그것들의 값이다. `talkloft stats` 의 「LLM p50」도 같은 값이다.
4. 속도 추이 그래프에서 오른쪽 끝(마지막 날)과 왼쪽 끝 점의 원이 온전히 보이고, 「목표 2.00초」 라벨이 목표선 오른쪽 끝에 선과 같은 높이로, 점과 겹치지 않게 있다. 품질 추이 그래프에서 비율 100% 인 점도 위가 잘리지 않는다. 밝은 모양과 어두운 모양 둘 다에서 본다.
5. 타이핑 속도를 저장할 때 「통계를 계산하는 중이에요」가 잠깐 깜박이는지 본다(위 「두 번 읽는다」). 거슬리면 알림 쪽만 남기는 것을 따로 정한다.

## 리뷰 반영 1회차

리뷰(f463695)의 지적 셋에 대한 코디네이터 판정대로 고쳤다. 위 절들의 `llm_attempts_json` 기준은 이 절로 대체된다.

- **[중요] LLM 시간을 가르는 열을 `llm_params_json` 으로 바꿨다.** 키가 없는 Anthropic 칸은 요청 없이 `Auth` 로 끝나 `llm_attempts_json` 에 `{"outcome":"auth","elapsed_ms":0}` 으로 남는다(`crates/llm/src/anthropic.rs` `request_params` 가 `None`). 앞 기준(`skipped_budget` 이 아닌 시도가 있음)은 이 발화를 넣어, 키를 안 넣은 사용자에게 「LLM p50 0ms」가 그대로 남았다. 이제 `llm_sent` 는 `llm_provider` 가 있거나 `llm_params_json` 이 빈 배열이 아닌 발화다. 이 열은 요청을 만든 제공자만 싣고 예산으로 건너뛴 칸·키 없는 칸은 빠지며, 하나도 없으면 NULL 이다(playground.md 「`llm_params_json`」, `trace.rs` `sent_params`). `0001_init.sql` 부터 있는 열이라 옛 행도 같은 판정을 받는다. store `StatsRow`·`STATS_SQL` 에 열을 더했고, `stats-dashboard.md` 「속도」 행의 괄호 설명을 이 열로 고쳤다. 실패·시간 제한으로 끝난 시도(`fallback_timeout` 등)는 요청을 만들었으므로 계속 센다. 안정성의 「LLM 을 부른 발화」는 그대로다.
- **[사소] `onSaved` 는 늘 지금의 `read` 를 부른다.** `Stats` 가 `read` 를 `readRef` 에 담고 `onSaved={() => readRef.current()}` 로 넘긴다. 칸에 값을 넣은 채 기간 버튼을 누르면(blur 에서 저장 시작, click 에서 새 기간 읽기) 저장을 시작한 렌더의 옛 `read` 가 가장 최근 요청이 되어 옛 기간 보고서가 새 기간 위에 뜰 수 있었다. 저장 결과 쪽 읽기는 `emit` 실패에 대비해 남겼다.
- **[사소] `Stats.tsx` 연결을 시험이 보지 않는 것**은 그대로 둔다. 병합 뒤 앱 화면 확인 몫이다. 이번 `readRef` 도 같다.

### 시험

| 시험 | 보는 것 |
| --- | --- |
| core `llm_time_counts_only_utterances_that_sent_a_request`(고침) | 행 하나를 더함: `auth` 시도 하나, `llm_params_json` 없음, `llm_ms` 0, `fallback_auth` → 빠짐. 보낸 두 행에 `llm_params_json` 을 채움. 안정성 `llm_called` 는 5 |
| store `stats::tests::rows_carry_the_sent_llm_params`(새) | `stats_rows` 가 `llm_params_json` 을 그대로 싣고, 없으면 `None` |
| CLI `llm_time_leaves_out_utterances_without_a_request`(고침) | 보낸 행에 `llm_params_json` 을 채움(실제 기록과 같은 모양). 단언은 그대로 |

### 검증

| 무엇 | 결과 |
| --- | --- |
| `cargo fmt --all --check` | 종료 코드 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 종료 코드 0 |
| `cargo test --workspace --no-fail-fast` | 종료 코드 0. 시험 바이너리 69개, **통과 1610, 실패 0**, 무시 55(새 store 시험 1개만큼 늘었다). `... ok` 줄 1609 + 출력에 밀린 `ok` 1줄로 한 번 더 셌다 |
| `apps/desktop/ui`: `pnpm test` | **151 통과**, 실패 0 |
| `pnpm typecheck`·`pnpm lint` | 종료 코드 0 둘 다 |
| 바인딩 | 명령·이벤트 타입은 바꾸지 않았다(`StatsRow` 는 바인딩에 없다) |

### 구분력

작업본을 스크래치에 복사해 두고 되돌린 뒤 복사본으로 복원했다. 복원 뒤 같은 시험이 통과하고 `git status` 에 이 작업의 파일만 남은 것을 봤다.

| 되돌림 | 실패한 시험 |
| --- | --- |
| core `llm_sent` 를 앞 판(`llm_attempts_json` 에 `skipped_budget` 이 아닌 시도) 기준으로 | core `llm_time_counts_only_utterances_that_sent_a_request` |
| core `stats/mod.rs` 를 main(`d2aa798`)으로 | 같은 시험 |
| store `stats_row` 가 `llm_params_json` 을 읽지 않게(`None`) | store `rows_carry_the_sent_llm_params` |

`readRef` 는 되돌려도 실패하는 시험이 없다(위 지적 3).

## 남은 것

- `fallback_no_provider` 를 폴백으로 보는지가 자리마다 다르다. 통계 안정성(`is_fallback`)과 `traces list --fallback` 은 폴백으로 세고, 미리보기 `PreviewOnChange`(`preview.rs` `output_mode`)는 「LLM 을 쓰지 않는 설정」이라 폴백으로 보지 않는다. 이번 작업 범위 밖이라 두었다. 맞추려면 코디네이터가 정한다.

## 병합 뒤 실제 앱 확인 (2026-11-14)

main `9adebeb` 빌드로 봤다. 타이핑 속도 저장·「기본값으로」가 곧바로 절약 시간을 바꾸고, CLI 로 `stats.prices` 를 가져오면 약 1초 뒤 비용이 바뀌며, LLM p50 이 0ms 가 아니다(오늘 497ms, 30일 541ms, 앱·CLI 같음). 그래프 끝 점과 「목표 2.00초」 라벨은 어두운 모양에서 온전하다. 밝은 모양과 「계산하는 중」 깜박임은 보지 못했다.
