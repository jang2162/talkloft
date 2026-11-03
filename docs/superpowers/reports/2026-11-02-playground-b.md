# 플레이그라운드 B(쓰기·안전장치) 판단 기록

- 트랙: 무음 트랙 순서 4([D-53](../../adr/d-53-two-track-roadmap.md)), [D-56](../../adr/d-56-playground-scope.md)의 작업 B. 브랜치 `jang2162/silent-playground-b`(A 가 병합된 main 에서 시작).
- 계획: [2026-11-02-playground-b](../plans/2026-11-02-playground-b.md). 설계 원본: [playground](../../guides/design/playground.md).

## 만든 것

| 자리 | 내용 |
| --- | --- |
| store | `Store::open_for_playground` → `PlaygroundStore`: 파일을 만들지 않고 판을 올리지 않는 기록 DB 연결. 읽기는 `ReadOnlyStore` 그대로, 쓰기는 제안 넣기·적용 표시(`mark_prompt_proposal_applied`, 열린 제안만)·프롬프트 버전 저장뿐(compile_fail 문서 시험). `recent_prompt_versions`·`applied_prompt_proposals` |
| config | `settings::to_yaml`(값 하나를 블록 YAML 로 — 팩 내보내기) |
| core `playground::patch`(새) | 변경안 `Patch`(모르는 키는 오류 — 사용자 층만), `resolve`(`from_trace` → 그 발화의 LLM 입력, `source: utterance/<id>`, 새 예시 ID `ex-<ULID>`), `ResolvedPatch::apply`(저장된 값에 얹어 바뀐 몫·건너뛴 것, 의미 오류는 키 경로로 모두), `base_digest`, `PatchRecord`(제안 행의 `patch_json`), `export_pack`·`PACK_HEADER`, `MissingProfile` |
| core `playground::proposal`(새) | `plan_proposal`(얹기 → 설정 전체 검증 → 변경 전·후 두 변형의 실험 계획) → `ProposalPlan::run`(실험 + 지표 + 경고), `VariantMetrics`(실행·LLM·raw·건너뜀·응답·출력 검사 걸림·답변·요약 의심·말투 등급 유지·영어 용어 정확도), `compare`(경고 셋), `Scorer` trait(CER·용어 판정을 `talkloft eval` 것으로 받음), `EvalSet`, `preview_warnings` |
| core `playground::experiment` | `RunSink` 를 줄 단위로(`open` → `RunWriter::line`·`finish`, 끝 줄 `{"type":"end"}`), 평가 항목 `Probe`(오디오 없이 `verbatim` 에서 치환부터), 미리 만든 설정으로 계획하는 `plan_settings`, `ExperimentKind::Propose`, 결과의 `eval_item`·`RunResult::subject`. `changed_prompt_versions`(mod) |
| runtime `settings` | `write_agent_apply`: 쓰기 잠금 안에서 다시 읽은 저장된 값으로 바꿀 것을 만드는 쓰기 경로(출처 `agent_apply`), 거부는 `WriteError::Rejected`. `write` 는 같은 안쪽 함수(`write_inner`)를 부른다(동작 그대로) |
| runtime `playground` | `RunFiles` 줄 단위 쓰기, `apply_proposal`(열린 제안만, 경고는 `force`, 해시 검사, 설정 커밋 뒤 프롬프트 버전 `agent_apply` + 적용 표시), `rollback_preview`·`rollback`(`agent_apply` 기록만, `Edit::Undo`, 프롬프트 버전 `rollback`), `prompt_history` |
| CLI `proposal.rs`(새) | `prompt propose·apply·history·rollback·export·import`, `examples add`, `dict add`. `EvalScorer`(eval 의 `char_errors`·`term_accuracy`), 평가 세트 답변 함정 범주 읽기(`--eval-manifest`, 없으면 `eval/manifest.yaml`, 없으면 건너뜀) |
| 데스크톱 | `commands/error.rs` 의 `WriteError` 짝짓기에 `Rejected` 한 갈래(앱은 내지 않는다). 음성 트랙 몫 파일은 고치지 않았다 |
| 문서 | playground.md(전체 구조 경계, 프롬프트 버전 출처, CLI 표, 변경안 전체 문법과 규칙, 안전장치 정의, runs 줄 단위·끝 줄, `prompt_proposal` JSON 모양, 로드맵), config.md(CLI 표, 「에이전트 제안」), storage.md(「운영」 `PlaygroundStore`) |

## 브리프·설계에 없던 판단

계획 「설계의 빈 곳과 정한 것」 표대로 했고 playground.md·config.md 로 옮겼다. 계획과 달라진 것:

- 「확인하지 못함」 경고의 기준: 계획은 「LLM 결과가 없음」이었지만 「출력 검사까지 간 응답이 없음」으로 바꿨다. 변경 후 응답이 모두 답변이라 출력 검사가 거부하면(raw) LLM 결과는 0개지만 확인은 한 것이고, 그것은 「답변·요약 증가」 경고의 몫이다(CLI 시험에서 드러남).
- `prompt rollback` 미리보기는 읽기 전용 연결로 본다(`rollback_preview`, `settings undo` 와 같다). 계획에 없던 나누기다.
- `examples add` 에 `--id` 를 더했다(팩·사람이 ID 를 정할 수 있게. 없으면 `ex-<ULID>`).
- `prompt export` 의 출력은 `--output <파일>` 필수다(받아쓴 예시가 터미널로 흘러가지 않게, `settings export` 와 같은 「같은 이름이면 쓰지 않음」).

## 설계와 다르게 한 것

- playground.md 「프롬프트 버전」의 「에이전트 적용·되돌리기로 생긴 버전도 앱이 처음 쓰면 `user_edit`로 남는다」를 고쳤다: 브리프의 「`prompt_version` 기록」대로 `apply`·`rollback` 이 바뀐 버전을 앱보다 먼저 `agent_apply`·`rollback` 으로 남기므로 그 버전은 그 출처로 남는다. 저장소 표(`source` 의 `agent_apply`·`rollback`)는 원래 이것을 전제했다.
- `playground/runs/` 에 끝 줄 `{"type":"end"}` 를 더했다(줄 단위 쓰기에서 덜 끝난 실행을 가르기 위해).
- 스키마는 바꾸지 않았다. 변경 기록 ↔ 프롬프트 버전의 연결은 새 열 대신 적용한 제안의 `preview_json.applied` 에 둔다.

## 검증

- `cargo test --workspace --no-fail-fast -- --skip paste::macos`: 종료 코드 0. `test result` 줄 66개 합계 통과 1446, 실패 0, 무시 55(A 병합 때 1419). `... ok` 줄로 세면 1445 — A 와 같은 엔진 시험(`killing_a_hung_worker_returns_promptly`)의 출력이 끼어든 줄이다.
- 새 시험 27개: store 2개 + `PlaygroundStore` compile_fail 문서 시험 1개, core `playground::tests` 12개(줄 단위 기록 1, 변경안 5, 제안·회귀 확인 5, 설계 문서의 변경안 예시 읽기 1), runtime `playground::tests` 4개, CLI `tests/proposal.rs` 8개. 기존 시험은 runs 파일 끝 줄(core·CLI 각 1개)과 문서 예시 시험의 블록 분류·수(config `doc_examples`)를 맞췄고, `main.rs` 의 `models_subcommands_parse` 에 새 명령 여덟 줄을 더했다.
- 처음 전체 시험에서 config `every_yaml_block_in_guides_is_classified` 가 실패했다(playground.md 에 더한 변경안 전체 문법 블록이 분류표에 없음). 분류표에 넣고, 두 변경안 블록이 지금 `Patch` 로 읽히는지 core 시험을 더한 뒤 위 결과다.
- `cargo fmt --all --check` 종료 0, `cargo clippy --workspace --all-targets -- -D warnings` 종료 0. UI 는 고치지 않았다. `Cargo.lock` 은 바뀌지 않았다(CLI 개발 의존에 `rusqlite` 를 더했지만 이미 잠겨 있던 판이다).
- 음성 트랙 몫 파일(`dictation/`, `core/src/preview.rs`, `ui/src/preview/`, `floating-ui.md`, `selection-context.md`) 변경 0개, core 의존 추가 없음.
- 띄운 것: 백그라운드 `cargo` 빌드·시험 프로세스(캐시 데우기, 전체 시험 두 번, 구분력 실증) / 끈 것: 모두 스스로 끝났다(남은 프로세스 없음). wiremock 서버는 시험 안에서만 떴다.

## 구분력 (프로덕션 코드를 되돌려 `--no-fail-fast` 로 돌림, 매번 `git checkout` 으로 복구 뒤 `git status` 에 커밋하지 않은 이 판단 기록만 남음)

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| `Patch` 의 `deny_unknown_fields` 없앰(사용자 층 밖 키) | core `patches_outside_the_user_layer_are_rejected`. CLI `bad_patches_fail_before_any_call_and_leave_no_proposal` 는 실패하지 않았다 — 파일 경로는 `read_yaml_typed` 가 모르는 키를 따로 오류로 올려 두 겹으로 막힌다(MCP 의 값 경로는 `deny_unknown_fields` 하나다) |
| 공통 지침을 기본 템플릿 앞에(prompt.rs, 규칙 9) | core `proposal_user_layers_only_append_after_the_base_rules`, `variant_user_layers_only_append_after_the_base_rules` |
| `apply` 의 경고 검사 없앰 | runtime `a_warned_proposal_needs_force`, CLI `a_warned_proposal_is_refused_without_force` |
| 답변 증가 비교 방향 뒤집음 | core `more_answers_after_the_change_warn`, `comparison_flags_term_drops_and_unchecked_runs`, CLI `a_warned_proposal_is_refused_without_force` |
| `apply` 의 변경 기록 출처를 `import` 로 | runtime `apply_goes_through_the_write_path_as_agent_apply_and_the_app_notices`, `a_warned_proposal_needs_force`, `rollback_takes_only_agent_apply_records`, CLI `propose_records_only_a_proposal_and_apply_writes_as_agent_apply`, `a_warned_proposal_is_refused_without_force` |
| 제안 해시(`base_digest`) 검사 없앰 | runtime `a_proposal_goes_stale_when_its_parts_change` |
| `rollback` 의 `agent_apply` 검사 없앰 | runtime `rollback_takes_only_agent_apply_records`, CLI `propose_records_only_a_proposal_and_apply_writes_as_agent_apply` |
| propose 가 기록 DB 를 `Store::open` 으로 열어 기기 행을 씀 | CLI `propose_records_only_a_proposal_and_apply_writes_as_agent_apply`(다른 테이블 행 비교) |
| 100회 확인 없앰 | core `more_than_the_limit_needs_confirmation_and_calls_nothing_without_it`, CLI `more_than_100_calls_need_yes`(propose) |
| `apply` 가 실패 전에 표준 출력에 씀 | CLI `bad_patches_fail_before_any_call_and_leave_no_proposal` 외 성공 경로 시험 다섯 |
| 로그에 변경안 공통 지침·지시문을 실음 | CLI `logs_carry_ids_and_counts_but_no_content`(카나리아) |
| 결과 줄을 끝에 한꺼번에 씀(줄 단위 되돌림) | core `a_sink_that_stops_accepting_lines_stops_the_calls` |
| `prompt import` 가 없는 프로필을 오류로 | CLI `prompt_packs_round_trip_through_import` |
| 「확인하지 못함」을 LLM 결과 수로(계획의 첫 정의) | CLI `a_warned_proposal_is_refused_without_force` |

「propose 가 설정 DB 에 쓰지 않음」은 설정 DB 를 읽기 전용 연결(`SettingsStore::open_read_only`)로만 열어 쓰는 코드를 넣으면 컴파일이 안 된다(A 와 같은 사정). CLI 시험은 설정 DB 바이트가 그대로인지 함께 본다.

## dev 평가가 필요 없는 근거

기본 설정(내장 기본값·기본 YAML)과 정리 결과를 바꾸지 않았다. 앱의 받아쓰기 경로(`dictation/`, `Trace::run_llm`, `Cleaner`)는 고치지 않았다. 바꾼 것은 CLI 의 새 명령, 플레이그라운드 실험(다시 돌리기 결과의 기록 방식), 설정 DB 쓰기 경로에 더한 길(`write_agent_apply`, 기존 `write` 는 같은 안쪽 함수를 부를 뿐 동작 그대로 — 기존 runtime 설정 시험 통과)이다.

## 남은 것

- C 에 넘길 것: MCP 의 `propose_prompt_change` 는 `Patch::from_value` → `resolve` → `plan_proposal` → `run`(`confirm_calls` 로 `confirmed`), `apply_prompt_change`·`rollback_prompt` 는 `confirm: true` 일 때만 runtime `apply_proposal`(`force` 인자)·`rollback`, `list_prompt_history` 는 `prompt_history`. 제안 행은 runtime `record_proposal`(회귀 확인 결과 → 열린 제안) 하나로만 넣는다 — store 의 `insert_prompt_proposal` 을 직접 부르지 않는다. 재료(`PlaygroundStore`·`SettingsStore`·`AssemblyChains`·`RunFiles`·`EvalScorer`)는 CLI 가 만들어 넘긴다(`mcp --> runtime`·`mcp --> eval` 간선을 만들지 않는다). `EvalScorer` 는 지금 CLI 안에 있다 — C 에서 함께 쓰려면 CLI 모듈에서 꺼내 넘긴다. 몫별 미리보기 JSON(`settings_preview`)도 CLI 의 `settings::preview_json` 이다.
- 제안의 `discarded` 상태는 쓰지 않는다. 묵은 제안은 `apply` 가 해시로 거부할 뿐 목록에서 치우는 명령은 없다.
- `examples add --from-trace` 의 입력은 그 발화의 LLM 입력(치환 후)이다. 수정 로그(`correction`)를 출력으로 쓰는 길(7단계 few-shot)은 없다.
- 회귀 확인의 「답변·요약」 경고 문턱은 「조금이라도 늘면」이다. 실제 LLM 의 흔들림으로 경고가 잦으면 평가로 문턱을 다시 본다.
- 데스크톱 설정 화면에서 에이전트 적용 기록을 보이는 것(「가져오기·내보내기」의 기록 목록은 이미 `agent_apply` 를 보인다)은 이번 범위가 아니다.

## 음성 확인 묶음·앱 화면 확인

없다. 실제 앱을 띄우지 않았고 실제 데이터 폴더·실제 LLM API 를 쓰지 않았다(가짜 제공자·wiremock, 임시 데이터 폴더). 「앱이 켜져 있으면 2초 안에 알아챔」은 runtime 시험(`apply_goes_through_the_write_path_as_agent_apply_and_the_app_notices`)이 앱의 연결(`SettingsDb::poll`)로 본다.

## 지침 보고

- 무엇이 빠졌나 1: 설계 문서(`docs/guides/`)에 YAML 코드 블록을 더하면 config 의 문서 예시 시험(`crates/config/tests/doc_examples.rs` 의 `EXPECTED` 분류표와 블록 수 단언)이 실패한다. 이번에 변경안 전체 문법 블록을 더하고 전체 시험에서야 알았다.
  - 어느 문서 어느 절: `docs/guides/implementation-guide.md` 「구현 중 확인할 것」 표.
  - 넣을 문장(새 줄): 「| 설계 문서에 YAML 블록을 더했거나 뺐는지 | `crates/config/tests/doc_examples.rs` 의 `EXPECTED` 에 그 블록의 쓰임(`File`·`Fragment`·`NotConfig`)을 순서대로 넣고 블록 수 단언을 맞춘다. 설정이 아닌 블록도 분류해야 한다(`cargo test -p talkloft-config --test doc_examples`) | [config](design/config.md) |」
- 무엇이 빠졌나 2: CLI 시험의 가짜 LLM 응답은 기본 사전(`리액트→React`, `유즈 이펙트→useEffect`)을 지난 입력의 영어 용어를 지켜야 출력 검사(용어 손실)를 지난다. 한글 그대로 둔 가짜 응답은 모두 `raw` 로 끝나 「LLM 결과」를 보는 시험이 엉뚱하게 실패한다(이번에 한 번 걸렸다).
  - 어느 문서 어느 절: 같은 표.
  - 넣을 문장(새 줄): 「| 가짜 LLM 응답이 출력 검사를 지나는지 | `common::settings_db` 는 기본 사전을 넣으므로 입력의 `리액트`·`유즈 이펙트` 는 `React`·`useEffect` 로 바뀐다. 가짜 응답에 그 용어를 영어로 두지 않으면 용어 손실로 `raw` 가 된다(`apps/cli/tests/proposal.rs` 의 `CLEANED`) | [cleanup-prompt](design/cleanup-prompt.md) |」

## 리뷰 반영

리뷰 판정은 「고친 뒤 병합」(중요 1, 사소 6). 코디네이터 판정으로 1~7 모두 고쳤다.

| 발견 | 처리 | 시험 |
| --- | --- | --- |
| 중요 1: `apply` 가 제안의 바뀌는 몫 밖을 쓸 수 있다 | `apply_proposal` 의 쓰기 잠금 안에서, 다시 얹은 결과의 바뀌는 몫이 제안의 `parts` 와 다르면 `WriteError::Rejected`(다시 `propose`). 리뷰의 고칠 방향 ①(가장 작은 것). playground.md 「변경안·제안의 규칙」 넷째 줄, config.md 「에이전트 제안」 첫 줄에 문장 | runtime `apply_refuses_when_its_parts_differ_from_the_proposal`(리뷰 재현과 같은 순서: 적용 → 같은 줄+사전 제안 → 되돌림 → 적용 거부, 아무것도 쓰지 않음) |
| 사소 2: `propose` 가 `device_id`·기록 DB 쓰기 연결을 LLM 호출 뒤에 확인 | 둘 다 회귀 확인 전에 읽고 연다. 쓰기 금지 파일은 SQLite 가 오류 없이 읽기 전용으로 열기 때문에, `Store::open_for_playground` 가 `is_readonly` 면 오류를 낸다 | CLI `propose_checks_the_device_id_and_a_writable_history_before_any_call`(기기 ID 파일 없음·DB 0444 각각 호출 0, 제안 행 0) |
| 사소 3a: `write_agent_apply` 가 사용자 층 밖도 쓴다 | 돌려준 몫과 `parts_of(change)` 가 모두 `USER_LAYER_PARTS` 가 아니면 거부(겹 방어) | runtime `agent_apply_writes_only_the_user_layer`(선언 몫 `config`, 선언은 `prompt_rules` 인데 바꿀 것이 `vad.pause_ms` — 둘 다 거부) |
| 사소 3b: 아무 행이나 넣을 수 있는 제안 행 경로 | runtime `playground::record_proposal(history, device_id, &ProposalOutcome)` — 회귀 확인 결과의 `patch_json`·`preview_json` 을 열린 제안으로 넣는다. CLI 는 이것만 부른다. store 메서드는 크레이트 경계 때문에 공개로 두고 문서 주석에 이 길을 적었다 | runtime `a_recorded_proposal_carries_the_outcome_and_its_warnings`(경고가 행에 실려 `--force` 없이 거부, 경고 없으면 적용) |
| 사소 4: `rollback` 의 비교 「전」을 잠금 밖에서 읽음 | `Written` 에 잠금 안에서 다시 읽은 `before: Settings` 를 더했다(데스크톱·`dictation/` 은 이 구조체를 리터럴로 만들지 않는다). `rollback`·`apply_proposal` 둘 다 이것과 견준다(`apply` 의 닫힘 밖 변수도 걷음) | 없음 — 미리보기와 쓰기 사이에 다른 쓰기를 끼울 고리가 없어 경합을 시험으로 재현하지 못했다. 기존 `rollback_takes_only_agent_apply_records` 가 버전 기록(출처 `rollback`)을 계속 본다 |
| 사소 5: 예시 같은 것 판정이 `scope` 를 안 봄 | 범위까지 비교하고, 다르면 기존 「같은 `id` 가 다른 내용으로 있음」 오류(설계 「변경안·제안의 규칙」 첫 줄의 의미 오류와 같은 길). 건너뛰면 준 범위가 조용히 버려지므로 오류를 골랐다. 범위 없음과 빈 범위는 같다. playground.md 에 「입력·출력·범위 중 하나라도 다름」 | core `an_example_with_the_same_id_but_another_scope_is_a_clash` |
| 사소 6: `rules.append` 이미 있음이 부분 문자열 | 덩어리의 줄들이 연속한 줄로 있는지(줄 끝 공백 무시). playground.md 문법 블록 주석 | core `rules_append_matches_whole_lines`(`- a` 대 `- ab`, 줄을 걸치는 덩어리, 줄 끝 공백) |
| 사소 7: 문서 | 계획 「C 가 쓸 모양」의 없는 이름 → `Patch::from_value`, `record_proposal` 더함. playground.md 「저장소 변경」 평가 항목 결과 줄 → 「`trace_id` 가 `null` 이고 `eval_item` 이 붙는다」 | - |

구분력(프로덕션 코드를 되돌려 `--no-fail-fast`, 매번 `git checkout -- <파일>` 로 복구, 끝에 `git status --short` 비어 있음):

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| 바뀌는 몫 비교 끔 | runtime `apply_refuses_when_its_parts_differ_from_the_proposal` |
| `write_agent_apply` 사용자 층 검사 끔 | runtime `agent_apply_writes_only_the_user_layer` |
| `record_proposal` 이 미리보기를 싣지 않음 | runtime `a_recorded_proposal_carries_the_outcome_and_its_warnings` |
| `propose` 가 기기 ID·쓰기 연결을 예전처럼 회귀 확인 뒤에 | CLI `propose_checks_the_device_id_and_a_writable_history_before_any_call`(호출 수 단언) |
| `open_for_playground` 읽기 전용 검사 끔 | 같은 CLI 시험(DB 0444 단계) |
| 예시 범위 비교 끔 | core `an_example_with_the_same_id_but_another_scope_is_a_clash` |
| `rules.append` 를 부분 문자열로 | core `rules_append_matches_whole_lines` |

사소 4 는 시험이 없어 실증하지 못했다(위 표).

검증: `cargo fmt --all --check` 종료 0, `cargo clippy --workspace --all-targets -- -D warnings` 종료 0, `cargo test --workspace --no-fail-fast -- --skip paste::macos` 종료 0 — `test result` 줄 66개 합계 통과 1452·실패 0·무시 55(리뷰 때 1446 + 새 시험 6).

dev 평가: 여전히 필요 없다. 바꾼 것은 제안 적용의 거부 조건, 변경안 판정(예시 범위·`rules.append`), CLI 의 확인 순서뿐이고 기본 설정과 정리 결과는 그대로다.

## 병합 판정 (코디네이터)

- 리뷰어(Claude Opus) 판정 「고친 뒤 병합」, 막힘 없음, 중요 1(제안 때 건너뛴 항목을 사람이 지운 뒤 `apply` 가 제안의 부분 밖에서 다시 씀)·사소 6. 리뷰어가 다시 돌린 검증: fmt·clippy·build 깨끗, 전체 시험 통과 1446·실패 0·무시 55, 독립 되돌림 7건 모두 시험이 실패했다.
- 발견 7건을 모두 반영했다(위 「리뷰 반영」). 반영은 앞 구현자를 놓아준 뒤 새 워커가 했다. 반영 뒤 통과 1452. 사소 4(`rollback` 비교 「전」을 잠금 안에서)는 고쳤지만 경합을 끼울 고리가 없어 구분력 있는 시험이 없다.
- 「설계와 다르게 한 것」(`apply`·`rollback` 이 프롬프트 버전을 앱보다 먼저 남겨 출처가 `agent_apply`·`rollback`)은 리뷰어가 D-17·D-27 과 맞는다고 봤다.
- 병합 전 음성 트랙 몫 파일 변경 0개를 확인했다.
