# 플레이그라운드 C(MCP·스킬) 판단 기록

- 트랙: 무음 트랙 순서 4([D-53](../../adr/d-53-two-track-roadmap.md)), [D-56](../../adr/d-56-playground-scope.md)의 작업 C. 브랜치 `jang2162/silent-playground-c`(A·B 가 병합된 main 에서 시작).
- 계획: [2026-11-02-playground-c](../plans/2026-11-02-playground-c.md). 설계 원본: [playground](../../guides/design/playground.md) 「MCP 서버」·「에이전트 스킬」·「안전장치」.

## 만든 것

| 자리 | 내용 |
| --- | --- |
| core `playground::trace_view`(새) | `traces list·show·diff` 의 JSON 조립(`trace_list_json`·`trace_detail`·`trace_diff`·`load_trace`), 단어 차이, `format_utc`·`civil_from_days`. CLI `traces.rs` 에서 옮겼다(A·B 「C 에 넘길 것」). CLI 에는 인자·DB 열기·사람용 출력만 남는다 |
| CLI `playground.rs`·`proposal.rs` | 명령마다 값 함수(`prompt_view_in`·`run_experiment`·`make_proposal`·`proposal_json`·`apply_at`·`apply_json`·`history_at`·`history_json`·`rollback_at`·`rollback_json`)와 출력으로 나눔. 「예상 호출 수 초과」 문구는 껍데기가 넘긴다(CLI `--yes`, MCP `confirm_calls`) |
| `talkloft-mcp` | 줄 단위 JSON-RPC 2.0(SDK 없음): `initialize`·`ping`·`tools/list`·`tools/call`·`resources/list`·`resources/templates/list`·`resources/read`, 알림·응답 무시, 묶음 거부(리뷰 반영). 도구 10개(인자 스키마, 엄격한 인자 해석 → core 타입), `Backend` trait, 쓰기 확인 값 `Confirmed`(이 크레이트만 만든다), `--redact` 허용 목록, 프라이버시 안내 세 곳, 리소스 URI(퍼센트 인코딩). 의존: core + `serde_json`·`tracing` |
| CLI `talkloft mcp [--redact] [--data-dir]` | `mcp.rs`: CLI 명령과 같은 함수를 부르는 `Backend`. 로그 `LogKind::Mcp`(`logs/mcp-*.log`, `-v` 여도 표준 오류로 내지 않음). 시작 때 표준 오류에 안내 한 줄 |
| CLI `talkloft skill install [--target] [--force] [--json]` | `skill.rs`: 저장소 `skills/talkloft-tuning/`(SKILL.md + `examples/` 셋)을 `include_str!` 로 넣어 설치. 다른 내용 파일은 `--force` 없이 하나도 쓰지 않고 거부, 패키지 밖 파일은 지우지 않음, 대상 안 심볼릭 링크는 거부 |
| 문서 | playground.md(전체 구조의 MCP 경계, CLI 표 두 줄, 「MCP 서버」 전체, 「에이전트 스킬」 원본·설치 규칙, 「안전장치」 안내 자리·세션마다·`--redact` 범위·`confirm_calls`, 로드맵), workspace.md(`cli --> store`·`cli --> mcp` 줄, `talkloft-mcp` 행, `skills/` 줄) |

## 브리프·설계에 없던 판단

계획 「설계의 빈 곳과 정한 것」 표대로 했고 playground.md 로 옮겼다. 요점:

- MCP SDK 를 쓰지 않았다. 메서드 일곱 개·동기 실행이라 SDK 의 비동기 런타임·스키마 생성 의존과 판 변경 부담(규칙 16·고지)을 들일 까닭이 없다. 새 외부 의존은 없다(`serde_json`·`tracing` 은 워크스페이스에 이미 고정). `THIRD_PARTY_NOTICES.md` 는 바뀌지 않는다.
- 크레이트 경계: `talkloft-mcp` 는 core 만 의존하고 도구 실행을 `Backend` 로 받는다. CLI 가 구현하므로 `mcp --> runtime`·`mcp --> eval` 간선이 없다. `EvalScorer`·`settings::preview_json` 은 옮기지 않았다 — MCP 백엔드도 CLI 안에 있어 같은 함수를 부르고, core 로 옮기면 core 가 eval 을 알아야 한다(브리프의 「CLI 안의 공용 모듈」).
- 쓰기 확인은 JSON `true` 만. 비용 확인 인자는 `confirm_calls` 로 이름을 나눴다.
- `rollback_prompt` 는 미리보기를 하지 않는다(CLI `rollback --yes` 와 같다). 거부 문구가 `list_prompt_history` 로 보고 확인받으라고 알린다.
- 프라이버시 안내는 `initialize.instructions`·표준 오류 한 줄·세션의 첫 결과(처음엔 도구 결과만, 리뷰 반영에서 리소스 읽기도) 셋에 세션마다 싣는다. 「첫 실행」을 세션마다로 읽었다(기기마다면 표시 파일을 데이터 폴더에 써야 하고, 에이전트가 바뀐 것을 가를 수 없다).
- `--redact` 는 허용 목록 방식이고 모든 도구·리소스에 걸린다. 처음에는 쓰기·이력 도구 결과를 메타데이터뿐이라 보고 통째로 통과시켰는데 틀렸다 — 리뷰 반영에서 경로별 허용 목록으로 바꿨다(아래 「리뷰 반영」). 도구 오류 문구는 가리지 않는다(문구는 ID·경로·키 경로를 싣는다).
- MCP `replay` 의 공통 지침은 파일이 아니라 본문(`rules`)으로 받는다. `compare_variants` 의 이름 없는 변형은 `variant-<n>`.
- 리소스: 「앱이 고르는 프로필」은 세그먼트 없는 `talkloft://prompt/effective`. `resources/list` 에 트레이스 목록은 싣지 않는다.
- 스킬 설치: 기본 대상 `HOME`(Windows `USERPROFILE`)의 `.claude/skills/talkloft-tuning/`.

## 설계와 다르게 한 것

없다. 설계가 비워 둔 자리(위)를 채웠다. 알아 둘 것 하나: `traces show·diff` 가 서비스 함수를 부르게 되면서, 발화를 읽다가 SQLite 오류가 나는 드문 경우의 문구 앞에 「기록 DB: 」가 붙는다(`PlaygroundError::Store`). 정상 출력과 다른 오류 문구(없는 발화·ULID 아님)는 그대로다(`tests/traces.rs` 19개 통과).

## 검증

- `cargo fmt --all --check` 종료 0, `cargo clippy --workspace --all-targets -- -D warnings` 종료 0.
- `cargo test --workspace --no-fail-fast -- --skip paste::macos`: 종료 0. `test result` 줄 68개 합계 통과 1473, 실패 0, 무시 55.
- 새 시험 21개: `talkloft-mcp` 단위 11개(프로토콜·도구·확인·가리기 7, `redact` 3, 리소스 URI 1), CLI `tests/mcp.rs` 6개(실행 파일을 자식 프로세스로), CLI `tests/skill.rs` 4개. CLI `traces.rs` 의 단위 시험 3개(단어 차이 2·UTC 1)는 core `trace_view` 로 옮겼다. `main.rs` 의 `models_subcommands_parse` 에 `mcp`·`skill install` 두 줄을 더했다.
- CLI 출력 그대로: 옮기고 나눈 뒤 `tests/traces.rs` 19·`tests/playground.rs`·`tests/proposal.rs`·`tests/settings.rs` 가 그대로 통과한다. MCP 도구 결과 = CLI `--json` 은 `tool_results_equal_the_cli_json` 이 `traces list·show·diff`·`prompt show`·`prompt history`·리소스로 본다.

## 구분력

프로덕션 코드를 되돌린 뒤 `--no-fail-fast` 로 돌렸고, 매번 `git checkout` 으로 복구한 뒤 `git status` 가 깨끗했다.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| `confirm` 검사를 늘 참으로 | mcp `write_tools_refuse_without_confirm_true_and_never_reach_the_backend`, CLI `write_tools_need_confirm_true` |
| 응답마다 표준 출력에 `debug` 한 줄 | CLI `tests/mcp.rs` 6개 전부(`stdout_carries_only_protocol_messages` 포함) |
| 가리기를 끔 | mcp `redact_hides_every_body_but_keeps_metadata`, CLI `redact_sends_lengths_instead_of_bodies` |
| CLI 백엔드가 `confirm_calls` 를 늘 참으로(실험·제안) | CLI `over_one_hundred_calls_need_confirm_calls_and_nothing_runs_without_it`(제공자 요청 0·제안 행 없음 단언 — 회귀 확인 없이 제안을 만들 길이 없음도 여기서 본다) |
| 도구 인자 본문을 로그에 남김 | CLI `logs_go_to_the_mcp_file_without_content` |
| `get_trace` 가 `prompt` 를 버림 | CLI `tool_results_equal_the_cli_json` |
| 스킬 설치의 심볼릭 링크 검사 제거 | CLI `a_symlink_inside_the_target_is_refused_and_nothing_outside_is_written` |
| 기본 대상 경로를 `../.claude/…` 로 | CLI `without_target_it_installs_under_home_claude_skills` |
| 다른 내용 파일 거부 제거 | CLI `installs_exactly_the_repository_package_and_keeps_edits_without_force` |
| 원본 파일 하나를 실행 파일에 넣지 않음 | CLI `installs_exactly_…`, `without_target_…` |

기본 대상 경로를 바꾼 실증은 가짜 `HOME` 의 부모(시스템 임시 폴더)에 `.claude/skills/talkloft-tuning/` 을 실제로 썼다. 그 실증이 만든 파일 넷뿐인 것을 확인하고 지웠다(아래 「지침 보고」).

## dev 평가가 필요 없는 근거

기본 설정(내장 기본값·기본 YAML), 프롬프트 조립, 출력 검사, 체인·정리 결과를 바꾸지 않았다. MCP·스킬은 이미 있는 서비스를 다른 껍데기로 노출할 뿐이고, 트레이스 JSON 조립은 옮기기만 했다(같은 값 — CLI 시험이 본다).

## 남은 것

- 통계(9단계)의 MCP 도구 `get_stats`(stats-dashboard.md)는 `Backend` 에 메서드를 더해야 한다.
- 요청은 하나씩 처리하고 요청 취소(`notifications/cancelled`)는 받기만 한다. 긴 회귀 확인 중에는 다른 요청이 기다린다.
- 진행 알림(`notifications/progress`)을 보내지 않는다. 트레이스 20개 × 변형 2개의 `propose_prompt_change` 같은 긴 도구가 클라이언트의 도구 타임아웃에 걸릴 수 있다(「사람 확인」 5에서 본다). 걸리면 요청의 `_meta.progressToken` 으로 진행 알림을 보내는 것을 더한다.
- MCP 에는 `prompt import`(팩, 없는 프로필 건너뜀)·`prompt export` 도구가 없다(설계 표에 없다). `examples add`·`dict add` 는 `propose_prompt_change` 의 `patch` 로 같은 일을 한다.
- `rollback_prompt` 의 미리보기 도구는 없다.
- 스킬 패키지는 Claude Code 의 `SKILL.md` 형식이다. 다른 에이전트는 `--target` 으로 같은 파일을 둘 뿐, 그 에이전트의 지침 형식으로 바꾸지 않는다.
- 음성 트랙: 최근 오디오 보관과 `replay --from stt`(D-56). MCP `replay` 의 `from: "stt"` 도 그때까지 오류다.

## 사람 확인 (실제 에이전트로 붙여 보기)

실제 에이전트 설정·`~/.claude/skills/` 에는 등록·설치하지 않았다. 사람이 할 것:

1. `cargo build -p talkloft` 뒤 실행 파일 경로로 Claude Code 에 등록: `claude mcp add talkloft -- <경로>/talkloft mcp`(가리기를 보려면 `mcp --redact`). 앱을 한 번 실행해 데이터 폴더가 있어야 한다.
2. Claude Code 를 다시 띄워 `/mcp` 에 talkloft 와 도구 10개가 보이는지, 첫 도구 호출 결과에 「talkloft 개인정보 안내」가 붙는지, 에이전트가 트레이스를 읽기 전에 그 안내를 사용자에게 전하는지 본다.
3. "최근에 말투가 바뀐 받아쓰기 보여 줘" → `list_traces`(tone_changed), "이거 어떻게 바뀐 거야?" → `get_trace`·`diff_trace`. 결과가 `talkloft traces … --json` 과 같은지 본다.
4. 작은 변경으로 `propose_prompt_change` → 에이전트가 확인을 묻기 전에 `apply_prompt_change` 를 부르면 `confirm: true` 거부 문구가 나오는지, 확인한 뒤에만 적용되는지, 앱이 켜져 있으면 2초 안에 다음 발화부터 바뀌는지 본다. `rollback_prompt` 도 같다.
5. 트레이스가 20개 이상 있는 데이터 폴더에서 `traces` 를 주지 않고(기본 최근 20개 × 변경 전·후 2변형, 평가 세트가 있으면 그 항목도) `propose_prompt_change` 를 불러, 실제 LLM 제공자로도 Claude Code 의 MCP 도구 타임아웃 안에 끝나는지 본다. 끊기면 그 시간과 제공자를 적어 남은 것(진행 알림)으로 올린다.
6. `talkloft skill install`(기본 대상) 뒤 Claude Code 에서 talkloft-tuning 스킬이 잡히는지, MCP 없이 CLI 로 같은 작업 순서를 따르는지 본다. 다시 설치하면 「그대로」, 고친 뒤 설치하면 거부되는지 본다.

## 음성 확인 묶음·앱 화면 확인

없다. 실제 앱을 띄우지 않았고 실제 데이터 폴더·실제 LLM API 를 쓰지 않았다(가짜 제공자·wiremock, 임시 데이터 폴더, 가짜 `HOME`). 띄운 것: 없음(시험이 띄운 `talkloft mcp` 자식 프로세스는 시험 안에서 끝났다) / 끈 것: 없음.

## 지침 보고

- 무엇이 빠졌나: 구분력 실증으로 쓰기 경로를 정하는 상수(기본 대상·데이터 폴더 상대 경로)를 바꾸면, 샌드박스(가짜 `HOME`)는 그대로여도 실행 파일이 샌드박스 밖에 쓴다. 이번에 기본 스킬 대상을 `../.claude/…` 로 바꾼 실증이 시스템 임시 폴더에 파일을 남겼다(지웠다). 「`Sandbox::command` 로만 띄운다」는 환경 변수만 막고 경로 계산의 실수는 막지 못한다.
- 어느 문서 어느 절: `docs/guides/implementation-guide.md` 「구현 중 확인할 것」 표.
- 넣을 문장(새 줄): 「| 쓰기 경로를 정하는 코드를 되돌려 구분력을 볼 때 | 경로를 샌드박스 밖으로 보내는 변형(`..`, 절대 경로)은 실행 파일이 실제로 그 자리에 쓴다. 실증 뒤 그 자리(가짜 `HOME` 의 부모 = 시스템 임시 폴더 등)에 생긴 파일을 확인해 지우고 보고에 적는다 | [workspace](design/workspace.md) |」

## 리뷰 반영

리뷰 판정은 「고친 뒤 병합」(막힘 0, 중요 1, 사소 6)이었고 코디네이터가 일곱 건 모두 이번에 고치기로 판정했다. 앞 구현자가 아닌 새 워커가 반영했다.

| # | 발견 | 처리 |
| --- | --- | --- |
| 중요 1 | `--redact` 의 `apply_prompt_change`·`rollback_prompt`·`list_prompt_history` 가 `**`(통째 통과)라 허용 목록이 아니고, `rollback_prompt` 의 `preview`·`propose_prompt_change` 의 `settings_preview` 에 용어·치환 규칙 `match` 문자열이 그대로 나갔다 | 고침. `redact.rs` 에서 `ALL`·`**` 를 없애고 세 도구에 경로별 허용 목록(`apply()`·`rollback()`·`history()`)을 두었다. 설정 미리보기는 몫 이름·파일·`counts`·`keys`(문서 키 경로)·`profiles`(프로필 ID)만 남기고 `vocabulary`·`replacements` 목록은 가린다(`propose_prompt_change` 의 `settings_preview` 도 같은 목록으로 좁힘). 설정 진단은 심각도·파일·위치·키 경로만 남기고 `message` 는 가린다. 오류 결과(`bad`·확인 거부)의 목록도 빈 것으로 — 오류 문구는 원래 가리지 않으므로 동작은 같다. 시험: CLI `redact_covers_the_write_and_history_tools`(리뷰의 재현 — 용어·치환 규칙을 더하는 제안 → 적용 → 되돌리기·이력을 `--redact` 로, 표준 출력에 그 문자열이 없고 가린 표시가 실제로 있음), mcp `redact_hides_every_body_but_keeps_metadata` 에 세 도구와 새 필드(`changes[].note`) 단언 |
| 사소 2 | `get_trace` 의 `replace.hits[].match`·`to` 가 위치와 함께 나간다 | 고침. `GET_TRACE` 에서 뺐다(`start`·`end` 는 수라 남는다). `get_prompt` 의 용어 가림과 같은 쪽 |
| 사소 3 | 프라이버시 안내가 리소스 읽기에 붙지 않는다 | 고침. 세션의 첫 결과가 리소스 읽기면 `contents` 에 같은 URI 의 `text/plain` 항목으로 안내를 싣는다(`take_notice`). 시험: mcp `the_notice_rides_on_the_first_result_even_when_it_is_a_resource` |
| 사소 4 | JSON-RPC 가장자리: 응답에 답함, 묶음 처리, 리소스 없음이 `-32603` | 고침. 응답(`method` 없이 `result`·`error`)에는 답하지 않는다. 묶음은 걷어 내고 받으면 `-32600` 하나(빈 묶음·요청을 담은 묶음 모두, 안의 요청은 처리하지 않음). 객체가 아닌 메시지·`method` 도 결과도 없는 객체는 `-32600`. `BackendResult` 의 오류를 `BackendError { message, not_found }` 로 바꾸고 CLI 백엔드가 `PlaygroundError::UnknownTrace`·`UnknownProfile` 을 「없음」으로 표시해, 리소스 읽기가 없는 발화·프로필을 `-32002` 로, 그 밖의 실패를 `-32603` 으로 돌린다. 시험: mcp `json_rpc_edges_follow_the_spec`, CLI `a_missing_trace_or_profile_resource_is_not_found` |
| 사소 5 | 스킬 링크 시험이 `examples/` 링크 검사만 뺀 것을 못 잡는다 | 고침. 링크를 둘 다·`SKILL.md` 만·`examples` 만 세 경우로 따로 보고, 거부 때 대상 안에도 아무것도 쓰지 않았음을 본다 |
| 사소 6 | 긴 회귀 확인 중 진행 알림이 없다 | 코드는 그대로. 「사람 확인」 5(기본 20개로 Claude Code 도구 타임아웃 안에 끝나는지)와 「남은 것」(진행 알림 없음)에 적었다 |
| 사소 7 | 스킬 작업 순서 4 가 변형 YAML 을 `replay` 의 입력처럼 적었다 | 고침. 「`replay`·`compare` 로 … (변형 파일은 `compare --variant` 의 입력이다)」 |

문서: playground.md 「MCP 서버」(응답·묶음·리소스 오류 코드)와 「안전장치」(안내를 첫 결과에 — 리소스 포함, `--redact` 의 메타데이터 목록에서 `match`·`to` 를 빼고 용어·치환 규칙은 어느 도구에서나 가린다, 쓰기·이력 도구의 허용 목록, 통째 통과 경로 없음)를 지금에 맞췄다. 계획 문서(2026-11-02-playground-c)는 그때의 계획이라 고치지 않았다 — 묶음을 배열로 답한다는 계획 표 줄과 「첫 도구 결과」는 이 절이 대신한다.

### 리뷰 반영의 구분력

프로덕션 코드만 되돌리고 `cargo test -p talkloft-mcp --no-fail-fast`·`cargo test -p talkloft --test mcp|skill --no-fail-fast` 로 봤다. 매번 `git checkout -- <파일>` 로 복구했고 매번 `git status --porcelain -- crates apps` 가 비었다. 11건 모두 실패했다.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| `rollback()` 에 `preview[].**` | mcp `redact_hides_every_body_but_keeps_metadata`, CLI `redact_covers_the_write_and_history_tools` |
| `proposal()` 에 `settings_preview.**` | 같은 둘 |
| `apply()` 에 `warnings[].message` | mcp `redact_hides_every_body_but_keeps_metadata` |
| `history()` 에 `changes[].**` | mcp `redact_hides_every_body_but_keeps_metadata` |
| `GET_TRACE` 에 `replace.hits[].match`·`to` 를 되돌림 | mcp `redact_hides_every_body_but_keeps_metadata` |
| 리소스 읽기에 안내를 싣지 않음 | mcp `the_notice_rides_on_the_first_result_even_when_it_is_a_resource` |
| 응답에 `-32600` 으로 답함 | mcp `json_rpc_edges_follow_the_spec` |
| 묶음을 하나씩 처리해 배열로 답함(빈 묶음 제외) | mcp `json_rpc_edges_follow_the_spec` |
| 리소스 백엔드 실패를 늘 `-32603` | mcp `json_rpc_edges_follow_the_spec`, CLI `a_missing_trace_or_profile_resource_is_not_found` |
| CLI 백엔드가 「없음」을 표시하지 않음 | CLI `a_missing_trace_or_profile_resource_is_not_found` |
| 스킬 설치의 `examples/` 링크 검사 한 줄 제거 | CLI `a_symlink_inside_the_target_is_refused_and_nothing_outside_is_written` |

`examples/` 링크 검사를 뺀 실증은 쓰기 경로를 바꾸지만, 링크가 가리키는 곳이 시험 샌드박스 안의 `outside/` 라 샌드박스 밖에 생긴 파일은 없다. 실제 `~/.claude/skills/` 에 `talkloft-tuning` 이 없음을 확인했다.

### 리뷰 반영의 검증

- `cargo fmt --all --check` 종료 0, `cargo clippy --workspace --all-targets -- -D warnings` 종료 0.
- `cargo test --workspace --no-fail-fast -- --skip paste::macos`: 종료 0. `test result` 줄 68개 합계 통과 1477, 실패 0, 무시 55(리뷰 때 1473 + 새 시험 4).
- 새 시험 4개: mcp 단위 `json_rpc_edges_follow_the_spec`·`the_notice_rides_on_the_first_result_even_when_it_is_a_resource`, CLI `redact_covers_the_write_and_history_tools`·`a_missing_trace_or_profile_resource_is_not_found`. 고친 시험 3개: mcp `redact_hides_every_body_but_keeps_metadata`(쓰기·이력 도구, 치환 적중)·`the_notice_rides_on_the_first_tool_result_only`(가짜 이력 모양), CLI `a_symlink_inside_the_target_is_refused_and_nothing_outside_is_written`(세 경우).
- 띄운 것: 없음(시험이 띄운 `talkloft mcp` 자식 프로세스와 wiremock 은 시험 안에서 끝났다) / 끈 것: 없음.

## 병합 판정 (코디네이터)

- 리뷰어(Claude Opus) 판정 「고친 뒤 병합」, 막힘 없음, 중요 1(`--redact` 가 쓰기·이력 도구 결과를 통째로 통과시켜 사전 용어·치환 문자열이 나감)·사소 6. 리뷰어가 다시 돌린 검증: fmt·clippy·build 깨끗, 전체 시험 통과 1473·실패 0·무시 55, 되돌림 9건 중 8건이 시험을 떨어뜨렸다(남은 1건은 사소 5로 고침).
- 발견 7건을 모두 반영했다(위 「리뷰 반영」). 반영은 앞 구현자를 놓아준 뒤 새 워커가 했다. 반영 뒤 통과 1477. 진행 알림(사소 6)은 코드 대신 「사람 확인」 5단계와 「남은 것」으로 남겼다.
- 실제 `~/.claude/skills/` 와 에이전트 설정은 건드리지 않았다(병합 전 확인). 구현 중 맥이 잠자기에 들어가 워커가 한 번 끊겼고 같은 dispatch 로 이어서 끝냈다.
- 「지침 보고」(쓰기 경로를 되돌리는 구분력 실증이 샌드박스 밖에 씀)는 구현 안내 「구현 중 확인할 것」 표에 한 줄로 넣었다.
- 「사람 확인」 1~6은 실제 Claude Code 에 MCP 서버를 등록하고 스킬을 설치해야 해 사람이 한다.
