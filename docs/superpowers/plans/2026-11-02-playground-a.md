# 플레이그라운드 A(읽기·실험) 구현 계획

- 트랙: 무음 트랙 순서 4([D-53](../../adr/d-53-two-track-roadmap.md)). 워크트리 `.worktrees/talkloft/silent-playground-a`, 브랜치 `jang2162/silent-playground-a`.
- 결정: [D-56](../../adr/d-56-playground-scope.md)의 작업 A, [D-17](../../adr/d-17-playground.md). 설계 원본: [playground](../../guides/design/playground.md) 「전체 구조」·「프롬프트 구조: 사용자별 층」·「CLI」·「안전장치」·「저장소 변경」, [cleanup-prompt](../../guides/design/cleanup-prompt.md), [providers](../../guides/design/providers.md), [config](../../guides/design/config.md) 「CLI가 설정을 읽는 자리」, [logging](../../guides/design/logging.md).
- 범위: core `playground` 서비스 뼈대, `talkloft prompt show`, `talkloft replay`(`--from replace`·`--from llm`, `--from stt`는 오류), `talkloft compare`, `playground/runs/` JSONL, 예상 호출 수와 100회 넘으면 `--yes`. B(`propose`·`apply`·…)와 C(MCP·스킬)는 하지 않는다.

## 고치지 않는 파일

`apps/desktop/src-tauri/src/dictation/`, `crates/core/src/preview.rs`, `apps/desktop/ui/src/preview/`, `docs/guides/design/floating-ui.md`, `docs/guides/design/selection-context.md`(음성 트랙 몫). 이 계획은 공개 구조체에 필드를 더하지 않는다. `Trace::run_llm`은 시그니처를 그대로 두고 본문만 crate 안 함수로 꺼낸다(`dictation/`이 부르는 꼴이 바뀌지 않는다).

## 설계의 빈 곳과 정한 것

| 빈 곳 | 정한 것 |
| --- | --- |
| core에 있으면서 네트워크를 모르는 서비스 | core `playground`가 서비스다: 트레이스 고르기, 변형을 설정에 얹기, 지금 프롬프트 보기, 실험 계획(시작 텍스트·프로필·정리기)과 예상 호출 수, 실행, 결과 모양(JSONL 줄 포함). 네트워크를 아는 LLM 제공자는 trait `LlmChains`로 받고(runtime이 `Assembly`로 구현), 결과 저장은 trait `RunSink`로 받는다(runtime이 `playground/runs/`에 파일로). 실행은 `RunSink`를 반드시 받아 저장을 건너뛰는 길이 없다. CLI는 설정 DB(runtime `settings::read_for_cli`)와 기록 DB(`Store::open_read_only`)를 읽기 전용으로 직접 열고, runtime의 `AssemblyChains`(키 저장소 포함)·`RunFiles`를 재료로 넣어 core 서비스를 부르는 얇은 껍데기다 |
| 기록 DB에 쓰지 않음을 어떻게 지키나 | 기록 DB를 `Store::open_read_only`(`ReadOnlyStore`)로만 연다 — 쓰기 메서드가 타입에 없다. 설정 DB도 `read_for_cli`(읽기 전용). `Runtime::start`를 쓰지 않는다(기록 DB를 만들고 판을 올린다) |
| `replay --from` | 기본은 `llm`. `llm`: 트레이스의 `replaced_text`(그때의 LLM 입력)에서 LLM 단계만 다시 돈다. `replace`: 트레이스의 `raw_text`(STT 원문)에 지금(변형을 얹은) 사전 치환을 적용한 뒤 LLM. `stt`: 「보관된 오디오가 없다」 오류(D-56) |
| 트레이스에 없는 값으로 재구성 | 다시 돌리기는 기록 당시 설정을 되살리지 않는다. 지금 설정 DB에 변형을 얹은 설정으로 돈다(프롬프트 버전이 같으면 같은 프롬프트다 — 결과의 `prompt_version_id`로 비교). 프로필: 트레이스의 `profile_id`가 지금 설정에 있으면 그것, `NULL`이면 앱처럼 프로필 없음(기본값), 지워져 없으면 프로필 없음으로 돌고 결과에 `profile_missing: true`. 시작 텍스트가 없는 트레이스(STT 실패·취소)는 그 칸을 `skipped`(사유 `no_input`)로 남기고 호출 수에 넣지 않는다. 없는 ID·톰스톤 ID는 명령 실패 |
| `compare --variant` 파일 | YAML 맵: `name`(없으면 파일 이름에서 확장자 뺀 것), `llm`(체인, 문자열 하나나 목록), `model`(체인이 한 칸일 때만), `style`, `rules`(사용자 공통 지침 전체를 바꿈), `rules_add`(공통 지침 끝에 줄을 더함), `instructions`(프로필 지시문을 바꿈). 모르는 키는 오류. 빈 파일 = 지금 설정 그대로. `replay`의 플래그는 같은 변형 하나다(`--rules-file`은 `rules`). 이름이 겹치면 오류. 변형도 사용자 층에만 닿는다 — 조립은 앱과 같은 `Cleaner`라 기본 규칙 뒤에만 붙는다(규칙 9) |
| `compare --traces <query>` 문법 | 쉼표로 나눈 항목. 항목은 발화 ID(ULID) 또는 `traces list`의 거르기(`since=1d`, `profile=<id>`, `limit=N`, `tone-changed`, `fallback`, `corrected`). ID와 거르기를 섞지 않는다. 빈 문자열은 최근 20개. 거르기는 `traces list`와 같은 core 함수다 |
| `playground/runs/` | 데이터 폴더 `playground/runs/<실행 ULID>-<replay\|compare>.jsonl`. 첫 줄 `{"type":"run",…}`(실행 ID·종류·시각·`from`·변형·트레이스 ID·예상 호출 수), 이후 (트레이스 × 변형)마다 `{"type":"result",…}`. 받아쓴 내용이 들어가므로 unix에서 폴더 0700·파일 0600, 새 파일만 만든다. 지우지 않는다(지우는 것은 사람 몫, 설계에 적는다) |
| 말투 변화 계산 | 트레이스와 같은 정의다: 이번 LLM 입력 → 새 결과로 `tone_shift`·`ending_changes`(LLM이 결과를 냈을 때만). 원래 결과와는 `same_as_original`(최종 텍스트가 같은가)와 원래 트레이스의 말투 값을 나란히 보인다 |
| 예상 호출 수 | (트레이스 × 변형) 중 LLM 단계까지 가는 실행 수: 시작 텍스트가 있고, 건너뛰기(`disabled`·`short_utterance`)에 걸리지 않고, 체인이 비지 않은 것. 폴백이 일어나면 실행마다 체인 길이까지 늘어 `max_calls`(실행 수 × 체인 칸 수)도 함께 보인다. 100 기준은 `estimated_calls`. 넘으면 `--yes` 없이 거부(표준 출력 비움, 종료 코드 1) |
| 실패의 단위 | 명령 실패(설정 DB·기록 DB 없음·읽지 못함, 없는 ID, 변형 오류, 체인을 만들지 못함, 호출 수 초과)는 호출 전에 끝나고 표준 출력을 비운다. 제공자 실패는 앱과 같이 체인 폴백으로 결과(`raw`)에 남는 데이터다 |
| 사람에게 예상 호출 수 보이기 | 실행 전에 표준 오류에 한 줄(`--json`이어도 표준 출력에는 섞지 않는다, 규칙 13). JSON 결과에도 `estimated_calls`·`max_calls` |
| 로그 | 실행 ID·트레이스 ID·변형 이름·수치만(D-24). 변형 이름은 사용자가 지은 것이지만 설정 값 수준으로 본다 — 지시문·규칙 본문은 남기지 않는다 |

## 작업 순서

| # | 작업 | 고칠 파일(예상) |
| --- | --- | --- |
| 1 | core: `Trace::run_llm` 본문을 crate 안 `clean_text`로 꺼냄(다시 돌리기가 같은 검사 경로를 쓴다) | `crates/core/src/trace.rs` |
| 2 | core `playground`: 트레이스 고르기(`TraceFilter`·`TraceQuery`, `tone_changed`·`fell_back`), 변형(`Variant`, 설정에 얹기·검증), 프롬프트 보기(`PromptView`, 층별 출처), 실험(`Experiment` 계획·예상 호출 수·`--yes` 검사·실행·`RunReport`·JSONL 줄), trait `LlmChains`·`RunSink` | `crates/core/src/playground/*.rs`(새), `crates/core/src/lib.rs` |
| 3 | config: 변형 파일을 타입으로 읽는 공개 함수 `read_yaml_typed`(문법·모르는 키·타입 오류에 설정 YAML과 같은 위치 붙은 진단) | `crates/config/src/de.rs`·`lib.rs` |
| 4 | runtime `playground`: `open(data_dir)`, `Assembly`로 `LlmChains` 구현, 파일 `RunSink`(권한) | `crates/runtime/src/playground.rs`(새), `lib.rs` |
| 5 | CLI: `prompt show`, `replay`, `compare`, `--data-dir`(로그도 따름), 사람용·JSON 출력, `traces list`가 core 거르기를 씀 | `apps/cli/src/playground.rs`(새), `main.rs`, `traces.rs` |
| 6 | 시험(아래), fmt·clippy·전체 시험 | 각 `tests` |
| 7 | 문서: playground.md(「로드맵」, 「CLI」 규칙, 「저장소 변경」 끝, 「전체 구조」 경계), config.md 「CLI가 설정을 읽는 자리」 표, workspace.md `cli --> store` 문단, 구현 안내 「문서 지도」(필요하면), 판단 기록 | `docs/…` |

## 시험 계획

가짜 LLM은 core 시험의 가짜 제공자, CLI 시험은 `wiremock` OpenAI 호환 서버다. 설정 DB·기록 DB는 임시 데이터 폴더에 시험이 만든다.

| 대상 | 시험이 보는 것 | 구분력 실증(되돌릴 코드) |
| --- | --- | --- |
| 부작용 없음 | `replay`·`compare` 뒤 기록 DB의 발화 수·`prompt_version` 행·파일 바이트가 그대로, 설정 DB 그대로 | 다시 돌리기 경로에 쓰기 연결로 여는 코드를 넣으면 깨지는지 — 타입으로 막혀 컴파일이 안 되면 그렇다고 적는다. 시험은 결과 비교로 본다 |
| 100회 `--yes` | 101회 예상이면 `--yes` 없이 종료 코드 1·표준 출력 빔·가짜 서버 요청 0, `--yes`면 돈다. 정확히 100은 돈다 | 기준 비교를 `>=`·검사 삭제로 바꿔 실패 확인 |
| 실패 시 표준 출력 빔 | 없는 ID·변형 오류·설정 DB 없음·`--from stt`에서 `--json`이어도 표준 출력 빈 문자열 | 오류 경로에서 JSON을 먼저 쓰게 바꿔 실패 확인 |
| 사용자 층은 기본 규칙 뒤에만 | `rules`·`rules_add`·`instructions` 변형의 system 프롬프트가 기본 템플릿 앞부분을 그대로 갖고 답변 금지 줄이 남음, 사용자 문구가 그 뒤에 | 변형 적용이 기본 규칙을 바꾸게(앞에 붙이게) 바꿔 실패 확인 |
| 로그에 내용 없음(카나리아) | 카나리아 텍스트를 담은 트레이스·변형으로 `-v` 실행 → 표준 오류·로그 파일에 카나리아 없음, 표준 출력과 runs 파일에는 있음 | 다시 돌리기 로그에 텍스트를 싣게 바꿔 실패 확인 |
| `--from` | `llm`은 `replaced_text`에서, `replace`는 `raw_text`에 변형 사전 치환, `stt`는 오류 | 시작 텍스트 고르기를 바꿔 실패 확인 |
| 예상 호출 수 | 시작 텍스트 없음·짧은 발화·꺼진 프로필·빈 체인이 빠짐, `max_calls` | 건너뛰기 계산을 빼 실패 확인 |
| runs 파일 | 이름·첫 줄·결과 줄 수, unix 권한 0600/0700 | 권한 설정을 빼 실패 확인 |
| 쿼리 문법 | ID 목록, 거르기, 섞음 오류, 빈 쿼리 | - |
| `prompt show` | 프로필 지정·기본·없는 프로필 오류, `--layers`의 층과 출처, 버전이 앱 조립과 같음 | - |

## B·C가 쓸 모양

- B: `prompt propose`의 회귀 확인은 `Experiment`(최근 K개 × 변경 전·후 두 변형)를 그대로 쓴다. 변경안(`patch.yaml`)을 `Variant`처럼 설정에 얹는 함수를 더하면 된다(같은 `apply` 자리). 설정 DB 쓰기는 runtime 쓰기 경로(`Edit`)에 `agent_apply` 출처를 더한다.
- C: MCP 도구는 같은 서비스 함수를 부른다(`get_prompt` → `prompt_view`, `replay`·`compare_variants` → `Experiment`, `list_traces` → `select_traces`). `talkloft-mcp`는 core만 의존하므로, 재료(`LlmChains`·`RunSink`·열린 DB)는 CLI가 runtime으로 만들어 넘긴다(새 간선 `mcp --> runtime`을 만들지 않는다). 호출 수 확인은 MCP에서 `--yes` 대신 도구 인자 `confirm_calls: true`로 같은 검사를 부른다.
