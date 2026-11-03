# 플레이그라운드 B(쓰기·안전장치) 구현 계획

- 트랙: 무음 트랙 순서 4([D-53](../../adr/d-53-two-track-roadmap.md)). 워크트리 `.worktrees/talkloft/silent-playground-b`, 브랜치 `jang2162/silent-playground-b`. A(읽기·실험)가 병합된 main 에서 시작했다.
- 결정: [D-56](../../adr/d-56-playground-scope.md)의 작업 B, [D-17](../../adr/d-17-playground.md), [D-27](../../adr/d-27-settings-store.md). 설계 원본: [playground](../../guides/design/playground.md) 「프롬프트 구조: 사용자별 층」·「프롬프트 버전」·「CLI」·「에이전트 스킬」 끝 문단·「안전장치」·「저장소 변경」, [config](../../guides/design/config.md) 「쓰기 경로」·「다른 프로세스가 쓴 변경」·「되돌리기」·「에이전트 제안」, [storage](../../guides/design/storage.md), [cleanup-prompt](../../guides/design/cleanup-prompt.md) 「출력 검사」, [evaluation](../../guides/design/evaluation.md) 「구성」·「지표」.
- 범위: `prompt propose`(회귀 확인)·`apply`·`history`·`rollback`, `examples add`, `dict add`, `prompt export`·`import`(프롬프트 팩), `prompt_proposal`·`prompt_version` 기록. C(MCP·스킬)와 음성 트랙 몫(최근 오디오 보관·`--from stt`)은 하지 않는다. 데스크톱 앱 화면은 고치지 않는다.

## 고치지 않는 파일

`apps/desktop/src-tauri/src/dictation/`, `crates/core/src/preview.rs`, `apps/desktop/ui/src/preview/`, `docs/guides/design/floating-ui.md`, `docs/guides/design/selection-context.md`. 이 계획은 `dictation/`이 리터럴로 만드는 공개 구조체에 필드를 더하지 않는다(더하는 곳: core `playground`의 결과 타입, runtime `settings::WriteError` 변형 하나 — 데스크톱 `settings_screen.rs`의 `match`는 나머지 갈래 `Err(error)`가 있어 깨지지 않는다).

## 설계의 빈 곳과 정한 것

| 빈 곳 | 정한 것 |
| --- | --- |
| 변경안 `patch.yaml` 의 전체 문법 | 사용자 층만 있다. 최상위 키는 `version`(선택, 1), `rules`, `styles`, `profiles`, `examples`, `dictionary` 뿐이고 모르는 키는 오류다(위치 붙음 — A 의 `read_yaml_typed`). 그래서 기본 템플릿·기본 스타일·출력 검사·체인·모델을 바꾸는 변경안은 문법에서 거부된다(규칙 9). `rules: { add: [줄…], append: "본문" }`(공통 지침 끝에 `- 줄`을 더함 / 본문 덩어리를 덧붙임, 이미 있는 줄·덩어리는 건너뜀). `styles: { <이름>: { base: <내장>, add: [규칙…] } }`(내장 스타일이면 추가 규칙, 새 이름이면 새 스타일. `base`는 새 스타일에만, 내장 스타일만). `profiles: { <id>: { instructions: "…" } }`(있는 프로필의 지시문만 바꿈. 다른 키는 오류). `examples: { add: [{ id?, from_trace? \| input?, output, scope? }] }`(`from_trace`와 `input` 중 하나). `dictionary: { vocabulary: { add: [용어…] }, replacements: { add: [{ match, to, regex?, particles? }] } }`(같은 `match`면 그 자리에서 바꿈). 바뀌는 것이 하나도 없는 변경안은 오류다 |
| 변경안의 검증 | ① 문법·타입·모르는 키: 파일·줄·열·키 경로. ② 의미: 없는 프로필, `base`가 내장이 아님, 내장 스타일에 `base`, 빈 `output`, 없는 `from_trace`·톰스톤·전사 없는 발화, 겹치는 예시 `id`(내용이 같으면 건너뜀). 키 경로(`examples.add[0].from_trace`)로 알린다. ③ 얹은 뒤 설정 전체를 쓰기 경로와 같은 검증(`Settings::to_config_set`)으로 본다 — 오류면 거부, 경고는 싣는다 |
| 변경안을 어떻게 얹나 | core `playground::Patch`를 `resolve`(트레이스 → 예시 `input`, 새 예시 `id`는 `ex-<ULID>`, `source: utterance/<id>`)한 `ResolvedPatch`가 저장된 값(`Settings`)에 얹는다. 결과는 바뀐 몫들의 `Change::ReplaceParts`다. 쓰기 경로의 `Change`에 새 갈래를 더하지 않는다 |
| 제안의 수명 | 제안에 「바꾸는 몫들의 저장된 값의 해시」(`base_digest`, sha256)를 묶는다. `apply`는 쓰기 잠금을 잡고 다시 읽은 그 몫들의 해시가 같을 때만 다시 읽은 값에 변경안을 얹는다. 다르면(그사이 사람이 가져오기·화면으로 고쳤거나 다른 제안을 적용했다) 거부하고 다시 `propose`하라고 알린다. 다른 몫(기기 설정 등)이 바뀐 것은 막지 않는다 — 변경안이 얹히는 자리가 그대로이기 때문이다. 같은 제안을 두 번 적용하는 것도 이 검사와 상태(`open`만)가 막는다 |
| 회귀 확인의 대상과 시작 단계 | 최근 트레이스(`--traces <query>`, `compare`와 같은 문법, 기본 최근 20)와 평가 세트 `dev`의 답변 함정 범주(`category: ai_coding_question`, D-14 「구성」 첫 줄). 변경 전(지금 설정)·후(얹은 설정) 두 변형을 A 의 실험으로 돌린다. 시작은 늘 `--from replace`다 — 사전 변경도 비교에 들고, 전·후가 같은 치환 경로를 지난다 |
| 평가 세트를 오디오 없이 무엇으로 | 매니페스트의 `verbatim`(말한 그대로)을 STT 원문으로 보고 그 변형의 사전 치환 → LLM. 프로필은 항목의 `profile`을 지금 설정에서 찾고(없으면 프로필 없음 + `profile_missing`), 정답 `expected`와 `terms`로 잰다. STT 캐시는 쓰지 않는다(모델·VAD 키에 묶여 있어 지금 설정과 맞는 캐시가 있다는 보장이 없고, 답변 함정은 LLM 단계의 일이다). 매니페스트는 `--eval-manifest <파일>`, 없으면 작업 폴더의 `eval/manifest.yaml`(`talkloft eval`과 같은 기본). 없으면 건너뛰고 결과에 「평가 세트 없음」을 싣는다(설계 「있으면」). `verbatim`이 빈 항목은 뺀다 |
| 「답변·요약으로 보이는 결과」 판정 | 실행 하나가 둘 중 하나면 센다: ① 출력 검사가 길이 비율·용어 손실로 응답을 거부했다(cleanup-prompt 「출력 검사」가 답변·요약을 거르는 항목), ② LLM 결과가 기준 텍스트와 CER 0.3을 넘게 다르다(evaluation 「답변·요약 확인 후보」와 같은 기준). 기준 텍스트는 평가 항목이면 `expected`, 트레이스면 이번 LLM 입력이다. CER·용어 판정은 `talkloft eval`의 함수(`talkloft_eval::metrics`)를 쓴다 — core 는 `Scorer` trait 으로 받고 CLI 가 eval 것을 넣는다(core 의존을 늘리지 않고 정의를 하나로 둔다) |
| 비교 지표 | 변형마다: 실행 수, LLM·raw·건너뜀 수, 출력 검사에 걸린 응답 수, 답변·요약 의심 수, 말투 등급 유지율(이번 LLM 입력 → 결과, core `tone::compare(..).level_matches()`의 합), 영어 용어 정확도(평가 항목은 `terms`, 트레이스는 이번 LLM 입력에 나온 사전 용어(전·후 사전의 합집합) 중 결과에 나온 비율 — eval 과 같은 판정). LLM 결과가 없는 실행(raw·건너뜀)은 말투·용어 분모에 넣지 않는다(raw 는 입력 그대로라 지표를 좋아 보이게 한다) |
| 경고 기준 | 설계 그대로 둘: 답변·요약 의심 수가 변경 후에 늘었다, 영어 용어 정확도(비율)가 변경 후에 떨어졌다. 출력 검사·말투는 보이기만 한다. 회귀 확인의 실행이 하나도 LLM 결과를 내지 못했으면(체인 실패·전부 건너뜀) 「확인하지 못함」 경고를 붙인다 — 비교가 없는 제안을 경고 없이 적용하게 두지 않는다. 경고가 있는 제안은 `apply --force` 없이 거부한다. 문턱(조금이라도)은 LLM 의 흔들림으로 경고가 날 수 있다는 것을 받아들인 값이다 — 사람이 결과를 보고 `--force`로 넘긴다 |
| 예상 호출 수 | A 와 같다: (트레이스 + 평가 항목) × 2 변형 중 LLM 까지 가는 실행. 100회 넘으면 `--yes`. 검사는 core 실행 안에 하나 |
| `apply` 의 기록 | 설정 DB: 쓰기 경로(`Edit::AgentApply`의 길, 잠금 안에서 다시 읽고 얹기 → 검증 → 커밋), 변경 기록 출처 `agent_apply`. 기록 DB: 바뀐 프롬프트 버전(지금 설정의 모든 프로필 + 프로필 없음 중 system 이 바뀐 것)을 `prompt_version`에 출처 `agent_apply`로 먼저 남기고(같은 해시가 이미 있으면 그대로), 제안을 `applied`로 바꾸며 `preview_json.applied`에 변경 기록 ID·프롬프트 버전 ID를 남긴다. 그래서 앱이 그 버전을 처음 써도 행은 `agent_apply`로 남는다 |
| 두 DB 를 걸친 적용의 순서 | 설정 DB 커밋이 먼저다(실제 효과). 그 뒤 기록 DB 쓰기가 실패하면 「설정은 적용했다(변경 기록 ID), 기록 DB 에 적용 표시를 남기지 못했다」로 실패를 알린다. 같은 제안을 다시 적용하려 해도 `base_digest`가 달라 거부되므로 두 번 얹히지 않는다 |
| 이력과 연결 | `prompt_version`에 변경 기록 ID 열이 없다. 마이그레이션을 더하지 않고, 적용한 제안의 `preview_json.applied`가 변경 기록 ID ↔ 프롬프트 버전을 잇는다. `prompt history`는 ① 사용자 층 몫(`prompt_*`·`profiles`·`dictionary`)을 바꾼 설정 DB 변경 기록(출처, 바뀐 몫, `agent_apply`면 제안 ID·프롬프트 버전 ID, 되돌릴 수 있는가)과 ② 기록 DB 의 프롬프트 버전(최근 50, 출처, 만든 변경 기록 ID — 아는 것만)을 함께 보인다 |
| `rollback` | `settings undo`와 같은 되돌리기(`Edit::Undo`, 변경 기록 출처 `undo`)이고, 대상 기록의 출처가 `agent_apply`가 아니면 거부한다. `settings undo`처럼 `--yes` 없이는 미리보기만 보인다(설계 「같은 되돌리기」를 따름, MCP 의 `confirm: true`와 짝). 되돌려 바뀐 프롬프트 버전은 출처 `rollback`으로 남긴다 |
| 프롬프트 팩 | 팩은 변경안 파일 그 자체다(`version: 1` + 머리 주석). `prompt export --output <파일>`은 지금 사용자 층 전체(공통 지침 본문 → `rules.append`, 스타일 → `styles`, 예시 → `examples.add`(원래 `id`·`source` 유지), 프로필 지시문 → `profiles`, 사전 → `dictionary`)를 쓴다. 같은 이름 파일이 있으면 쓰지 않는다. `prompt import <파일>`은 `propose`와 같은 길이고 하나만 다르다: 받는 쪽에 없는 프로필의 지시문은 오류 대신 건너뛰고 경고한다(남의 프로필 이름은 대개 없다). 그래서 가져오기도 회귀 확인과 `apply`를 거친다 |
| `examples add`·`dict add` | 변경안 하나를 만들어 `propose`와 같은 길로 간다. `examples add --from-trace <id> --output "…" [--scope style=<s>\|profile=<p>] [--id <id>]`, `dict add --match … --to … [--regex] [--no-particles]`. 결과는 제안 ID 다 — 적용은 `prompt apply` |
| propose 가 쓰는 곳 | 기록 DB 의 `prompt_proposal` 한 행과 `playground/runs/<실행 ID>-propose.jsonl`뿐이다. 기록 DB 는 새 `PlaygroundStore`(store)로 연다: 파일을 만들지 않고 판을 올리지 않으며(CLI 규칙), 쓰기 메서드는 제안·프롬프트 버전뿐이다. 설정 DB 는 읽기 전용으로 연다 |
| 리뷰 사소 4(긴 실행의 결과 유실) | 이번에 다룬다. `propose`는 실행이 두 배라 길다. `RunSink`를 줄 단위로 바꾼다: 첫 호출 전에 파일을 열어 머리 줄을 쓰고, 결과마다 한 줄을 덧붙이고, 끝에 `{"type":"end","results":N}`을 쓴다. 중간에 끊으면 이미 쓴 호출의 결과가 남고, 끝 줄이 없어 덜 끝난 실행인 것을 안다. 줄을 못 쓰면 다음 호출 전에 멈춘다(기록 없이 돈을 쓰지 않는다). 파일을 열지 못하면 아무것도 부르지 않는다 |
| 로그 | 제안·실행·변경 기록·발화 ID, 수, 경고 개수, 몫 이름만. 변경안 본문·지시문·예시·결과 텍스트는 싣지 않는다(카나리아 시험) |

## C 가 쓸 모양

- 서비스 함수: `Patch::from_value`(값 → `Patch`), `Patch::resolve(&ReadOnlyStore)`, `plan_proposal(store, settings, platform, ProposalRequest)` → `ProposalPlan::run(confirmed, chains, sink, scorer)` → `ProposalOutcome`(제안 행에 넣을 `patch_json`·`preview_json`과 `--json` 출력) → runtime `playground::record_proposal`(제안 행을 넣는 유일한 길, 열린 제안. 리뷰 반영에서 더함). 적용·되돌리기는 runtime `playground::apply_proposal`·`rollback`(설정 DB 쓰기 + 프롬프트 버전 기록 + 제안 상태). MCP 의 `apply_prompt_change`·`rollback_prompt`는 `confirm: true`일 때만 이 함수를 부르고(`--yes`·`--force`는 도구 인자 `force`로), 재료(`PlaygroundStore`·`SettingsStore`·`AssemblyChains`·`RunFiles`·`EvalScorer`)는 CLI 가 만들어 넘긴다(`mcp --> runtime` 간선을 만들지 않는다).
- `propose_prompt_change`의 결과는 `--json` 출력과 같은 값이다.

## 작업 순서

| # | 작업 | 고칠 파일(예상) |
| --- | --- | --- |
| 1 | 계획(이 문서) | `docs/superpowers/plans/2026-11-02-playground-b.md` |
| 2 | store: `Store::open_for_playground`→`PlaygroundStore`(읽기 + 제안 넣기·적용 표시·프롬프트 버전 저장·최근 버전·적용한 제안 목록), 시험 | `crates/store/src/store.rs`·`lib.rs`·`tests.rs` |
| 3 | core: `RunSink` 줄 단위(머리·결과·끝 줄), 실험의 평가 항목(`Probe`)과 미리 만든 변형 설정, `ExperimentKind::Propose` | `crates/core/src/playground/experiment.rs`·`mod.rs`·`tests.rs`, runtime `playground.rs` |
| 4 | core: `Patch`·`ResolvedPatch`(문법·해석·얹기·`base_digest`), `plan_proposal`·회귀 지표·경고(`Scorer`), 팩 내보내기(`export_pack`) | `crates/core/src/playground/patch.rs`·`proposal.rs`(새) |
| 5 | runtime: 쓰기 경로에 「잠금 안에서 다시 읽은 값으로 바꿀 것을 만드는」 길(`write_with`) + `WriteError::Rejected`, `playground::apply_proposal`·`rollback`·프롬프트 버전 기록 | `crates/runtime/src/settings/mod.rs`·`playground.rs` |
| 6 | CLI: `prompt propose·apply·history·rollback·export·import`, `examples add`, `dict add`, `EvalScorer`·평가 항목 읽기 | `apps/cli/src/playground.rs`·`proposal.rs`(새)·`main.rs` |
| 7 | 시험(아래), fmt·clippy·전체 시험 | 각 `tests` |
| 8 | 문서: playground.md(변경안 문법, 회귀 확인, 제안 수명, 이력, 팩, runs 끝 줄, 「로드맵」), config.md(「CLI가 설정을 읽는 자리」 표, 「에이전트 제안」), storage.md(`prompt_proposal`의 JSON 모양), 판단 기록 | `docs/…` |

## 시험 계획

가짜 LLM 은 core 시험의 가짜 제공자, CLI 시험은 `wiremock` OpenAI 호환 서버다. 설정 DB·기록 DB 는 임시 데이터 폴더에 시험이 만든다.

| 대상 | 시험이 보는 것 | 구분력 실증(되돌릴 코드) |
| --- | --- | --- |
| 사용자 층 밖 거부(규칙 9) | `base_template`·`guard`·`llm` 키, `profiles.<id>.llm.chain` 같은 변경안이 위치 붙은 오류로 거부되고 아무것도 쓰지 않음. 얹은 설정의 system 이 기본 템플릿 앞부분·답변 금지 줄을 그대로 갖고 사용자 줄은 그 뒤 | `deny_unknown_fields`를 뺌 / 공통 지침을 앞에 붙임 |
| 경고 있는 제안은 `--force` 없이 거부 | 답변 의심이 느는 제안 → `apply` 실패·설정 DB 그대로, `--force`면 적용 | 경고 검사 없앰 |
| 경고 판정 | 답변 의심 증가·용어 정확도 하락·확인 못 함에 경고, 같으면 없음 | 비교 방향 뒤집음 |
| `apply` 의 출처 `agent_apply` | 변경 기록 출처·바뀐 몫, `prompt_version` 출처 `agent_apply`, 제안 `applied` | 출처를 `Import`로 |
| 제안의 수명 | propose 뒤 같은 몫을 가져오기로 바꾸면 apply 거부, 다른 몫은 통과, 두 번 apply 거부 | 해시 검사 없앰 |
| `rollback` 대상 | `import` 기록 거부, `agent_apply` 기록은 되돌리고 출처 `undo`, 프롬프트 버전 `rollback` | 출처 검사 없앰 |
| propose 는 `prompt_proposal`만 | 설정 DB 바이트 그대로(빈 `-wal`·`-shm` 뺌), 기록 DB 의 다른 테이블 행 그대로, 제안 행 하나 | propose 가 프롬프트 버전을 씀 |
| 100회 `--yes` | 101회 예상이면 거부·호출 0·제안 없음 | 확인 검사 없앰 |
| 실패 시 표준 출력 비움 | 변경안 오류·없는 제안·경고 거부·rollback 거부에서 `--json`이어도 비움 | 오류 전에 JSON 을 씀 |
| 로그에 내용 없음(카나리아) | 카나리아 지시문·예시로 propose·apply → 표준 오류·로그 파일에 없음, 표준 출력·runs 파일에는 있음 | 로그에 지시문을 실음 |
| 줄 단위 runs 파일 | 머리·결과·끝 줄, 중간 실패 시 쓴 줄이 남고 끝 줄 없음, 줄 쓰기 실패면 다음 호출 안 함 | 끝에 한 번에 쓰기로 되돌림 |
| 앱이 알아챔 | 앱 연결(`SettingsDb`)이 CLI 연결의 `agent_apply` 커밋을 `poll`로 다시 읽음 | (기존 감시 시험과 같은 길 — 새 코드 없음) |
| 팩 | export → 다른 데이터 폴더에 import(propose) → apply 하면 사용자 층이 같아짐, 없는 프로필은 경고로 건너뜀, 같은 이름 파일이면 쓰지 않음 | 없는 프로필을 오류로 |
| `examples add`·`dict add` | 제안이 생기고 apply 뒤 예시(`source: utterance/<id>`)·치환 규칙이 들어감 | - |
