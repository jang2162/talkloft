# 플레이그라운드 C(MCP·스킬) 구현 계획

- 트랙: 무음 트랙 순서 4([D-53](../../adr/d-53-two-track-roadmap.md)), [D-56](../../adr/d-56-playground-scope.md)의 작업 C. 브랜치 `jang2162/silent-playground-c`(A·B 가 병합된 main 에서 시작).
- 설계 원본: [playground](../../guides/design/playground.md) 「전체 구조」·「MCP 서버」·「에이전트 스킬」·「안전장치」, [workspace](../../guides/design/workspace.md), [logging](../../guides/design/logging.md).
- 앞 작업이 넘긴 것: [A 판단 기록](../reports/2026-11-02-playground-a.md)·[B 판단 기록](../reports/2026-11-02-playground-b.md) 「남은 것」의 「C 에 넘길 것」.

## 고치지 않는 파일

음성 트랙 몫(D-53): `apps/desktop/src-tauri/src/dictation/`, `crates/core/src/preview.rs`, `apps/desktop/ui/src/preview/`, `docs/guides/design/floating-ui.md`, `docs/guides/design/selection-context.md`. 공개 구조체에 필드를 더하지 않는다(새 함수·새 모듈만).

## 설계의 빈 곳과 정한 것

| 빈 곳 | 정한 것 | 근거 |
| --- | --- | --- |
| MCP 구현 방법 | Rust MCP SDK 를 쓰지 않고 `talkloft-mcp` 에 줄 단위 JSON-RPC 2.0(stdio 전송)을 직접 둔다. 받는 메서드: `initialize`, `ping`, `tools/list`, `tools/call`, `resources/list`, `resources/templates/list`, `resources/read`, 알림(`notifications/*`)은 받고 답하지 않는다. 묶음(배열)은 하나씩 처리해 배열로 답한다. 프로토콜 판은 `2025-11-25`·`2025-06-18`·`2025-03-26`·`2024-11-05` 중 클라이언트가 요청한 것, 모르면 가장 새것. `structuredContent` 는 `2025-06-18` 이상에만 싣는다 | 필요한 메서드가 일곱 개뿐이고 도구 실행은 동기다. SDK 는 비동기 런타임·스키마 생성 의존을 끌어오고 판이 자주 바뀐다(규칙 16 고정·`THIRD_PARTY_NOTICES.md` 부담). 직접 두면 새 의존은 `serde_json`·`tracing`(이미 워크스페이스에 있음)뿐이다 |
| 크레이트 경계 | `talkloft-mcp` 는 core 만 의존한다(+ `serde`·`serde_json`·`tracing`). 프로토콜·도구 목록과 인자 스키마·인자 해석(core 타입 `TraceFilter`·`TraceQuery`·`Variant`·`Patch`·`ReplayFrom` 으로)·`confirm` 거부·`--redact`·프라이버시 안내가 mcp 몫이다. 도구 실행은 mcp 가 정의한 trait `Backend` 로 받고, CLI(`apps/cli/src/mcp.rs`)가 CLI 명령과 같은 함수를 불러 구현한다 | A·B 「C 에 넘길 것」: `mcp --> runtime`·`mcp --> eval` 간선을 만들지 않는다. 쓰기(`apply_proposal`·`rollback`·`record_proposal`)는 runtime 몫이라 mcp 가 직접 부를 수 없다 |
| 「CLI 와 결과가 같다」 | 도구 결과(`structuredContent`, 같은 JSON 을 `content[0].text` 에도)는 그 CLI 명령의 `--json` 출력과 같은 값이다. CLI 의 각 명령을 「값을 만드는 함수」와 「출력」으로 나누고, `--json` 과 `Backend` 가 같은 함수를 부른다 | 껍데기마다 JSON 을 따로 만들면 갈라진다 |
| `traces show`·`diff`·`list` 조립 | core `playground::trace_view`(새)로 옮긴다: `trace_list_json`·`trace_detail`(`--prompt` 포함)·`trace_diff`·`word_diff`·`format_utc`. CLI `traces.rs` 에는 인자·DB 열기·사람용 출력만 남는다 | workspace.md 「`cli --> store`」의 「MCP 가 생기면 서비스로 옮긴다」. 조립은 store 타입만 쓰므로 core 에 둘 수 있다(규칙 1) |
| `EvalScorer`·`settings_preview` JSON | CLI 안의 공용 함수로 둔다(옮기지 않고 `pub(crate)`). MCP 백엔드도 CLI 안에 있어 같은 것을 부른다 | `EvalScorer` 는 eval 을, `preview_json` 은 config 의 미리보기를 쓴다 — core 로 옮기면 core 가 eval 을 알아야 한다. 브리프의 「CLI 안의 공용 모듈」 |
| 도구 인자·결과 | 아래 「도구」 표. 결과는 CLI `--json` 과 같다. 실패는 `isError: true` 결과(문구는 CLI 의 표준 오류 문구와 같은 것), 모르는 도구·메서드만 JSON-RPC 오류 | 인자 오류도 도구 오류로 돌려야 에이전트가 고쳐 다시 부른다 |
| 비용 확인(100회) | 실험 도구(`replay`·`compare_variants`·`propose_prompt_change`)의 `confirm_calls: true` 가 CLI `--yes` 다. 없으면 core 의 실행이 `TooManyCalls` 로 거부하고, 도구 오류 문구가 「사용자에게 비용을 확인받은 뒤 `confirm_calls: true`」를 알린다 | 확인은 core 실행 안에 있다(설계 「안전장치」). 이름을 `confirm` 과 나눠 쓰기 확인과 섞이지 않게 한다 |
| 쓰기 확인 | `apply_prompt_change`·`rollback_prompt` 는 `confirm` 이 JSON `true` 일 때만 백엔드를 부른다(`"true"`·`1`·없음은 거부). 백엔드의 쓰기 메서드는 mcp 만 만들 수 있는 `Confirmed` 값을 받는다 — 확인 없이 쓰기를 부를 길이 타입에 없다. `rollback_prompt` 는 CLI `rollback --yes` 와 같고, 미리보기는 하지 않는다(거부 문구가 `list_prompt_history` 로 보고 사용자 확인을 받으라고 알린다) | 설계 「MCP 쓰기 도구는 `confirm: true` 없이는 거부한다」 |
| 첫 실행 프라이버시 안내 | 표준 출력은 프로토콜 전용이다. 안내는 세 곳에 매 세션(프로세스) 싣는다: `initialize` 결과의 `instructions`(에이전트가 연결 때 읽음), 시작 때 표준 오류 한 줄(클라이언트 MCP 로그), 그 세션의 첫 도구 결과에 덧붙인 텍스트 항목. 「첫 실행」을 세션마다로 읽는다 — 기기마다 한 번이면 표시 파일을 데이터 폴더에 써야 하고, 에이전트를 바꾸면(다른 모델 제공자) 다시 알려야 하는데 그것을 가를 수 없다 | 설계 「연결 안내와 `talkloft mcp` 첫 실행 때 알린다」. 사람에게 닿는 길은 에이전트뿐이다 |
| `--redact` 범위 | `talkloft mcp --redact` 면 모든 도구·리소스 결과를 허용 목록 방식으로 가린다: 도구마다 메타데이터 경로(ID·시각·제공자·모델·상태·사유·말투 변화·수치·시도·매개변수·출력 검사)만 그대로 두고, 그 밖의 문자열은 `{"redacted": true, "chars": N, "words": W}` 로 바꾼다. `diff_trace` 의 단어 차이는 연산 종류와 단어·글자 수가 순서대로 남아 차이 위치가 된다. 수·불리언·`null` 은 그대로다. 프롬프트(`get_prompt`, `get_trace` 의 `prompt`)도 사용자 예시가 들어 있어 가린다 | 막을 것만 고르는 목록(거부 목록)은 새 필드가 생기면 새어 나간다. 허용 목록이면 새 필드는 가려지는 쪽으로 틀린다 |
| 리소스 | 템플릿 `talkloft://prompt/effective/{profile}`(프로필 ID, 퍼센트 인코딩)과 `talkloft://trace/{id}`. 고정 리소스 `talkloft://prompt/effective`(인자 없는 `prompt show` 와 같다 — 앱이 맞는 앱이 없을 때 쓰는 프로필). `resources/list` 는 고정 리소스 하나만 싣는다(트레이스 목록은 받아쓴 것의 목록이라 싣지 않는다). 읽기 결과는 `get_prompt`(`layers: true`)·`get_trace` 와 같은 JSON, `application/json` | 프로필 ID 에 글자 제한이 없어 「기본」을 뜻하는 특수 ID 를 둘 수 없다 — 세그먼트가 없는 URI 로 가른다 |
| 로그 | `talkloft mcp` 는 `--data-dir`(없으면 기본 데이터 폴더)의 `logs/mcp-YYYYMMDD.log` 에만 쓴다(`LogKind::Mcp`, 표준 오류로 내지 않는다). 남기는 것: 메서드 이름, 도구 이름, 결과(성공·도구 오류·거부 사유 종류), 걸린 시간, 수. 인자·결과 본문은 남기지 않는다 | logging.md 표, 규칙 3·13 |
| 스킬 패키지 | 원본은 저장소 `skills/talkloft-tuning/`(`SKILL.md`, `examples/patch-keep-endings.yaml`, `examples/variant-keep-endings.yaml`, `examples/session.md`). CLI 가 `include_str!` 로 실행 파일에 넣는다. 원본 폴더의 파일 목록과 넣은 목록이 같은지, 예시 YAML 이 `Patch`·`Variant` 로 읽히는지 시험이 본다 | workspace.md 디렉터리 표가 이미 `skills/talkloft-tuning/` 을 둔다 |
| 스킬 설치 대상·덮어쓰기 | `talkloft skill install [--target <dir>] [--force] [--json]`. 기본 대상은 `HOME`(Windows `USERPROFILE`)의 `.claude/skills/talkloft-tuning/`. 대상 폴더와 `examples/` 를 만들고 패키지 파일만 쓴다: 없으면 쓰고, 같은 내용이면 건너뛰고, 다르면 하나라도 있으면 아무것도 쓰지 않고 거부한다(`--force` 면 바꾼다). 패키지에 없는 파일은 지우지 않는다. 대상 안의 쓸 자리(파일·`examples/`)가 심볼릭 링크면 거부한다 — 링크를 따라가 대상 밖에 쓰지 않는다 | 사람이 고친 스킬을 말없이 덮지 않는다 |

## 도구

| 도구 | 인자(굵게는 필수) | CLI 와 같은 것 |
| --- | --- | --- |
| `list_traces` | `since`(`1d` 등), `profile`, `tone_changed`, `fallback`, `corrected`, `limit`(기본 20) | `traces list --json` |
| `get_trace` | **`id`**, `prompt` | `traces show <id> [--prompt] --json` |
| `diff_trace` | **`id`** | `traces diff <id> --json` |
| `get_prompt` | `profile`, `layers` | `prompt show [--profile] [--layers] --json` |
| `replay` | **`ids`**, `llm`, `model`, `style`, `rules`(공통 지침 본문 — CLI 는 `--rules-file`), `instructions`, `from`(`llm`·`replace`·`stt`), `confirm_calls` | `replay … --json` |
| `compare_variants` | **`variants`**(변형 YAML 과 같은 객체 배열, 이름이 없으면 `variant-<n>`), `traces`(쿼리 문자열, 기본 최근 20개), `from`, `confirm_calls` | `compare … --json` |
| `propose_prompt_change` | **`patch`**(변경안 객체), `traces`, `eval_manifest`, `confirm_calls` | `prompt propose <파일> … --json` |
| `apply_prompt_change` | **`proposal_id`**, **`confirm`**, `force` | `prompt apply <id> [--force] --json` |
| `rollback_prompt` | **`change_id`**, **`confirm`** | `prompt rollback <id> --yes --json` |
| `list_prompt_history` | `limit`(기본 50) | `prompt history --json` |

## 작업 순서

| # | 작업 | 고칠 파일 |
| --- | --- | --- |
| 1 | 이 계획 | 이 파일 |
| 2 | 트레이스 조립을 core 로: `playground::trace_view`. CLI `traces.rs` 가 부르게 하고 기존 CLI 시험(`tests/traces.rs`)으로 출력이 그대로인지 본다 | `crates/core/src/playground/{mod,trace_view}.rs`, `apps/cli/src/traces.rs`, `apps/cli/src/eval.rs`(`civil_from_days` 를 쓰면 core 것으로) |
| 3 | CLI 명령을 값 만들기와 출력으로 나눔(`playground.rs`·`proposal.rs`), 출력은 그대로 | `apps/cli/src/{playground,proposal,settings}.rs` |
| 4 | `talkloft-mcp`: 프로토콜·도구·리소스·`Backend`·`Confirmed`·`--redact`·안내. 가짜 백엔드로 단위 시험 | `crates/mcp/{Cargo.toml,src/*}`, 루트 `Cargo.toml`(없으면) |
| 5 | `talkloft mcp`: CLI 백엔드, 로그(`LogKind::Mcp`), `--data-dir`·`--redact`. 실행 파일을 자식 프로세스로 띄우는 시험 | `apps/cli/src/{main,logging,mcp}.rs`, `apps/cli/tests/mcp.rs` |
| 6 | 스킬 원본과 `talkloft skill install` | `skills/talkloft-tuning/*`, `apps/cli/src/skill.rs`, `apps/cli/tests/skill.rs` |
| 7 | 설계 문서: playground.md(「MCP 서버」·「에이전트 스킬」·「안전장치」·「로드맵」), workspace.md(의존·`cli --> store` 줄), logging.md(필요하면), 구현 안내(바뀌면) | `docs/guides/…` |
| 8 | 전체 검증, 구분력, 판단 기록 | `docs/superpowers/reports/2026-11-02-playground-c.md` |

## 시험 계획

- core `trace_view`: `word_diff`(CLI 에서 옮긴 시험), `format_utc`. 기존 CLI `tests/traces.rs` 가 출력 그대로를 본다.
- mcp 단위(가짜 백엔드): 초기화 협상과 `instructions` 의 안내, 도구 목록 10개·리소스 템플릿 2개, 쓰기 도구가 `confirm` 없음·`false`·`"true"` 에 백엔드를 부르지 않음, 인자 오류는 `isError`, 모르는 메서드 `-32601`, 깨진 JSON `-32700`, 알림에는 답 없음, 첫 도구 결과에만 안내 항목, `--redact` 가 허용 목록 밖 문자열을 가림(카나리아), 리소스 URI 해석(퍼센트 인코딩).
- CLI `tests/mcp.rs`(실행 파일을 자식 프로세스로, 가짜 LLM 은 wiremock):
  - 표준 출력에 프로토콜 외 바이트가 없음: 여러 요청(성공·도구 오류·호출 수 거부·표준 오류에 안내를 쓰는 실험)을 보내고 표준 입력을 닫은 뒤, 표준 출력의 모든 줄이 요청 ID 와 짝이 맞는 JSON-RPC 응답이다.
  - 같은 결과: `traces list/show/diff`·`prompt show`·`prompt history` 의 `--json` 과 도구 결과가 같다.
  - `confirm` 없는 `apply_prompt_change`·`rollback_prompt` 는 설정 DB 바이트·제안 상태를 바꾸지 않는다. `confirm: true` 면 CLI 와 같이 적용·되돌린다.
  - 100회 확인: 101개 트레이스 `replay` 가 `confirm_calls` 없이 가짜 서버 요청 0, `confirm_calls: true` 면 돈다. `propose_prompt_change` 도 같고 제안 행이 생기지 않는다(회귀 확인 없이 제안을 만들 길이 없음).
  - `--redact`: 카나리아가 든 트레이스로 모든 읽기·실험 도구와 리소스 결과에 카나리아가 없고 길이 필드가 있다.
  - 로그 카나리아: 세션 뒤 `logs/` 의 모든 파일에 카나리아가 없고 `mcp-*.log` 가 있다.
- CLI `tests/skill.rs`: `--target` 임시 폴더에 원본과 같은 바이트, 다시 설치는 건너뜀, 고친 파일은 `--force` 없이 거부(아무것도 쓰지 않음)·`--force` 면 바꿈, 패키지 밖 파일은 남음, 대상 안 심볼릭 링크는 거부하고 링크 너머 파일은 그대로, `--target` 없이 가짜 `HOME` 아래 `.claude/skills/talkloft-tuning/` 에만 쓴다. 원본 폴더 파일 목록 = 넣은 목록, 예시 YAML 이 `Patch`·`Variant` 로 읽힘.

## 구분력 실증 대상

프로덕션 코드를 되돌려 새 시험이 실패하는지 본다: `confirm` 검사 제거, 표준 출력에 한 줄 섞기, 가리기 끄기, `confirm_calls` 를 늘 참으로, 로그에 인자 본문 싣기, 스킬 설치의 심볼릭 링크 검사 제거와 기본 대상 경로 바꾸기, 덮어쓰기 거부 제거.
