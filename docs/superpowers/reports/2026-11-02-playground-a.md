# 플레이그라운드 A(읽기·실험) 판단 기록

- 트랙: 무음 트랙 순서 4([D-53](../../adr/d-53-two-track-roadmap.md)), [D-56](../../adr/d-56-playground-scope.md)의 작업 A. 브랜치 `jang2162/silent-playground-a`.
- 계획: [2026-11-02-playground-a](../plans/2026-11-02-playground-a.md). 설계 원본: [playground](../../guides/design/playground.md).

## 만든 것

| 자리 | 내용 |
| --- | --- |
| core `playground`(새) | 서비스 뼈대. `prompt_view`(조립된 system과 층·출처), `select_traces`·`TraceQuery`(`traces list` 거르기와 `compare --traces` 문법, `tone_changed`·`fell_back`·`parse_since`를 CLI에서 옮김), `Variant`(설정에 얹기·검증), `plan_experiment` → `Experiment::run`(예상 호출 수, 100회 확인, 체인 만들기, 앱과 같은 정리 경로, `RunSink`에 JSONL 남기기), 결과 모양(`RunReport`·`RunResult`·`Replayed`·`Original`), trait `LlmChains`·`VariantChains`·`RunSink` |
| core `trace.rs` | `Trace::run_llm` 본문을 crate 안 `clean_text`로 꺼냄(시그니처 그대로). 다시 돌리기가 같은 출력 검사·말투 비교·매개변수 기록을 쓴다 |
| config | `read_yaml_typed`(변형 파일을 설정 YAML과 같은 위치 붙은 진단으로 타입까지 읽기, 모르는 키는 오류) |
| runtime `playground`(새) | `AssemblyChains`(변형 설정마다 앱과 같은 `Assembly`, 키 문제는 경고), `RunFiles`(`playground/runs/<실행 ULID>-<종류>.jsonl`, unix 0700/0600, 덮지 않음) |
| CLI | `talkloft prompt show [--profile] [--layers]`, `talkloft replay <id...> [--llm] [--model] [--style] [--rules-file] [--instructions] [--from] [--yes]`, `talkloft compare --traces <query> --variant <yaml>... [--from] [--yes]`. 모두 `--data-dir`(로그도 따름)·`--json`. `traces list`가 core 거르기를 부름 |
| 문서 | playground.md(「전체 구조」 경계, 「CLI」의 `prompt show`·`replay`·`compare` 규칙, 「안전장치」 호출 수 정의, 「저장소 변경」의 runs 파일, 「로드맵」 A·B·C·음성 트랙), config.md 「CLI가 설정을 읽는 자리」 두 줄, workspace.md `cli --> store` 문단 |

## 브리프·설계에 없던 판단

계획 「설계의 빈 곳과 정한 것」 표대로 했고, 정한 것은 playground.md에 옮겼다. 요약:

- 경계: core 서비스가 계획·실행·결과 모양을 갖고, 네트워크(체인)와 파일(결과)은 trait으로 받는다. 기록 DB는 `ReadOnlyStore`로만 받아 쓰기 길이 타입에 없다. CLI는 `Runtime::start`를 쓰지 않는다(기록 DB를 만들고 판을 올리기 때문).
- `--from` 기본 `llm`(치환 후 텍스트에서). `replace`는 STT 원문에 변형 사전 치환. 전사가 이어지지 않은 트레이스(치환 후 텍스트 없음)는 둘 다 `skipped`(`no_input`).
- 재구성: 기록 당시 설정이 아니라 지금 설정 + 변형. 프로필은 지금 설정에서 찾고, 지운 프로필은 프로필 없음 + `profile_missing`.
- 변형 YAML 키: `name`·`llm`·`model`(`llm` 한 칸일 때만)·`style`·`rules`(바꿈)·`rules_add`(덧붙임)·`instructions`. 모르는 키는 오류, 빈 파일은 지금 설정. `compare`가 지금 설정을 저절로 넣지 않는다 — 빈 변형 파일 하나로 넣는다(호출 수가 사람이 준 변형 수와 맞게).
- 예상 호출 수 = LLM 단계까지 가는 실행 수(`estimated_calls`). 100회 기준은 이것이고, 폴백 끝까지의 합 `max_calls`를 함께 보인다. 확인 검사는 core 실행 안에 하나만 둔다(CLI는 오류 문구만 바꾼다) — 껍데기마다 두면 빠뜨린 껍데기가 확인 없이 돈다.
- 설정 DB가 없으면 `prompt show`·`replay`·`compare` 모두 오류(`eval`처럼 OS 기본값으로 돌지 않는다).
- 로그: 실행 ID·발화 ID·변형 번호·결과 종류·수만. 변형 이름도 사람이 쓴 것이라 싣지 않는다.

## 설계와 다르게 한 것

없다. 설계 표의 `replay`·`compare` 줄에 `[--yes]`·`--from`을 적어 넣은 것은 「안전장치」에 이미 있던 것을 표에 맞춘 것이다. 「로드맵」의 3단계 줄에서 `prompt show`·`replay`를 빼고 8단계 줄을 D-56의 A·B·C로 바꿨다(브리프 할 일 6).

## 검증

- `cargo test --workspace --no-fail-fast -- --skip paste::macos`: 종료 코드 0. `test result` 줄 65개 합계 통과 1418, 실패 0, 무시 55. 다른 방법으로 센 `... ok` 줄은 1417이다 — 엔진 시험 하나(`killing_a_hung_worker_returns_promptly`)의 출력이 같은 줄에 끼어 `ok`가 다음 줄로 밀렸다(로그를 열어 확인).
- 새 시험: core `playground::tests` 20개(그중 `since_units`·`fallback_detection`·`tone_change_counts_endings_within_the_same_level` 3개는 `apps/cli/src/traces.rs`에서 옮긴 것), runtime `playground::tests` 1개, CLI `tests/playground.rs` 6개. `main.rs`의 `models_subcommands_parse`에 새 명령 넷을 더했다.
- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음. UI는 고치지 않았다.

## 구분력 (프로덕션 코드를 되돌려 `--no-fail-fast`로 돌림, 매번 `git checkout`으로 복구 뒤 `git status` 깨끗)

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| 확인 기준 `>` → `>=` | core `exactly_the_limit_runs_without_confirmation`, CLI `more_than_100_calls_need_yes` |
| 확인 검사 없앰(`if false && …`) | core `more_than_the_limit_needs_confirmation_and_calls_nothing_without_it`, CLI `more_than_100_calls_need_yes` |
| CLI가 실행 뒤 기록 DB에 쓰기(`Store::open` + `register_device`) | CLI `replay_calls_the_llm_and_writes_only_the_runs_file`(DB 바이트 비교) |
| 오류 경로 전에 JSON을 먼저 씀 | CLI `failures_leave_stdout_empty`(성공 경로 시험 넷도 함께 실패) |
| 사용자 공통 지침을 기본 템플릿 앞에 붙이게(prompt.rs) | core `variant_user_layers_only_append_after_the_base_rules` |
| 결과 로그에 LLM 입력을 실음 | CLI `logs_carry_ids_and_counts_but_no_content`(카나리아) |
| `--from llm`이 STT 원문에서 시작 | core `from_llm_starts_at_…`, `a_failing_chain_ends_in_raw_like_the_app`, `estimate_counts_only_runs_that_reach_the_llm` |
| 예상 호출 수가 건너뛰기를 무시 | core `estimate_counts_only_runs_that_reach_the_llm` |
| 결과 파일 0600 지정 없앰 | runtime `run_files_are_private_and_never_overwritten`, CLI `replay_calls_the_llm_and_writes_only_the_runs_file` |

core의 `replay_does_not_touch_the_history_db`는 되돌려 볼 자리가 없다 — 서비스가 `ReadOnlyStore`만 받아 쓰는 코드를 넣으면 컴파일이 안 된다. 쓰기는 CLI 쪽 되돌림(위 셋째 줄)으로 잡히는 것을 확인했다.

## dev 평가가 필요 없는 근거

기본 설정(내장 기본값·기본 YAML)과 정리 결과를 바꾸지 않았다. `Trace::run_llm`은 같은 순서로 같은 함수를 부르도록 본문만 옮겼고(로그 필드 `utterance`의 값도 같은 ULID 문자열), 기존 trace·cleaner·pipeline 카나리아 시험이 그대로 통과한다. 새 명령은 기록 DB·설정 DB에 쓰지 않는다.

## 남은 것

- B에 넘길 것: `prompt propose`의 회귀 확인은 `plan_experiment`(최근 K개 × 변경 전·후 두 변형)를 쓴다. 변경안(`patch.yaml`)을 설정에 얹는 함수는 `Variant::apply`와 같은 자리에 더한다. 예시·사전 추가는 지금 `Variant`에 자리가 없다(사용자 예시·사전 변형은 B의 patch가 맡는다).
- C에 넘길 것: MCP 도구는 같은 서비스 함수를 부른다. `talkloft-mcp`는 core만 의존하므로 재료(`AssemblyChains`·`RunFiles`·열린 DB)는 CLI가 runtime으로 만들어 넘긴다(`mcp --> runtime` 간선을 만들지 않는다). 호출 수 확인은 도구 인자로 `Experiment::run`의 `confirmed`를 채운다. `traces show`·`diff`의 조립은 아직 `apps/cli/src/traces.rs`에 있다 — `get_trace`·`diff_trace`를 만들 때 서비스로 옮긴다.
- 음성 트랙에 넘길 것: 최근 오디오 보관과 `replay --from stt`(D-56). 선택 텍스트(명령 방식, D-20)가 들어오면 다시 돌리기도 `mode: command` 트레이스에 프로필 `command_chain`을 써야 한다 — 지금은 앱처럼 `chain`만 쓴다. 앱의 `profile_defaults`·`prompt_source`(`dictation/`)와 core의 `no_profile`이 같은 일을 따로 한다 — `dictation/`을 만질 수 있을 때 core 것을 부르게 한다.
- 변형마다 `Assembly`를 만들어 체인에 든 모든 제공자(프로필의 `command_chain` 포함)의 키를 읽는다(`talkloft eval`과 같다). 쓰지 않을 제공자의 키를 macOS 키체인이 물을 수 있다.
- `playground/runs/`는 지우지 않는다(사람 몫). 쌓이는 것을 정리하는 명령은 없다.
- 결과는 실행이 모두 끝난 뒤 한 번에 남는다. 중간에 끊으면(Ctrl-C) 이미 쓴 호출의 결과가 남지 않는다. B의 `propose` 회귀 확인처럼 긴 실행이 늘면 결과를 줄 단위로 덧붙여 쓰는 `RunSink`를 검토한다(리뷰 사소 4).
- 다시 돌린 결과(`Replayed`)에 few-shot ID가 없다. 지금은 예시가 system 안에 있어 `prompt_version_id`로 갈음되지만, 7단계 수정 로그 few-shot이 메시지로 가면 트레이스의 `fewshot_ids`처럼 결과에도 실어야 한다(리뷰 사소 5, D-29).

## 리뷰 반영

리뷰 판정은 「고친 뒤 병합」(막힘 없음, 중요 1, 사소 6)이었다. 코디네이터 판정대로 처리했다.

| 발견 | 처리 |
| --- | --- |
| 중요 1: 인자 없는 `prompt show`가 꺼진 `default` 프로필을 앱이 쓰는 프로필로 보임 | 고침. `prompt_view`가 앱과 같은 `ProfileMatcher::new(…).choose(None, None, None)`을 부른다(판정 복제 없음). `--profile`로 고른 꺼진 프로필은 그대로 보인다. 시험: `prompt_view_picks_the_profile_the_app_would_use_and_lists_layers_in_order`에 꺼진 기본 프로필 → 프로필 없음(`minimal`) 단언. 사람용 문구 「맞는 앱이 없고 기본 프로필이 없거나 꺼졌을 때」. playground.md 「CLI」 문장 고침 |
| 사소 2: `replay`·`compare`의 기록 DB 오류가 없는 `--db`를 안내 | 고침. `traces::open`이 안내할 플래그(`DbHint::DbFile`·`DataDir`)를 받는다. 시험: `failures_leave_stdout_empty`에 설정 DB만 있는 폴더 → `--data-dir` 안내, `--db` 없음 |
| 사소 3: 변형 YAML의 모르는 키·타입 오류에 위치가 없음 | 고침(비용이 작았다). config에 `read_yaml_typed`를 더해 몫 파일과 같은 `decode`(위치 붙은 진단)를 쓰고, 모르는 키는 경고가 아니라 오류로 올린다. 오류는 `파일:줄:열: error: 키 경로: 문구`다. `parse_yaml_value`는 걷었다. 시험: config `typed_yaml_errors_carry_locations_and_unknown_keys_are_errors`, CLI `bad.yaml:1:` 단언. 계획 작업 순서 3행과 playground.md 변형 규칙을 맞춤 |
| 사소 4: 중단하면 이미 쓴 호출의 결과가 남지 않음 | 이월. 「남은 것」에 한 줄 |
| 사소 5: 다시 돌린 결과에 few-shot ID 없음 | 이월. 「남은 것」에 한 줄 |
| 사소 6: 지금과 다른 문서 | mvp.md 「단계별 로드맵」 3단계 줄의 `replay`를 8단계 A에서 만든다(D-56)로, 계획의 없는 함수 `playground::open` 문장을 실제 구조(CLI가 `read_for_cli`·`Store::open_read_only`로 열고 `AssemblyChains`·`RunFiles`만 runtime 것)로 고침. selection-context.md는 음성 트랙 몫이라 고치지 않음(「남은 것」 음성 트랙 줄) |
| 사소 7: `profile=` 빈 값의 오류 문구 | 고침. `since=`·`profile=`·`limit=`에 값이 없으면 「`<키>=` 에 값이 없다」. 시험: `query_takes_ids_or_filters_but_not_both`에 세 키의 문구 단언 |

구분력(되돌린 뒤 `--no-fail-fast`, 매번 복구):

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| `default`를 `enabled`를 보지 않고 고름(옛 판정) | core `prompt_view_picks_the_profile_the_app_would_use_and_lists_layers_in_order` |
| `replay`가 `DbHint::DbFile`로 안내 | CLI `failures_leave_stdout_empty` |
| CLI가 변형을 위치 없는 `Variant::from_value` 오류로 읽음 | CLI `failures_leave_stdout_empty` |
| `read_yaml_typed`가 모르는 키를 오류로 올리지 않음 | config `typed_yaml_errors_carry_locations_and_unknown_keys_are_errors` |
| 빈 값 갈래를 뺌 | core `query_takes_ids_or_filters_but_not_both` |

반영 뒤 검증: `cargo fmt --all --check` 종료 0, `cargo clippy --workspace --all-targets -- -D warnings` 종료 0, `cargo test --workspace --no-fail-fast -- --skip paste::macos` 종료 0 — `test result` 줄 65개 합계 통과 1419, 실패 0, 무시 55(새 시험 1개는 config, 나머지는 기존 시험에 단언을 더함). `... ok` 줄로 세면 1418이고, 1건 차이는 앞과 같은 엔진 시험(`killing_a_hung_worker_returns_promptly`)의 출력이 끼어든 줄이다.

## 음성 확인 묶음·앱 화면 확인

없다. 실제 앱을 띄우지 않았고 실제 데이터 폴더·실제 LLM API를 쓰지 않았다(가짜 제공자·wiremock).

## 지침 보고

- 무엇이 빠졌나: 기록 DB·설정 DB가 「그대로인지」 파일 바이트로 비교하는 시험은 빈 `-wal`을 빼야 한다. 읽기 전용 연결로 WAL DB를 열어도 SQLite가 빈 `-wal`·`-shm`을 만들어, 쓴 것이 없어도 파일 목록이 달라 실패한다(이번에 한 번 걸렸다).
- 어느 문서 어느 절: `docs/guides/implementation-guide.md` 「구현 중 확인할 것」 표.
- 넣을 문장(새 줄): 「| 다시 돌리기·읽기 명령이 기록 DB·설정 DB에 쓰지 않는지 | 파일 바이트로 비교하되 빈 `-wal`·`-shm`은 뺀다. 읽기 전용 연결로 WAL DB를 열어도 SQLite가 빈 `-wal`·`-shm`을 만든다. 쓴 것이 있으면 `-wal`이 비지 않는다(`apps/cli/tests/playground.rs`의 `db_bytes`) | [storage](design/storage.md) |」

## 병합 판정 (코디네이터)

- 리뷰어(Claude Opus) 판정 「고친 뒤 병합」, 막힘 없음, 중요 1(꺼진 기본 프로필을 `prompt show`가 앱이 쓰는 프로필로 보임)·사소 6. 리뷰어가 다시 돌린 검증: fmt·clippy·`build --locked` 깨끗, 전체 시험 통과 1418·실패 0·무시 55, 독립 되돌림 9건 모두 시험이 실패했다. 리뷰 중 Orca 앱이 업데이트로 다시 시작됐지만 리뷰어 터미널과 dispatch는 그대로 이어졌다.
- 중요 1과 사소 2·3·6·7은 반영했고(위 「리뷰 반영」), 사소 4·5는 「남은 것」으로 이월했다. 사소 4(긴 실행의 결과 유실)는 B 브리프에 넣는다. 반영 뒤 통과 1419.
- 병합 전 음성 트랙 몫 파일 변경 0개를 확인했다. core에 더한 의존은 `ulid`뿐이다(규칙 1).
- 음성 트랙에 넘기는 것은 위 「남은 것」 셋째 줄(최근 오디오 보관·`replay --from stt`, 명령 방식 트레이스의 `command_chain`, `dictation/`의 프로필 기본값 중복)이다.
