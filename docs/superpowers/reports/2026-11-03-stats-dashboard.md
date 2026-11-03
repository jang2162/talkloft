# 통계 대시보드 판단 기록

- 트랙: 무음 트랙 순서 5([D-53](../../adr/d-53-two-track-roadmap.md)), 로드맵 9단계([D-18](../../adr/d-18-stats-dashboard.md)). 브랜치 `jang2162/silent-stats`(main `fa750ab` 에서 시작).
- 계획: [2026-11-03-stats-dashboard](../plans/2026-11-03-stats-dashboard.md). 설계 원본: [stats-dashboard](../../guides/design/stats-dashboard.md)(이번에 「지금」을 말하게 고쳤다).

## 만든 것

| 자리 | 내용 |
| --- | --- |
| store `stats.rs`(새) | `StatsQuery`·`StatsRow`·`Store::stats_rows`(`ReadOnlyStore` 도). SQL 이 기간(`created_at` 인덱스 범위 — 열린 쪽은 끝값으로 채워 `?1 IS NULL OR …` 꼴을 피함)·프로필·앱·톰스톤을 거르고, 행마다 글자·단어 수(텍스트는 store 밖으로 나가지 않는다), 살아 있는 사용자 수정(`history_edit`·`fix_last`) 여부, 숫자 열, 작은 JSON 열을 고른다. `Store::recent_utterances_of(app, profile, limit)`(`IS` 비교 — 빈 열도 고른다) |
| core `stats/`(새) | `Period`·`Range`·`parse_period`(기간 문법·화면 범위 → UTC 경계, 로컬 0시), `StatsSettings::from_config`, `report`·`report_with`(앞 기간도 읽음), 순수 `compute` → `StatsReport`(serde). 지표 8묶음 + 일별 칸 + 앱·프로필별 + `--by` 묶음 + 프로필별 말투 변화. 폴백·말투 판정은 플레이그라운드와 같은 함수(`fell_back_parts`·`tone_changed_parts` 로 나눔). 의존 `jiff` 를 더함(워크스페이스 판, 시간대는 값으로 받는다) |
| config | `stats.typing_cpm` 0 거부, 단가 음수·유한하지 않음 거부(검증). 스키마·기본 YAML·JSON Schema 에는 1단계부터 있었다 — 바꾸지 않았다 |
| CLI `talkloft stats`(새) | `--since`·`--until`(기간 또는 `YYYY-MM-DD`)·`--by`·`--profile`·`--app`·`--data-dir`·`--json`. 기록 DB 는 `traces` 와 같은 읽기 전용 열기, 설정 DB 는 읽기 전용. 시간대 `TimeZone::system()`. 로그는 `--data-dir` 를 따른다(`main.rs`). 값 함수 `stats_report` 를 MCP 와 같이 쓴다 |
| MCP `get_stats`(새, 도구 11개째) | 인자 `since`·`until`·`group_by`·`profile`·`app`(엄격). `Backend::stats(StatsRequest)` — 기간 문법은 기기 시간대가 필요해 CLI 가 푼다. `--redact` 허용 목록 `GET_STATS`. `mcp --> runtime` 간선 없음(mcp 는 core 만) |
| 앱 | `stats.rs`(범위 → 기간, 보고서 JSON 문자열), 명령 `stats_report`·`filtered_history`, 오류 코드 `stats_period`, `ScreenView.typing_cpm`·`ScreenEdit::SetTypingCpm`·`ScreenField::TypingCpm`, 경로 `ROUTES.stats`. 바인딩 재생성 |
| UI | 「통계」 탭(`Stats.tsx`): 기간 다섯·프로필·앱 필터, 「내 타이핑 속도」 칸과 기본값 안내, 요약 카드(지난 기간 증감), 절약 시간 식, 일별 막대(프로필별 쌓음), 요일×시간 히트맵, 속도·품질 선(목표선 2초), 앱·프로필별 표(행 → 기록 화면), 비용 표와 단가 안내, 사전. SVG 직접(새 의존 없음). 순수 함수 `statsLogic.ts`. 기록 화면은 `#/history/filter/<앱>/<프로필>` 을 받는다 |
| 문서 | stats-dashboard.md(빈 곳을 메우고 「지금」으로), config.md(검증 규칙, 「설정 화면: 통계의 타이핑 속도」), playground.md(MCP 표·CLI 표·`--redact` 문단), storage.md·workspace.md·onboarding.md 한 줄씩, 계획 |

## 브리프·설계에 없던 판단

계획 「설계의 빈 곳과 정한 것」 표가 원본이다. 요점과 그 뒤에 생긴 것:

- **입력 성공** = `inserted`·`insert_unconfirmed`·`clipboard_only`. 사용량·절약·패턴·품질·속도·사전은 이 집합, 안정성·비용은 모든 발화.
- **사용자 수정 비율**은 `history_edit`·`fix_last` 만 센다. `preview_edit` 수정은 「미리보기에서 고친 비율」(`preview_edit_count`)이 센다 — 두 비율이 같은 수정을 두 번 세지 않게. `traces list --corrected`(아무 출처)와 기준이 다르다.
- **폴백**은 설계 열(`llm_skipped_reason` 의 `fallback_*`)로 비율을 내고, `traces list --fallback` 과 같은 판정을 `provider_failures` 로 따로 싣는다.
- **기간**: CLI `--since 7d` 는 지금부터 168시간(`traces` 와 같은 뜻), 화면의 「7일」은 오늘을 포함한 달력 7일(첫날 0시부터). 둘이 다르다는 것을 설계 문서에 적었다. `--until YYYY-MM-DD` 는 그날을 포함한다.
- **시간대**는 core 에 `jiff::tz::TimeZone` 값으로 넘긴다(core 가 OS 를 읽지 않게). core 에 `jiff` 의존을 더했다 — config·store 가 이미 쓰는 워크스페이스 판이다.
- **집계 위치**: SQL 은 거르기·행별 값, 합계·백분위·날짜 칸은 core. D-18 「SQL로 바로 계산」을 「집계 테이블 없이 기록에서 바로」로 읽었다(아래 「설계와 다르게 한 것」).
- **결과 전달**: 앱 명령은 JSON 문자열을 돌려주고 화면이 `statsLogic.ts` 의 타입으로 읽는다. specta 에 `serde_json::Value` 기능을 켜지 않으려고 — 그 대가로 TS 타입은 손으로 맞춘다(「남은 것」).
- **프로필별 말투 변화**(`quality.profiles`)를 보고서에 더했다. 말투 안내(입력 5건 이상·20% 이상, 판단값)를 화면이 고르는 데 필요했다.
- **표 행 → 기록 화면**은 「앱·프로필별」 표(수정 비율이 있는 표)의 행이다. 빈 앱·프로필은 경로에 `-` 로 적고, 기록 화면은 `IS` 비교로 그 빈 칸의 발화만 보인다.
- **`typing_cpm` 화면**은 기본 설정 절이 아니라 「통계」 탭 맨 위다. 첫 실행 안내는 고치지 않았다(onboarding.md 「선택 단계」가 이 칸을 가리키게 한 줄 고침).
- **`--by` 묶음**에는 입력 성공이 0인 칸(예: 취소만 있는 프로필 없음 칸)도 남는다 — 토큰·비용은 모든 발화로 세기 때문이다.
- **파일 이름**: `Stats.tsx` 와 `stats.ts` 가 macOS 의 대소문자 무시 파일 시스템에서 겹쳐(`tsc` TS1149) 순수 함수 파일을 `statsLogic.ts` 로 했다.

## 설계와 다르게 한 것

없음(해석 하나). D-18 결정의 「SQL로 바로 계산」을 「집계 테이블 없이 기록에서 바로」로 읽어, SQL 은 기간·필터·톰스톤·행별 값까지 하고 합계는 core 가 한다. 로컬 날짜 칸(서머타임 포함)과 백분위는 어차피 코드가 해야 하고, 개인 사용량에서 행을 한 번 훑는 비용이 작다. 새 결정 문서는 쓰지 않았다 — 코디네이터가 결정의 문구와 어긋난다고 보면 새 번호로 보완한다(쓰기 직전에 번호를 다시 본다: 지금 main D-56, `jang2162/feat-preview` D-52).

## 검증

| 무엇 | 결과 |
| --- | --- |
| `cargo test --workspace --no-fail-fast -- --skip paste::macos` | 종료 코드 0. 시험 바이너리 69개, **통과 1510, 실패 0**, 무시 55(모델·하드웨어가 있어야 도는 것). 0개짜리 결과 11개는 시험 없는 doc-test 등 |
| 새로 더한 Rust 시험 | store 6, core 14, config 2, CLI `tests/stats.rs` 5, CLI `tests/mcp.rs` 1, mcp 단위 2(기존 2개 고침: 도구 목록 11개, 인자 전달) , 앱 3 — 33개. 모두 위 1510 안에 든다 |
| `apps/desktop/ui`: `pnpm test` | **103 통과**, 실패 0(새 10개) |
| `pnpm typecheck`·`pnpm lint` | 종료 코드 0 둘 다 |
| `cargo fmt --all --check` | 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 |
| 바인딩 | `cargo run -p talkloft-app --example export_bindings` 뒤 `git status` 깨끗(커밋본과 같다) |
| 설계 예시 YAML | `talkloft-config --test doc_examples` 7 통과(stats-dashboard.md 의 YAML 조각 포함) |
| 실제 데이터 폴더 | 이번 작업이 쓴 것 없음. CLI 는 `Sandbox`(임시 `HOME`)와 임시 `--data-dir` 로만 돌렸다. `~/Library/Application Support/talkloft/data/logs/app-20261103.log` 가 작업 중에 바뀌었지만 내용은 사용자가 띄운 앱의 `secure_input` 줄이다 |

## 구분력

프로덕션 코드 한 곳을 되돌리고 `--no-fail-fast` 로 돌려 새 시험이 실패하는지 봤다. 매번 `git checkout -- <파일>` 로 되돌리고 `git status` 가 깨끗한지 봤다. 되돌림이 쓰기 경로를 만든 것(CLI `rw-open`·`rw-write`)은 시험의 임시 폴더 안에만 썼다.

| 되돌림 | 실패한 시험 |
| --- | --- |
| store: `deleted_at IS NULL` 제거 | `rows_skip_tombstones_and_keep_order` |
| store: 수정의 `deleted_at IS NULL` 제거 | `only_live_user_corrections_count` |
| store: 수정 출처 거르기 제거 | `only_live_user_corrections_count` |
| store: `recent_utterances_of` 의 프로필 `IS` → 「없으면 거르지 않음」 | `recent_of_matches_app_and_profile_including_empty` |
| core: 입력 성공 판정을 모든 상태로 | `undelivered_utterances_are_left_out_of_usage_but_counted_for_stability`, `dictionary_top_and_unused` |
| core: 백분위 `ceil` → `floor` | `percentile_is_nearest_rank`, `speed_spreads_and_daily_fill` |
| core: 절약 식에서 미리보기 시간 뺌 | `saved_time_follows_the_formula` |
| core: 히트맵을 UTC 로 | `days_and_heatmap_use_local_time` |
| core: 로컬 날짜를 UTC 로 | `days_follow_daylight_saving`, `days_and_heatmap_use_local_time`, `speed_spreads_and_daily_fill` |
| core: 단가를 아무 제공자의 것으로 | `cost_needs_a_price_otherwise_tokens_only` |
| core: 앞 기간 시작을 없음으로 | `previous_period_counts_only_the_period_before` |
| core: `until` 날짜가 그날을 포함하지 않게 | `period_syntax_uses_local_midnight` |
| core: 프로필별 말투에서 횟수 빼기 | `quality_rates` |
| config: `typing_cpm == 0` 검사 끔 | `typing_speed_must_be_positive` |
| config: 음수 단가 검사 끔 | `prices_must_be_non_negative_numbers` |
| CLI: 오류 전에 표준 출력에 `{` 를 씀 | `failures_leave_stdout_empty`(+ JSON 시험 2개) |
| CLI: 통계 경로에 쓰기 열기로 기기 행 쓰기를 끼움 | `does_not_write_the_history_db`, `failures_leave_stdout_empty` |
| mcp: 허용 목록에 `dictionary.**` 추가 | `get_stats_redacts_rule_strings_but_keeps_apps_profiles_and_providers`(단위), `get_stats_equals_stats_json_and_redacts_rules`(실행 파일) |
| mcp: `pattern.apps[].key` 제거 | `get_stats_redacts_rule_strings_but_keeps_apps_profiles_and_providers` |
| 앱: 화면의 `cpm == 0` 거부 끔 | `typing_speed_is_one_key_and_resets_to_the_default`(설정 검증이 다른 문구로 거부해 문구 단언이 잡는다) |
| 앱: 「기본값으로」가 300 을 씀 | `typing_speed_is_one_key_and_resets_to_the_default` |
| 앱: 빈 문자열 필터를 그대로 넘김 | `reads_the_app_store_and_keeps_text_out` |
| UI: 증감 색을 늘 `ok` | `change against the previous period` |
| UI: 말투 안내 5건 문턱 제거 | `tone hints need five dictations and a fifth of them changed` |
| UI: 기록 경로 퍼센트 인코딩 제거 | `table rows lead to the history of that app and profile` |
| UI: 직접 지정의 끝일 < 시작일 허용 | `range choices become command ranges; a bad custom range is not sent` |
| UI: 막대 쌓기의 위치 누적 제거 | `stacked bars scale to the busiest day and stack profiles bottom up` |
| UI: 히트맵 범위 검사 제거 | `heatmap grid is weekday by hour` |
| UI: `#/stats` 경로 해석 제거(`logic.ts`) | `table rows lead to the history of that app and profile` |

실패하지 않은 되돌림 하나: CLI 에서 **쓰기 없이** 쓰기 열기(`Store::open`)만 끼운 것은 `does_not_write_the_history_db` 가 잡지 못했다(현재 판 DB 를 쓰기 열기로 열기만 하면 파일이 바뀌지 않는다). 시험을 「파일·WAL 바이트가 그대로」로 다시 쓰고, 실제 쓰기를 끼운 되돌림(`rw-write`)으로 실증했다. 「쓰기 메서드를 부를 수 없음」은 `ReadOnlyStore` 타입이 지킨다(기존 `compile_fail` doc-test).

## dev 평가가 필요 없는 근거

STT·사전·LLM 정리 경로와 그 설정(내장 기본값·기본 YAML)을 바꾸지 않았다. 바뀐 것은 기록을 읽는 길(store 질의 두 개), 새 계산 모듈, 새 CLI·MCP·화면, 설정 검증 두 줄(`typing_cpm` 0·음수 단가 거부 — 기본값 300·빈 단가에 닿지 않는다)이다. 정리 결과가 달라질 길이 없다.

## 남은 것

- **비용은 실제보다 적게 나올 수 있다**: 기록은 성공한 제공자의 토큰만 남긴다(`trace.rs`). 체인에서 실패한 시도의 토큰도 세려면 `llm_attempts_json` 에 시도별 토큰을 남기는 변경이 필요하다(음성 트랙과 겹치지 않는 core `trace.rs` 몫이지만 설계 변경이라 이번에 하지 않았다). 화면·설계에 그렇게 적었다.
- **미리보기 지표**는 main 기록에 값이 없다(D-19 미리보기는 `jang2162/feat-preview`). 병합되면 따로 손댈 것은 없다 — `output_mode`·`preview_edit_count`·`preview_ms` 를 이미 센다.
- **TS 타입은 손으로 맞춘다**: `statsLogic.ts` 의 `StatsReport` 가 core `StatsReport` 와 같아야 한다. 어긋나면 시험이 잡지 않는다. specta 에 `serde_json` 기능을 켜거나 core 타입 모양을 시험으로 고정하는 것은 다음에 볼 일이다.
- **playground.md 334줄**(로드맵 표의 C 칸)은 「도구 10개」라고 적혀 있다. C 가 만든 것의 기록이라 고치지 않았다 — 지금은 11개다.
- **차트 축**은 첫날·끝날 날짜와 목표선만 적는다(세로 축 눈금 없음). 값은 막대·칸에 마우스를 올리면 `<title>` 로 보인다.
- **AGENTS.md(생성물)의 로드맵 문장**(「무음 트랙 … → 통계」)은 병합 뒤 코디네이터가 `.ruler` 원본에서 고칠 몫이다.

## 앱 화면 확인 (소리 없이 화면만)

띄워 보지 않았다(브리프 「하지 않는 것」). 사람이 볼 것:

1. 설정 창 탐색 막대에 「통계」가 「기록」 다음에 있고, 누르면 `#/stats` 로 간다.
2. 기록이 있는 데이터 폴더에서: 기간 다섯 버튼(오늘·7일·30일·전체·직접 지정)을 바꿀 때마다 수치가 바뀌고, 「직접 지정」에서 끝일을 시작일보다 앞으로 고르면 보내지 않고 안내가 뜬다.
3. 요약 카드 넷과 「지난 기간보다 …」(전체에서는 없음), 절약 시간 식 줄.
4. 일별 막대가 프로필 색으로 쌓이고 범례가 맞다. 밝은·어두운 모양 둘 다에서 막대·선·히트맵이 보인다(`--chart-1…6`).
5. 히트맵의 요일 줄이 월~일, 시간 눈금 0·6·12·18·23.
6. 속도 선에 점선 목표선 「목표 2.00초」.
7. 「앱·프로필별」 표의 앱 이름을 누르면 기록 화면이 「앱 … · 프로필 … 의 기록만」 안내와 함께 그 발화만 보이고, 「모든 기록 보기」로 돌아간다.
8. 「내 타이핑 속도」: 처음에는 「기본값」 배지와 안내, 값을 바꾸고 칸을 벗어나면 저장되고 절약 시간이 바뀐다. 0 을 넣으면 저장하지 않는다. 「기본값으로」.
9. 비용 표: 단가 없는 제공자는 「단가 없음」 배지. `stats.prices` 를 YAML 로 가져온 뒤 비용이 보인다.
10. 받아쓰기를 한 번 하면(소리 필요 — 아래 묶음) 통계가 다시 읽힌다.

## 음성 확인 묶음

필수 아님. 위 10번(받아쓰기 끝나면 다시 읽기)만 소리가 있어야 확인된다 — `dictation_finished` 이벤트를 듣는 같은 길을 기록 화면이 이미 쓴다.

## 지침 보고

1. **무엇**: zsh 에서는 따옴표 없는 변수도 단어로 나뉘지 않는다. 인자 묶음을 `C="-p crate --lib x"; cargo test $C` 처럼 넘기면 한 인자로 가서 `cargo` 가 명령줄 오류로 끝나고, 출력을 `grep "test result"` 로 거르는 스크립트는 「실패 없음」처럼 보인다(구분력 실증 첫 시도가 이렇게 빈 결과를 냈다). **어디**: `docs/guideline/base/` 의 「수를 셀 때는 두 번 세고 표본을 열어 본다」 절(사본이라 `guideline propose` 로). **넣을 문장**: 「zsh 는 따옴표 없는 `$VAR` 도 나누지 않는다. 여러 인자를 변수로 넘기지 말고 그대로 적거나 배열(`args=(-p x); cmd "${args[@]}"`)을 쓴다. 거른 출력이 비었으면 명령 자체가 돌았는지(종료 코드·요약 줄)부터 본다.」
2. **무엇**: macOS 기본 파일 시스템은 대소문자를 가리지 않아 `Foo.tsx` 와 `foo.ts` 를 한 폴더에 두면 `tsc` 가 TS1149 로 실패한다. **어디**: 이 저장소의 `.ruler` UI 관례 자리(있으면 `docs/guides/design/workspace.md` 「데스크톱 UI」). **넣을 문장**: 「`ui/src` 의 한 폴더에 대소문자만 다른 파일 이름을 두지 않는다(화면 컴포넌트 `Foo.tsx` 의 순수 함수는 `fooLogic.ts` 처럼).」
