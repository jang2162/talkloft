# 통계 대시보드 구현 계획

- 트랙: 무음 트랙 순서 5([D-53](../../adr/d-53-two-track-roadmap.md)), 로드맵 9단계. 브랜치 `jang2162/silent-stats`.
- 설계 원본: [stats-dashboard](../../guides/design/stats-dashboard.md)(전부), [D-18](../../adr/d-18-stats-dashboard.md), [storage](../../guides/design/storage.md) 「`utterance`」·「`correction`」·「운영」, [config](../../guides/design/config.md), [playground](../../guides/design/playground.md) 「MCP 서버」, [logging](../../guides/design/logging.md).
- 판단 기록: [2026-11-03-stats-dashboard](../reports/2026-11-03-stats-dashboard.md).

## 고치지 않는 파일

음성 트랙 몫(D-53): `apps/desktop/src-tauri/src/dictation/`, `crates/core/src/preview.rs`, `apps/desktop/ui/src/preview/`, `docs/guides/design/floating-ui.md`, `docs/guides/design/selection-context.md`. 이번 작업은 공개 구조체에 필드를 더하는 대신 새 타입·새 함수를 둔다. 필드를 더하는 것은 `ScreenView`·`ScreenEdit`·`ScreenField`·`Routes` 뿐이고, 넷 다 `dictation/` 이 리터럴로 만들지 않는다(`grep` 으로 확인).

## 기록에 있는 재료

| 지표 재료 | 열 | main 기록에 값이 있나 |
| --- | --- | --- |
| 글자·단어 수 | `final_text` | 있다 |
| 말한 시간 | `audio_ms` | 있다 |
| 처리 대기 | `latency_ms` | 입력한 발화에 있다 |
| STT 꼬리·LLM 시간 | `stt_tail_ms`, `llm_ms` | 있다(`llm_ms` 는 LLM 단계를 거친 발화만) |
| 미리보기 시간·고친 조각 | `preview_ms`, `preview_edit_count`, `output_mode` | main 에는 미리보기가 없어 비어 있다(음성 트랙 `jang2162/feat-preview`). 비어 있으면 0·「해당 없음」으로 보인다 |
| 토큰 | `llm_input_tokens`, `llm_output_tokens` | 성공한 제공자의 것만 있다. 실패한 시도의 토큰은 기록에 없다 — 비용은 그만큼 적게 나온다(판단 기록 「남은 것」) |
| 말투 변화 | `tone_shift`, `ending_changes` | LLM 결과가 있는 발화만 |
| 출력 검사 | `guard_json`(응답마다 `passed`) | LLM 응답이 검사까지 간 발화만 |
| 폴백 | `llm_skipped_reason`, `llm_attempts_json`, `stt_params_json.failed_attempts` | 있다 |
| 사전 | `dictionary_hits_json`(`match` 별) | 있다 |
| 수정 | `correction`(톰스톤 아님, `source`) | 있다 |

## 설계의 빈 곳과 정한 것

| 빈 곳 | 정한 것 | 근거 |
| --- | --- | --- |
| 「입력 성공」 | `status` 가 `inserted`·`insert_unconfirmed`·`clipboard_only` 인 발화(= `final_text` 가 있는 발화). 사용량·절약·패턴·품질·속도·사전은 이 집합으로 센다. 안정성(상태별 건수·폴백)과 비용은 톰스톤이 아닌 모든 발화로 센다 | 셋 다 사용자가 결과 텍스트를 받았다(클립보드에만 남은 것도 사용자가 붙여 넣는다). `empty`·`cancelled`·`failed` 는 입력한 것이 없다. 토큰은 입력이 실패해도 썼으므로 비용은 상태를 가리지 않는다 |
| 글자 수·단어 수 | 글자 = `final_text` 의 유니코드 스칼라 수(공백 포함, SQLite `length()` 와 같은 값), 단어 = 공백으로 나눈 조각 수. 수정 텍스트가 아니라 실제로 입력한 `final_text` | 「입력한 글자 수」. 공백도 타이핑한다 |
| 절약한 시간 식 | 발화마다 `글자 수 × 60000 / typing_cpm − (audio_ms + latency_ms + preview_ms)`(ms, 빈 값은 0)을 입력 성공 발화로 더한다. 음수도 그대로 둔다(타이핑이 더 빨랐다). 결과에 식과 `typing_cpm` 을 싣는다 | 설계 식 그대로. `latency_ms` 는 키를 뗀 뒤 입력(미리보기면 미리보기가 뜰 때)까지라 「처리 대기」, `preview_ms` 는 그 뒤 입력까지라 둘이 겹치지 않는다 |
| 기간과 시간대 | 기록은 UTC 밀리초. 기간은 `[since, until)` 반열린 구간이다. 일별 칸·요일×시간 칸·날짜로 준 기간 경계는 실행하는 기기의 로컬 시간대(`jiff::tz::TimeZone::system()`)로 나눈다. 시간대는 core 에 값(`jiff::tz::TimeZone`)으로 넘긴다 — core 는 OS 를 읽지 않는다(규칙 1). 결과에 시간대 이름을 싣는다 | 「월요일 아침에 많이 쓴다」는 로컬 시각의 말이다. 서머타임이 있는 시간대에서도 하루가 23·25시간이 될 수 있어 오프셋 하나로 나누지 않는다 |
| CLI 기간 문법 | `--since`: `30m`·`12h`·`7d`·`2w`(지금부터 거슬러, `traces --since` 와 같은 뜻) 또는 `YYYY-MM-DD`(그날 로컬 0시). 없으면 처음부터. `--until`: 같은 기간 문법(지금부터 거슬러) 또는 `YYYY-MM-DD`(그날을 포함 — 다음 날 로컬 0시까지), 없으면 지금 | `traces` 와 같은 문법을 쓰고, 달력 기준이 필요하면 날짜로 준다 |
| 화면 기간 | 오늘(오늘 로컬 0시부터), 7일·30일(오늘을 포함한 달력 7·30일, 그 첫날 로컬 0시부터), 전체, 직접 지정(시작일·끝일 포함). 화면은 범위 종류만 보내고 경계는 앱(Rust)이 계산한다 | 막대·히트맵이 날짜 칸이라 첫날이 잘리지 않게 한다. CLI 의 `7d`(168시간)와 다르다는 것을 설계 문서에 적는다 |
| 지난 기간 대비 | 시작이 있는 기간이면 같은 길이의 바로 앞 구간 `[since − (until − since), since)` 을 같은 필터로 센 요약(횟수·글자 수·절약 시간·비용)을 `previous` 로 싣는다. 전체 기간이면 `null`. 증감 표시는 화면이 계산한다 | 「지난 기간」의 가장 단순한 뜻 |
| 톰스톤 | `utterance.deleted_at IS NULL` 만 센다. 수정은 톰스톤이 아닌 행만 본다 | storage.md 톰스톤 규칙 |
| 사용자 수정 비율 | 입력 성공 발화 중 `source` 가 `history_edit`·`fix_last` 인 살아 있는 수정이 하나라도 있는 비율. 미리보기 수정(`preview_edit`)은 「미리보기에서 고친 비율」(`preview_edit_count > 0` / `output_mode = preview`)로 따로 센다 | 두 비율이 같은 수정을 두 번 세지 않게 한다 |
| 말투 변화 비율 | 입력 성공 발화 중 말투 판정이 있는 것(`ending_changes` 가 있음)을 분모로, `tone_changed`(플레이그라운드와 같은 판정: 등급 변화 또는 어미 변화)를 분자로 | `traces list --tone-changed` 와 같은 기준 |
| 출력 검사 실패 비율 | 입력 성공 발화 중 `guard_json` 에 보고서가 있는 것을 분모로, 보고서 하나라도 `passed: false` 인 것을 분자로 | 체인이 다음 제공자로 넘어가 성공해도 검사 실패는 있었다 |
| 폴백 | `llm_skipped_reason` 이 `fallback_*` 인 발화 ÷ LLM 을 부른 발화(`llm_provider` 가 있거나 사유가 `fallback_*`). 사유별 건수는 `llm_skipped_reason` 전체(`short_utterance`·`disabled` 포함)로 센다. 따로 `provider_failures`(`traces list --fallback` 과 같은 판정: 체인 안 실패·STT 실패 포함)를 싣는다 | 설계 「폴백 비율과 사유별 건수」. 기록 화면·`traces` 로 내려가 볼 때 같은 수가 나오게 판정을 하나 더 싣는다 |
| 백분위 | 최근접 순위(nearest-rank): 오름차순 정렬 뒤 `ceil(q × n)` 번째 값. 값이 없으면 `null` | 보간이 없어 실제로 있었던 지연값이다 |
| 비용 | 제공자 ID·모델별 입력·출력 토큰 합. 단가는 지금 설정의 `stats.prices[제공자 ID]`. 단가가 있으면 `입력 / 1e6 × input_per_mtok + 출력 / 1e6 × output_per_mtok`, 없으면 비용 `null` 이고 토큰만. 통화별 합계를 따로 낸다(통화가 없는 단가는 `null` 통화). 토큰이 비어 있는 발화 수(`missing_tokens`)를 함께 싣는다 | 설계 「없으면 비용 대신 토큰만」. 통화를 섞어 더하지 않는다 |
| 사전 | 입력 성공 발화의 `dictionary_hits_json` 의 `match` 를 센다(같은 발화에 두 번이면 2). 많이 쓰인 규칙 10개(횟수 내림, 같으면 `match` 순), 안 쓰인 규칙은 지금 설정의 치환 규칙 중 기간 안에 한 번도 맞지 않은 것 | 「한 번도 안 쓰인 규칙」은 지금 있는 규칙이어야 정리할 수 있다 |
| `--by` | `day`·`profile`·`app`·`provider`(LLM 제공자, 없으면 `null`)로 묶은 `groups` 배열을 더한다. 칸마다 횟수·글자·단어·말한 시간·절약 시간·수정 비율·지연 p50·p90(입력 성공 발화), 토큰·비용(모든 발화). 없으면 `groups` 를 싣지 않는다. 나머지 영역은 `--by` 와 상관없이 늘 싣는다 | 화면의 영역 8개가 늘 같은 값을 받는다. `--by` 는 에이전트가 표 하나를 고르는 길이다 |
| 집계 위치 | store 에 `stats_rows(since, until, profile, app)`: SQL 이 기간(`created_at` 인덱스)·필터·톰스톤 제외와 행별 값(글자·단어 수, 사용자 수정 여부, 숫자 열, 작은 JSON 열)을 고른다. 받아쓴 텍스트는 store 밖으로 나가지 않는다(`StatsRow` 에 텍스트가 없다). core `stats` 가 그 행으로 합계·백분위·날짜 칸·식을 계산하는 순수 함수다(DB 를 모른다). CLI·MCP·앱은 같은 core 함수를 부른다 | 로컬 날짜 칸과 백분위는 코드가 해야 하고, 개인 사용량(하루 수백 건)에서는 행을 한 번 훑는 비용이 작다. D-18 「SQL로 바로 계산」은 「집계 테이블 없이 기록에서 바로」로 읽는다(`daily_stats` 는 넣지 않는다) |
| 결과 모양 | core 의 `StatsReport` 를 `serde_json` 으로 낸 값 하나. CLI `--json`, MCP `get_stats`, 앱 화면이 같은 값을 받는다(앱 명령은 JSON 문자열을 돌려주고 화면이 읽는다 — specta 에 `serde_json::Value` 기능을 켜지 않는다) | 「같은 수치를 앱 화면, CLI, MCP로」 |
| `typing_cpm`·`prices` 검증 | 스키마·기본 YAML 에는 이미 있다(1단계). 더할 것: `typing_cpm` 이 0 이면 오류(나누기), 단가가 음수·유한하지 않으면 오류 | 0 이면 절약 시간을 계산할 수 없다. 기본 설정의 뜻은 바뀌지 않는다 |
| `typing_cpm` 화면 | 통계 탭 안에 「내 타이핑 속도」 칸을 둔다(설정 화면 쓰기 경로, 「기본값으로」 가능). 저장한 적 없으면(기본값) 탭 위에 「타이핑 속도를 재 보고 바꾸세요」 안내를 띄운다. 첫 실행 안내 단계는 고치지 않는다 | onboarding.md 「선택 단계(설정 창에서 언제든): 타이핑 속도 입력」. 첫 실행 안내에 단계를 더하지 않는다 |
| 단가 화면 | 화면 칸은 두지 않는다. 비용 표 아래에 「`stats.prices` 를 YAML 로 내보내 고친 뒤 가져오기」 안내 | 설계 「화면이 생기기 전에는 `config.yaml` 가져오기로」 |
| 차트 | 새 UI 의존성을 들이지 않고 SVG 를 직접 그린다(막대·선·히트맵). 축·칸 계산은 순수 함수로 두고 UI 시험이 본다 | 영역이 단순하고, 의존을 들이면 판 고정·고지 부담이 생긴다 |
| 표 행 → 기록 화면 | 「앱·프로필별」 표 행을 누르면 `#/history/filter/<app>/<profile>`(퍼센트 인코딩, 빈 칸은 `-`)로 간다. 기록 화면은 그 앱·프로필의 최근 발화만 보인다(새 명령 `filtered_history`) | 설계 「품질 지표의 표 행을 누르면 해당 발화 목록(기록 화면)으로」. 품질 수치가 그 표에 있다 |
| 말투 변화 안내 | 프로필별로 입력 성공 5건 이상이고 말투 변화 비율이 20% 이상이면 「플레이그라운드에서 원인을 볼 수 있어요: `talkloft traces list --profile <id> --tone-changed`, 에이전트(MCP `list_traces`)」 안내 | 플레이그라운드 화면이 없고(D-56) CLI·MCP 가 그 길이다. 문턱은 판단값 |

## 작업 순서와 고칠 파일

1. **store** `crates/store/src/stats.rs`(새): `StatsRow`, `Store::stats_rows`·`ReadOnlyStore::stats_rows`. 시험 `crates/store/src/tests.rs` 또는 새 시험 모듈.
2. **core** `crates/core/src/stats/`(새): `Period`(기간 문법·화면 범위 → UTC 경계), `StatsRequest`, `StatsSettings`(타이핑 속도·단가·치환 규칙), `compute`(행 → `StatsReport`), `percentile`. `Cargo.toml` 에 `jiff`(워크스페이스 판).
3. **config**: `validate.rs` 에 `typing_cpm`·단가 검증. 시험 `crates/config/tests/validation.rs`.
4. **CLI** `apps/cli/src/stats.rs`(새), `main.rs` 에 `Stats`(로그는 `--data-dir`). 시험 `apps/cli/tests/stats.rs`.
5. **MCP**: `Backend::stats`, 도구 `get_stats`(인자 `since`·`until`·`group_by`·`profile`·`app`), `redact::GET_STATS`. CLI `mcp.rs` 백엔드. 시험 `crates/mcp/src/tests.rs`, `apps/cli/tests/mcp.rs`.
6. **앱**: `apps/desktop/src-tauri/src/stats.rs`(새, 범위 → 기간, 보고서 JSON), 명령 `stats_report`·`filtered_history`, `ScreenView.typing_cpm`·`ScreenEdit::SetTypingCpm`·`ScreenField::TypingCpm`, 경로 `ROUTES.stats`. 바인딩 재생성. UI `apps/desktop/ui/src/settings/Stats.tsx`·`statsLogic.ts`(순수 함수 — macOS 의 대소문자 무시 파일 시스템에서 `Stats.tsx` 와 `stats.ts` 가 겹쳐 이름을 바꿨다)·`statsLogic.test.ts`, `Settings.tsx`(탐색), `History.tsx`(거르기), `logic.ts`(경로).
7. **문서**: stats-dashboard.md(지금을 말하게, 빈 곳), config.md(검증·화면), playground.md(MCP 표·CLI 표), implementation-guide.md(CLI 표가 있으면), 판단 기록.

## 시험 계획과 구분력 실증 대상

| 대상 | 시험 | 되돌릴 프로덕션 코드 |
| --- | --- | --- |
| 톰스톤 제외 | store: 지운 발화가 행에 없다 | SQL 의 `deleted_at IS NULL` |
| 지운 수정은 수정이 아니다 | store: 톰스톤 수정만 달린 발화는 `corrected = false` | 수정 EXISTS 의 `deleted_at IS NULL` |
| 실패 발화 제외 | core: `cancelled`·`failed`·`empty` 가 사용량·절약에 없고 상태별 건수에는 있다 | 입력 성공 판정 |
| 기간 경계(로컬) | core: `Asia/Seoul`(+9)에서 UTC 15:00 직전·직후 행이 다른 날짜 칸, `YYYY-MM-DD` 시작이 로컬 0시, `until` 날짜가 그날 포함. 서머타임 시간대(POSIX `EST5EDT`)에서 23시간인 날 | 날짜 칸 계산의 시간대 적용 |
| p50·p90 | core: 알려진 값 목록의 최근접 순위 | 백분위 함수 |
| 절약 시간 식 | core: 손으로 계산한 값 | 식 |
| 단가 없음이면 토큰만 | core: 단가 없는 제공자의 `cost` 가 `null`, 있는 제공자는 값 | 단가 조회 |
| 지난 기간 | core: 앞 구간의 행만 센다 | 앞 구간 경계 |
| 기록 DB 에 쓰지 않음 | CLI: 실행 전후 DB 파일 바이트·`user_version` 이 같다. 타입 수준은 `ReadOnlyStore` | 읽기 전용 열기(`traces::open`)를 쓰기 열기(`Store::open`)로 바꿔 시험이 잡는지 본다(옛 판 DB 에서 판 올리기가 일어나는 경우) |
| 실패 시 표준 출력 비움 | CLI: 없는 DB·잘못된 `--since` 에서 종료 코드 1, 표준 출력 빈 문자열 | 오류 경로에서 출력 |
| `--redact` 허용 목록 | MCP: 앱·프로필·제공자는 남고 치환 규칙 `match` 는 가려진다 | `GET_STATS` 목록 |
| `typing_cpm` 0 거부 | config | 검증 줄 |
| UI 문구·수치 | `statsLogic.test.ts`: 증감 문구, 절약 시간 표시, 차트 칸 계산, 말투 안내 문턱, 경로 | 각 함수 |

## dev 평가

정리 결과(STT·사전·LLM 경로)와 기본 설정 값을 바꾸지 않는다. 검증 추가(`typing_cpm` 0 거부)는 기본값(300)에 닿지 않는다. 그래서 dev 평가를 돌리지 않는다(판단 기록에 근거).
