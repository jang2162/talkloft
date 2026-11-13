# 무음 트랙 순서 2(이월 정리) 판단 기록

- 날: 2026-11-02
- 대상: 브랜치 `jang2162/silent-carryover`(기준 main `cb0a6f3`)
- 관련: [D-53](../../adr/d-53-two-track-roadmap.md) 무음 순서 2, [프로필 편집 판단 기록](2026-11-01-profile-editor.md) 「병합 판정 (코디네이터)」·「D-47 dev 평가」·「실제 앱 확인 (2026-11-02)」, [D-54](../../adr/d-54-llm-warm-up-at-recording-start.md)

## 만든 것

| # | 묶음 | 자리 | 내용 |
| --- | --- | --- | --- |
| 1 | 첫 실행 안내 7단계 `enabled` | 앱 `onboarding/picks.rs`, `settings_screen/profiles.rs` | 켜기는 `enabled` 키를 지우고(`Change::RemoveProfileKey`), 끄기만 `false` 를 쓴다. 지금 값과 같으면 쓰지 않는 규칙은 그대로. 설정 화면 「프로필」의 켜기 칸도 같게 바꿨다(아래 「브리프에 없던 판단」) |
| 2a | 같은 창 제목 정규식 | 앱 `settings_screen/profiles.rs` | 같은 문자열이 이미 있으면 「이미 있는 정규식이다」로 거부하고 칸 옆에 알린다(UI 는 이미 거부 결과를 칸 옆에 보인다). 대소문자가 다르면 다른 정규식이다 |
| 2b | 번들 ID 대소문자 | `talkloft-config` `Change::AddProfileListItem` | 경로가 `match.macos_bundle` 이면 대소문자를 가리지 않고 「이미 있음」을 본다. 다른 목록(창 제목 정규식)은 같은 문자열만 |
| 2c | `model_path: null` | `Settings::profile_model_quant` | `contains_key` 대신 값이 `null` 이 아닐 때만 파일 제공자로 본다 |
| 3 | 평가의 시도 사유 | `talkloft-core` `ProviderError::detail`, `talkloft-eval` `AttemptRun.detail` | 실패한 시도마다 오류 설명(메타데이터뿐)을 `items.jsonl` 에 남긴다. 옛 기록은 그대로 읽힌다(`serde(default)`, 없으면 쓰지 않음) |
| 4 | `paste::macos` 시험 | `crates/platform/src/paste/macos.rs` `#[cfg(test)]` | 실제 AppKit 페이스트보드를 쓰는 두 시험을 시험 전용 잠금으로 차례로 돌리고, 정산 대기 한도를 5초에서 30초로 늘렸다. 프로덕션 코드는 그대로 |
| 5 | LLM 준비 운전 | core `LlmProvider::warm_up`(기본 no-op), `OpenAiCompatibleLlm::warm_up`, runtime `Assembly::warm_up_target`·`warm_llm`·`WARM_UP_LIMIT` | D-54. 녹음 시작에 거는 호출은 하지 않았다(음성 트랙 몫, 아래 「음성 확인 묶음」) |
| 문서 | | | [onboarding](../../guides/design/onboarding.md) 「프로필」, [config](../../guides/design/config.md) 「설정 화면: 프로필」, [evaluation](../../guides/design/evaluation.md) 지표 표·`items.jsonl`, [providers](../../guides/design/providers.md) 「LLM 제공자」·「준비 운전 (D-54)」, [D-54](../../adr/d-54-llm-warm-up-at-recording-start.md), 결정 로그 표·머리말, D-08 상태 줄, 구현 안내 머리말(결정 53개)·규칙 11 |

커밋: `40f658b`(1·2), `75b8456`(3), `280a253`(4), `bfe8731`·`5fe6f16`(5 코드·시험 보강), `115bbc3`(D-54 문서), `37fbdd7`(바인딩 주석 재생성).

## 진단

### 3. `fix-003` 의 `invalid_output` 이 「출력 검사에 걸린 발화」에 없던 까닭 — 집계 구멍이 아니다

- 관찰: `profiles-dev-rt` 실행 폴더(검증 워커의 임시 폴더 `…/T/opencode/eval-results-cmp/profiles-dev-rt/items.jsonl`)의 `fix-003` 은 `run.llm.outcome: raw`, `reason: fallback_timeout`, 시도 `anthropic-fast` `invalid_output` 1787 ms → `lm-gemma4e4b` `timeout` 1400 ms, `guard: []` 이다. 같은 시각의 CLI 로그(`~/Library/Application Support/talkloft/data/logs/cli-20261101.log`, `2026-10-31T22:19:11.817786Z provider attempt failed provider=anthropic-fast error=invalid_output elapsed_ms=1787`, `audio_ms=16440` 으로 같은 발화)도 분류만 남겼다.
- 원인: `guard` 는 `Trace::run_llm` 이 체인의 검사 닫힘(`run_guarded` 의 `check`)이 불릴 때만 채운다. 그 닫힘은 제공자가 응답을 돌려준 뒤에만 불린다. `invalid_output` 은 두 곳에서 난다: ① 출력 검사(`output check: …`, 그 응답의 보고서가 `guard` 에 있다), ② 제공자가 검사 전에 낸 것 — `crates/llm` 의 `empty response`·`truncated`(`max_tokens`·`length`)·`refused`·`content filtered`·`abnormal stop`·`malformed response`·`response too large`, 그리고 체인의 빈 응답 검사. `guard` 가 비었으니 `fix-003` 의 Anthropic 시도는 ② 다. 어느 사유였는지는 기록에 없어 알 수 없다(로그·`items.jsonl` 모두 분류만 남겼다).
- 판정: 「출력 검사에 걸린 발화」(검사에 걸린 응답이 있었던 발화 / 응답이 검사까지 간 발화)는 정의대로 셌다. ② 는 응답이 검사까지 가지 않았으므로 분자·분모 어디에도 들지 않는 게 맞다. 고칠 것은 ② 를 알아볼 길이 없던 것이라, 시도에 `detail` 을 남기고 evaluation.md 의 지표 정의와 `items.jsonl` 설명, `Aggregate::guard_flagged` 주석에 범위를 적었다. 이미 커밋된 `eval/reports/` 는 고치지 않았다.

### 4. `paste::macos` 두 시험이 가끔 실패한 까닭

- 실패한 둘은 `restoring_does_not_wait_on_the_ownership_callback`, `a_copy_made_while_sending_enter_is_not_overwritten` 이다(미리보기 A 판단 기록의 재리뷰 F5: 전체 실행 1회에서 둘 다 실패, 다시 돌리면 통과. 실패 출력은 남지 않았다).
- 이 둘은 **시스템 공유(일반) 페이스트보드를 쓰지 않는다.** 둘 다 `NSPasteboard::pasteboardWithUniqueName()` 으로 만든 개인 페이스트보드에 약속을 걸고 정산한다. 그래서 「사용자 클립보드·다른 앱과 엇갈림」은 원인이 아니다. 이 프로세스에서 실제 AppKit 페이스트보드를 만지는 시험은 이 둘뿐이다(`paste/mod.rs` 시험은 가짜 거래).
- 둘이 함께 쓰는 것은 ① 서로 — libtest 가 두 시험을 두 스레드에서 동시에 돌리고, 둘 다 메인이 아닌 스레드에서 `NSPasteboard`(스레드 안전이 문서화되지 않았다)와 소유자 콜백(`pasteboardChangedOwner:`)을 쓴다 ② 시스템 페이스트보드 서버(pboard) — 개인 페이스트보드도 모든 호출(`declareTypes`·`changeCount`·`clearContents`·`writeObjects`·`stringForType`·`releaseGlobally`)이 그 서버를 거친다. 둘이 한 실행에서 같이 실패했다는 것은 공통 원인(동시 실행 또는 서버 지연)을 가리킨다. 정산 스레드를 5초만 기다리므로 바쁜 기계(전체 시험 실행 중)에서 서버 왕복이 늦어지면 멈춤으로 판정된다. 실패 출력이 없어 둘 중 어느 쪽인지는 가르지 못했다.
- 고친 것: 두 시험을 시험 전용 `static PASTEBOARD: Mutex<()>` 로 차례로 돌린다(앞 시험이 패닉해 독이 든 잠금도 넘겨준다). 대기 한도를 30초로 늘렸다 — 이 시험이 잡는 회귀는 2026-10-18 의 영영 멈춤(자기 대기)이라 한도가 길어도 잡힌다. 돌리지 않았다(브리프). `cargo test -p talkloft-platform --no-run` 과 clippy 는 통과했고, `--list` 로 네 시험이 그대로 잡히는 것을 봤다.

## 브리프에 없던 판단

- **설정 화면 「프로필」의 켜기 칸도 켤 때 키를 지운다.** 7단계와 설정 화면의 켜기는 같은 바꿀 것이라고 코드 주석·D-49 가 말하고, 같은 화면의 정리 방식 「설정 화면의 방식 따름」도 `llm.enabled` 를 지운다. 둘이 다르면 같은 프로필을 어디서 켰는지에 따라 저장값이 갈린다. D-49 표의 「쓰는 키 `enabled`」는 그대로 맞다(그 키를 지운다). 결정의 뜻을 바꾸지 않아 새 결정은 쓰지 않았고 config.md 에 한 줄로 적었다.
- **`enabled: true` 를 적어 둔 프로필도 껐다 켜면 키가 없어진다**(기본 YAML 의 `ai_coding`). 읽는 값은 같은 켜짐이다. 지금 값과 같은 켜기는 여전히 쓰지 않으므로 처음부터 켜져 있는 프로필의 키는 건드리지 않는다.
- **번들 ID 의 대소문자 무시는 경로로 가른다**(`match.macos_bundle`). `Change` 의 모양을 바꾸지 않아 바인딩·호출자가 그대로다. 빼기(`RemoveProfileListItem`)는 같은 문자열만 뺀다 — 화면은 저장된 값 그대로를 넘기고, 대소문자만 다른 둘이 이미 있으면 하나씩 뺄 수 있어야 한다.
- **3번은 시도에 `detail` 을 더했다.** 브리프는 구멍이 아니면 이름·문서를 고치라고 했다. 문서만 고치면 다음 실행에서도 ② 의 사유를 알 수 없어, 메타데이터뿐인 오류 설명(D-24: 고정 문자열·HTTP 상태·수치)을 남겼다. `items.jsonl` 형식에 칸 하나가 더해졌고 옛 기록은 그대로 읽힌다. 그래서 `rejected_llm_output_is_recorded_and_falls_back` 의 옛 기록 비교에 `detail` 을 더하는 도우미(`with_attempt_detail`)를 두었다.
- **준비 운전의 겹침 방지는 구성(`Assembly`) 안에서 센다.** 설정을 바꿔 구성을 새로 만들면 새 구성은 따로 세므로, 준비 운전 중에 설정을 바꾸면 한 번 더 갈 수 있다. 드문 경우이고 서버는 같은 모델을 한 번만 올린다.
- **준비 운전은 tokio 런타임 밖에서 부르면 띄우지 않는다**(`Handle::try_current`, `debug` 한 줄). 패닉 대신이다. runtime 크레이트에 `tokio`(`rt`·`time`)를 일반 의존으로 더했다 — core 가 이미 같은 기능으로 쓰는 크레이트라 새 크레이트는 없다.
- **준비 운전 요청에 `temperature`·`reasoning_effort` 를 싣지 않았다.** 모델을 올리는 데 쓰이지 않고, 한 토큰이라 추론 설정이 지연에 영향이 없다. 키가 있으면 `Authorization` 을 싣게 구현했지만(일반 제공자로서 맞게) runtime 은 키 없는 제공자에만 부른다.
- **dev 평가는 하지 않았다**(D-53 「무음 트랙도 dev 평가 규칙 그대로」의 예외). 기본 설정(내장 기본값·기본 YAML)을 바꾸지 않았고, 정리·프롬프트·출력 검사 코드도 바뀌지 않았다. 준비 운전은 아직 받아쓰기 흐름에 걸리지 않았고 `talkloft eval` 은 부르지 않는다. 평가 기록에 `detail` 칸만 더해졌다.

## 원본과 다르게 한 것

- **4번의 원본 설명(「시스템 공유 페이스트보드를 여러 시험이 함께 써서 엇갈린다」)과 진단이 다르다.** 위 「진단」대로 두 시험은 개인 페이스트보드를 쓴다. 그래서 브리프의 예시 해법 둘 중 「이름 붙인 개인 페이스트보드」는 이미 되어 있었고, 「시험끼리 잠금으로 직렬화」에 대기 한도 늘리기를 더했다.

## 검증

- `cargo fmt --all --check` 통과. `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음(종료 코드 0). `scripts/check-forbidden-deps.sh` 통과.
- `cargo test --workspace --no-fail-fast -- --skip paste::macos`: 시험 바이너리 63개에서 통과 1316, 실패 0, 무시 55. 새 Rust 시험은 9개다(config 1, eval 1, llm 3, runtime 4). 기존 시험 셋을 보강했다(7단계, 화면 칸별 쓰기, 앱·창 제목 더하기). `paste::macos` 네 시험은 빠졌다.
- `cargo test -p talkloft-platform --no-run` 통과(4번 시험 컴파일).
- UI(`apps/desktop/ui`): `pnpm test` 86개 통과, `pnpm typecheck`·`pnpm lint` 통과. UI 코드는 고치지 않았다. 바인딩은 `cargo run -p talkloft-app --example export_bindings` 로 다시 만들었다(7단계 주석만 바뀜).
- 새 `#[cfg(...)]` 블록은 `paste/macos.rs` 의 시험 안(`static PASTEBOARD`·`SETTLE_WAIT`·`pasteboard_turn`) 뿐이고 그 모듈 전체가 macOS 전용이다. Windows·Linux 판정은 CI 에 맡긴다.

### 구분력

프로덕션 코드를 하나씩 되돌리고 관련 시험을 `--no-fail-fast` 로 돌렸다. 되돌린 뒤마다 `git checkout` 으로 복구하고 `git status` 가 깨끗한지 봤다. 14가지 모두 하나 이상이 실패했다. 처음에 「형식 검사를 빼고 키 없음만 봄」은 실패하지 않았다 — 시험의 `anthropic` 제공자가 모두 키를 가져 키 조건만으로 걸러졌다. 키 없는 `anthropic` 제공자를 맨 앞에 두는 경우를 더해(`5fe6f16`) 실패를 확인했다.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| 7단계 켜기가 `enabled: true` 를 씀 | `step_seven_writes_only_the_enabled_key_and_skips_the_current_value` |
| 화면 켜기가 `enabled: true` 를 씀 | `each_field_writes_one_key_of_one_profile` |
| 같은 창 제목 정규식을 거부하지 않음 | `apps_and_window_titles_are_added_and_removed` |
| 번들 ID 도 대소문자 구분 / 모든 목록을 대소문자 무시 | `bundle_ids_are_the_same_ignoring_case_and_window_titles_are_not`(각각) |
| `profile_model_quant` 가 `contains_key` | `the_quant_for_a_new_profile_provider_ignores_a_file_providers_quant` |
| 시도의 `detail` 을 남기지 않음 | `provider_side_invalid_output_is_told_apart_by_the_attempt_detail`, `rejected_llm_output_is_recorded_and_falls_back` |
| 준비 운전 `max_tokens: 2` | `warm_up_sends_a_fixed_one_token_request_without_a_key` |
| 대상 판정이 키를 보지 않음 | `only_a_keyless_openai_compatible_provider_at_the_front_is_warmed`, `nothing_is_sent_when_there_is_no_target` |
| 대상 판정이 형식을 보지 않음 | `only_a_keyless_…`(보강 뒤) |
| 정리 꺼진 프로필도 대상 | `only_a_keyless_…`, `nothing_is_sent_…` |
| 프로필 체인 대신 기본 체인 | `only_a_keyless_…`, `nothing_is_sent_…` |
| 겹침 방지 없음 | `a_running_warm_up_is_not_sent_twice` |
| 시간 제한이 1000배 | `a_warm_up_past_its_limit_ends_and_frees_the_provider` |

`warm_up_sends_nothing`(Anthropic)과 `warm_up_reports_a_server_error_by_kind` 는 trait 기본 구현과 기존 오류 분류를 다시 보는 시험이라 새 코드를 되돌려 깨지는 자리가 없다. 4번은 시험을 돌리지 않으므로 구분력 대상이 아니다.

띄운 것: 코디네이터 heartbeat 를 보내는 백그라운드 셸 루프 하나 / 끈 것: 그 루프(보고 전에 멈춤). 시험의 가짜 HTTP 서버(wiremock)는 시험 프로세스 안에서 시험과 함께 끝났다.

## 리뷰 반영

리뷰어 판정: 「병합 가능」. 막힘·중요 발견 없음, 사소 6건. 리뷰어가 따로 되돌려 본 구분력 12건이 모두 실패했다. 코디네이터 판정대로 1~5를 고치고 6은 이월했다.

| # | 지적 | 처리 |
| --- | --- | --- |
| 1 | `Settings::set_profile_stt_model` 의 재사용 판정(`serves`)이 `model_path: null` 을 파일 제공자로 봐, 같은 모델의 제공자를 두고 `local-<모델>` 을 새로 만든다 | `is_none_or(Value::is_null)` 로 `profile_model_quant` 와 맞췄다. 시험 `a_provider_with_a_null_model_path_is_reused` |
| 2 | providers.md 「준비 운전 (D-54)」 끝 줄이 이미 붙은 것처럼 읽힌다 | 「아직 붙지 않았다 — 지금은 어디서도 `warm_llm` 을 부르지 않고, 음성 트랙에서 붙인다(D-54 「확인할 것」)」를 더했다 |
| 3 | core `trace.rs` 의 `error_detail` 이 새 `ProviderError::detail` 과 같다 | `e.detail()` 로 바꾸고 함수를 지웠다. 트레이스와 평가가 같은 정의를 쓴다. 동작은 같다(core 트레이스 시험 그대로 통과) |
| 4 | tokio 런타임 밖 호출 시험이 없다 | 일반 `#[test]` `outside_an_async_runtime_nothing_is_spawned`: 대상인 구성에서 `warm_llm(None)` 이 `None` 이고 패닉하지 않는다. 시험 구성 도우미를 주소로 받게 나눴다(`assembly_at`) |
| 5 | `paste::macos` 의 on_main 50 ms 시험도 부하에 민감하다 | 「페이스트보드 확인 대기」 실패 판정에 그 경우를 한 줄 더했다. 코드는 고치지 않았다 |
| 6 | 준비 운전 대상을 「키 없음」만으로 가른다 | 이월. 「남은 것」에 한 줄 |

구분력(되돌린 것 → 실패한 시험, 복구 뒤 `git status` 깨끗):

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| `serves` 를 `get("model_path").is_none()` 로 | `a_provider_with_a_null_model_path_is_reused` |
| `Handle::try_current` 를 `Handle::current()` 로(런타임 밖에서 패닉) | `outside_an_async_runtime_nothing_is_spawned` |

리뷰 반영 뒤 검증: `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음(종료 코드 0). `cargo test --workspace --no-fail-fast -- --skip paste::macos` 는 시험 바이너리 63개에서 통과 1318, 실패 0, 무시 55다(앞 1316 + 새 시험 2개). UI 코드와 바인딩은 바뀌지 않았다. 띄운 것: 없음(heartbeat 는 명령 한 번씩 보냈다) / 끈 것: 없음.

## 남은 것

- 「받기」 진행 문구, 창 제목 정규식 고치기(빼고 다시 더하기), 고른 프로필이 경로에 남지 않음 — 프로필 편집 판단 기록 「남은 것」의 나머지는 이번 묶음 밖이라 그대로다.
- `profiles-dev-rt` 의 `fix-003` 이 ② 중 어느 사유였는지는 기록이 없어 모른다. 다음 평가부터 시도의 `detail` 로 보인다.
- 4번의 원인을 ① 동시 실행과 ② 서버 지연 중 하나로 가르지 못했다(실패 출력이 없다). 고친 뒤에도 실패하면 그 출력(「정산이 … 멈췄다」 패닉인지, 값 비교 실패인지)으로 가른다.
- 준비 운전 대상은 「`api_key` 없음」만으로 자체 서버를 가른다(D-54 대로). 로컬 서버에 형식상 키(LM Studio 인증, 예제의 더미 키)를 적어 둔 사용자는 준비 운전을 받지 않는다. 다시 볼 일이 생기면 `base_url` 이 루프백인지도 함께 보는 안이 있다(리뷰 사소 6, 이월).
- D-53 「두 트랙이 부딪히지 않게」 둘째 항목의 「`paste::macos` 시험은 시스템 공유 페이스트보드를 쓴다」는 위 진단과 다르다(아래 「지침 보고」).

## 음성 확인 묶음

음성 트랙에 넘긴다(D-53). 실제 앱에서 말소리가 필요하거나 받아쓰기 흐름(음성 트랙 파일 몫)을 고쳐야 하는 것이다.

1. **준비 운전을 녹음 시작에 붙이기**(D-54 「확인할 것」 첫째).
    - 자리: `apps/desktop/src-tauri/src/dictation/mod.rs` `Dictation::start`. 녹음이 실제로 시작된 뒤(`let (chain, source) = match started { … }` 의 `Err` 분기 다음, `RecordingSession::start` 와 「dictation started」 로그 근처)에 이번 `profile` 로 부른다. 녹음을 시작하지 못하면(`NotStarted`) 부르지 않는다.
    - 줄 수: 호출 1줄(`self.ports.llm.warm(&assembly, profile);` 꼴)과 포트 메서드 몇 줄. 받아쓰기 시험의 구성(`dictation/tests.rs` `assemble`)은 설정 파일에서 만들어 체인 맨 앞이 실제 `localhost:11434` 일 수 있으므로 `assembly.warm_llm(profile)` 을 `start` 에서 바로 부르지 말고 `LlmSource` 포트에 메서드를 더한다: `ConfiguredLlm` 은 `assembly.warm_llm(profile)` 을 부르고 결과(작업 핸들)를 버린다. 시험의 가짜 `LlmSource` 는 부른 프로필 ID 를 기록한다.
    - 붙일 시험(`dictation/tests.rs`): 녹음이 시작되면 그 프로필로 한 번 부름, 녹음을 시작하지 못하면 부르지 않음, 강제 프로필(전용 단축키)이면 그 프로필로 부름.
2. **실제 앱: 모델이 내려간 로컬 서버로 첫 받아쓰기가 정리되는지**(D-54 「확인할 것」 둘째).
    - 준비: 체인 맨 앞이 `local`(LM Studio, `http://localhost:1234/v1`)인 프로필(설정 화면 「프로필」 정리 방식 「로컬만」). 앱을 `TALKLOFT_LOG=talkloft_runtime=debug` 로 띄운다.
    - 모델을 내린다: `lms unload --all`(또는 LM Studio 의 TTL 이 지나기를 기다린다).
    - 그 프로필로 10초쯤 말하고 키를 뗀다. 기대: 첫 발화부터 정리된 텍스트가 입력되고, 앱 로그에 `llm warm-up finished`(걸린 시간이 수 초), `talkloft traces show` 의 정리 칸이 `local`. 말이 모델 올리는 시간(관찰 8.4초)보다 짧으면 여전히 원문일 수 있다(D-54 「대가」).
    - 반대 확인: 체인 맨 앞이 `anthropic-fast` 인 프로필로 받아쓰면 준비 운전 로그가 없다. 정리 「정리 안 함」 프로필도 없다.

## 앱 화면 확인

소리 없이 화면만 보면 되는 확인이다. 실제 앱을 띄우므로 음성 트랙이 쉬는 때인지 먼저 묻는다(D-53).

- 첫 실행 안내 7단계: 기본 YAML 상태에서 `document` 를 껐다 다시 켠 뒤 `talkloft settings export` 의 `profiles.yaml` 에 `document` 의 `enabled` 키가 없어야 한다(전에는 `enabled: true`). 끈 상태에서는 `enabled: false`.
- 설정 화면 「프로필」: 같은 프로필을 끄고 켜면 위와 같다.
- 설정 화면 「프로필」 대상: 이미 있는 창 제목 정규식을 다시 더하면 칸 옆에 「이미 있는 정규식이다」가 보이고 목록이 늘지 않는다. 대소문자만 다른 정규식은 더해진다.

## 페이스트보드 확인 대기

4번 시험을 고친 뒤 돌려 보지 않았다. 코디네이터가 음성 트랙이 쉴 때 돌린다. 두 시험은 사용자 클립보드를 쓰지 않지만(개인 페이스트보드) 브리프대로 기다린다.

```bash
# 1) 네 시험만 20번. 매번 4개 통과, 실패 0 이 기대값이다.
for i in $(seq 20); do cargo test -q -p talkloft-platform --lib -- paste::macos || break; done
# 2) 부하 아래: 전체 시험(제외 없이) 3번. 매번 실패 0, paste::macos 4개가 통과로 찍힌다.
for i in 1 2 3; do cargo test --workspace --no-fail-fast 2>&1 | grep -E 'paste::macos|test result: FAILED'; done
```

실패하면 출력의 패닉 메시지로 가른다: 「정산이 소유권 콜백을 기다리며 멈췄다」·「정산이 끝나지 않았다」면 30초 안에 정산이 끝나지 않은 것(서버 지연이 아니라 진짜 멈춤일 수 있다), `assert_eq` 실패(`KeptNewerCopy`·다른 문자열)면 `changeCount` 가 바뀐 것이다. 페이스트보드를 쓰지 않는 `a_task_the_main_thread_started_but_did_not_finish_is_reported_still_running` 이 「시작했으면 돌고 있다고 알린다」로 실패하면 이번 수정과 무관한 부하 문제다: 가짜 메인 스레드(`SpawningMainThread`)가 새 스레드를 50 ms 안에 띄우지 못해 `on_main` 이 작업을 되가져가 `Abandoned` 를 낸 것이다(이번에 고치지 않았다).

**결과 (2026-11-03).** 검증 워커가 main `ed89a1b` 의 워크트리(`verify-paste`)에서 위 두 명령을 그대로 돌렸다. 실패가 없어 [D-58](../../adr/d-58-paste-macos-tests-run-with-the-rest.md)로 「빼고 돈다」 규칙을 걷었다.

- ① 네 시험만 20번(13:27:15~13:27:20): 20회 모두 `4 passed; 0 failed`(158 filtered out), 회마다 0.05~0.06초. 시험 바이너리는 앞서 `--no-run` 으로 빌드해 두었다.
- ② 전체 시험 제외 없이 3번(13:29:25~13:31:31, 회마다 27~56초): 3회 모두 종료 코드 0, `test result:` 줄 66개 합계 통과 1518·실패 0·무시 55. 네 `paste::macos` 시험이 3회 모두 `ok` 로 찍혔다. `... ok` 줄로 세면 1517 인데, 앞 기록들과 같은 엔진 시험(`killing_a_hung_worker_returns_promptly`)의 출력이 같은 줄에 끼어든 것이다(로그를 열어 확인).
- 실패 출력: 없음(`FAILED`·`panicked at` 0줄). 그래서 진단 4번의 두 원인(① 동시 실행 ② 서버 지연)은 가를 재료가 없었다 — 부하 아래에서도 둘 다 드러나지 않았다.
- 부하: 15코어 기계에서 1분 부하 평균이 ① 동안 26~28, ② 동안 27~90(1회차 시작 90.36). 같은 시간에 `feat-preview` 워크트리가 앱 크레이트를 빌드했고(그 `target/debug/deps` 가 13:27:37~13:31:47 에 쓰였다), 다른 저장소의 `cargo nextest` 도 돌고 있었다.
- 사용자 클립보드: 시작 전(13:26:19)과 끝난 뒤(13:31:36)의 `pbpaste | shasum` 이 같았다(해시만 비교, 내용은 적지 않음).

## 지침 보고

- **무엇이 틀렸나:** D-53 「두 트랙이 부딪히지 않게」 둘째 항목이 「`paste::macos` 시험은 시스템 공유 페이스트보드를 쓴다」고 적었는데, 정산을 실제로 하는 두 시험은 개인 페이스트보드(`pasteboardWithUniqueName`)를 쓰고 나머지 둘은 페이스트보드를 쓰지 않는다. 그 시험이 가끔 실패한 원인은 위 「진단」 4번이다.
- **어느 문서 어느 절:** `docs/adr/d-53-two-track-roadmap.md` 「두 트랙이 부딪히지 않게」 둘째 항목. 확정 결정이라 고쳐 쓰지 않았다.
- **넣을 문장:** 다음 결정이나 D-53 을 보완하는 결정에 「`paste::macos` 시험은 개인 페이스트보드를 쓰고 사용자 클립보드를 건드리지 않는다. 시스템 페이스트보드 서버를 함께 쓰고 정산 대기 시간을 재므로, 실제 앱 확인이나 다른 무거운 작업과 겹치면 늦어질 수 있어 그동안은 빼고 돈다」로 근거를 바로잡는다. 페이스트보드 확인 대기의 결과가 깨끗하면 「빼고 돈다」 규칙 자체를 걷을지도 함께 정한다.

## 병합 판정 (코디네이터)

- 리뷰어(Claude Opus) 판정 「병합 가능」, 막힘·중요 없음, 사소 6건. 리뷰어가 다시 돌린 검증: `cargo build --workspace --locked`, fmt·clippy 깨끗, `cargo test --workspace --no-fail-fast -- --skip paste::macos` 통과 1316·실패 0·무시 55(`paste::macos` 0개 실행), UI 86. 되돌림 12건 모두 시험이 실패했다. 진단 3번(`fix-003`)과 4번(개인 페이스트보드)도 코드와 원 기록으로 독립 확인했다.
- 사소 1~5는 반영했고(위 「리뷰 반영」), 사소 6은 이월했다. 반영 뒤 통과 1318.
- 병합 전 `git diff --name-only` 를 브리프의 파일 목록과 대조했다. 목록 밖은 바인딩 재생성(`apps/desktop/ui/src/bindings.ts`), `crates/runtime/Cargo.toml`(tokio), D-08 상태 줄뿐이고 모두 위에 이유가 있다. 음성 트랙 몫 파일은 건드리지 않았다.
- 「지침 보고」의 D-53 문장은 「페이스트보드 확인 대기」를 돌린 뒤 그 결과와 함께 보완 결정으로 바로잡는다(「빼고 돈다」 규칙을 걷을지도 함께 정한다).
- 「음성 확인 묶음」은 음성 트랙에 넘긴다(사용자 결정: 음성이 필요한 항목은 이월). 「앱 화면 확인」과 「페이스트보드 확인 대기」는 음성 트랙이 쉴 때 코디네이터가 한다.

## 실제 앱 확인 (2026-11-13)

main `67d20dc` 와 코드가 같은 개발 빌드(미리보기 B 워크트리 번들)로 확인했다. 받아쓰기는 `say -v Yuna` 를 스피커로 틀어 내장 마이크로 받았고, 키는 보내기 직전마다 맨 앞 앱을 확인했다. 확인 전 설정을 내보내 두었다가 끝난 뒤 가져와 `diff -r` 가 비는 것을 봤다.

- **설정 화면 「프로필」 `document` 끄기·켜기: 통과.** 끄면 `profiles.yaml` 에 `enabled: false`, 다시 켜면 키가 사라져 처음 내보낸 것과 같다.
- **첫 실행 안내 7단계 끄기·켜기: 통과.** 위와 같다.
- **같은 창 제목 정규식 다시 더하기: 통과.** 「저장하지 않았어요. 프로필 match.window_title: 이미 있는 정규식이다」가 보이고 목록이 늘지 않는다. 대소문자만 다른 정규식은 더해진다.
