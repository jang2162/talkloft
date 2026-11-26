# 이월 후속 묶음 (2026-11-26, 무음 트랙)

판단 기록 셋이 「뒤로 넘긴 것」·「남은 것」으로 남긴 것 중 설계가 이미 정해져 사용자 확인 없이 할 수 있는 셋을 했다. 실제 앱은 띄우지 않았다(D-53 「두 트랙이 부딪히지 않게」의 무음 트랙).

## 한 것

| 항목 | 원래 기록 | 커밋 |
| --- | --- | --- |
| API 키 줄의 `keychain:<이름>` 을 「자세히」 아래로 | [기본 설정](2026-11-23-ui-preferences.md) 「뒤로 넘긴 것」 둘째 항목 | `Move the keychain reference of the API key row under 「자세히」 (D-68)` |
| `classify_transport` 분류 순서의 구분력 있는 시험 | [원격 연결](2026-11-02-remote-connection.md) 「남은 것」 둘째 항목 | `Test that a connect timeout is classified as a connect failure (D-55)` |
| MCP `--redact` 허용 목록에 STT 메타데이터 넷 | [최근 오디오](2026-11-17-recent-audio.md) 「남은 것」의 「MCP `--redact` 가 새 `stt` 칸을 통째로 가린다」 | `Keep the rerun STT metadata under MCP --redact` |

## 판정

- **API 키 줄의 주 줄은 그 키를 쓰는 제공자 ID 다.** 화면 값(`ApiKeyView`)에 사람이 읽는 제공자 이름이 따로 없고 `providers`(제공자 ID 목록)만 있어, 그것을 쉼표로 이어 주 줄에 둔다. 전에 줄 아래에 있던 「쓰는 제공자: …」 줄은 주 줄과 겹쳐 걷었다. 참조는 `keychain:<이름>` 과 `env:<변수>` 를 함께 「자세히」로 내렸다(`env:` 도 같은 구현 용어다. `env:` 의 상태 칩은 전처럼 「환경 변수 X 에서 읽어요」라 변수 이름은 주 줄에도 남는다). 「자세히」 꼴은 「정리」 탭의 「지금 체인」과 같은 `<details className="hint">` 다. 입력 칸의 이름(`aria-label`)도 주 줄 이름을 따라 「<제공자> 키」다(리뷰 지적: 전에는 보이지 않는 키 이름이었다). 이름·참조·입력 칸 이름을 고르는 일은 순수 함수 `apiKeyLabels`(`settings/screen.ts`)로 빼 시험했다 — UI 시험은 `node --test` 로 로직만 돌린다.
- **「읽지 못함」의 이유 줄에는 `keychain:<이름>` 이 그대로 남는다.** Rust 의 `SecretError` 문장(사람이 고칠 때 필요한 진단 원문, workspace.md 「데스크톱 UI」)이라 이 묶음에서 건드리지 않았다.
- **연결 시간 제한은 이름 풀이를 끝내지 않는 resolver 로 만들었다.** reqwest 0.13.5 의 `connect_timeout` 은 이름 풀이를 포함한 연결 단계 전체를 감싼다(`connect.rs` 의 `with_timeout`). 그래서 `dns_resolver` 로 끝나지 않는 resolver 를 주고 `connect_timeout` 을 50ms 로 두면, 네트워크·리스너·OS 의 백로그 동작에 기대지 않고 늘 연결 시간 제한이 난다. 원래 기록이 적은 후보(백로그를 채운 리스너)는 OS 마다 꽉 찬 큐에서 SYN 을 버리는지 거부하는지가 달라 이쪽을 골랐다. 시험은 `client_with_connect_timeout` 이 쓰는 같은 `builder` 에 resolver 만 더한 클라이언트를 쓴다. 관찰값: 오류는 `is_connect()` 와 `is_timeout()` 이 함께 참이고(시험이 이 전제도 단언한다), 지금 순서로 `CallError::Connect`, 두 분기를 뒤집으면 `CallError::Timeout` 이다. 한 번 도는 데 0.05초다. 분류 동작은 바꾸지 않았다. 시험 클라이언트는 `.no_proxy()` 로 프록시를 쓰지 않는다 — 리뷰어가 `HTTP_PROXY=http://127.0.0.1:9` 에서 처음 판이 깨지는 것을 잡았다(프록시에 연결해 거부되면 `is_timeout` 이 거짓이다).
- **이월 기록의 전제가 틀렸다.** [원격 연결](2026-11-02-remote-connection.md) 「남은 것」은 「두 분기를 뒤집어도 `talkloft-llm` 시험이 모두 통과한다」고 적었지만, 그 뒤 들어온 기존 시험 `crates/llm/tests/openai.rs` 의 `warm_up_gives_up_when_the_connection_does_not_complete`(D-60, 응답하지 않는 연결로 3초 연결 시간 제한을 넘긴다)도 이미 이 순서를 가른다(리뷰어 실증 3/3). 새 시험은 지우지 않고 0.05초 단위 시험으로 둔다(실제 연결·3초 대기 없이 `classify_transport` 의 순서만 본다).
- **`--redact` 에서 남기는 것은 `results[].stt` 의 `status`·`provider`·`model`·`language` 와 조각의 `provider`·`model`(`results[].stt.chunks[].provider`·`model`)이다**(코디네이터 판정 둘: 처음 넷, 이어서 조각의 둘 — `get_trace` 가 `stt.chunks[].provider`·`model` 을 남기는 것과 맞춘다). 다시 받아쓴 글(`text`)·조각의 `text`·`original.raw_text` 는 계속 가린다. 수(`vocabulary_len`·`start_ms` 등)는 허용 목록과 상관없이 원래 남는다. 허용 목록은 `replay`·`compare_variants`(`experiment()`)와 `propose_prompt_change`(`proposal()`)가 함께 쓰는 `RESULTS` 다.

## 검증

- Rust: `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 통과, `cargo test --workspace --no-fail-fast` 통과 1870·실패 0·무시 57(시험 바이너리 69개). 조각 경로를 더한 뒤 다시 돌려도 같다(새 시험을 더하지 않고 기존 시험의 단언을 늘렸다).
- UI(`apps/desktop/ui`): `pnpm typecheck`·`pnpm lint`·`pnpm build` 통과, `pnpm test` 311개 통과·실패 0.
- 구분력(프로덕션 코드를 되돌려 본 것, 되돌린 뒤 `git status` 깨끗함):
  - `apiKeyLabels` 의 주 줄을 예전처럼 `keychain:<이름>` 으로 → `API 키 줄: …` 시험 실패(311 중 1).
  - `classify_transport` 의 `is_connect`·`is_timeout` 분기를 뒤집음 → `connect_timeout_is_classified_as_connect_not_timeout` 실패(`left: Timeout, right: Connect`), 세 번 돌려 세 번 실패. 되돌린 뒤 다섯 번 돌려 다섯 번 통과. 기존 `crates/llm/tests/openai.rs` 의 `warm_up_gives_up_when_the_connection_does_not_complete` 도 이미 이 순서를 가른다(리뷰어 실증 3/3). 새 시험은 0.05초 단위 시험으로 둔다.
  - 프록시 아래(`HTTP_PROXY=http://127.0.0.1:9 http_proxy=http://127.0.0.1:9 cargo test -p talkloft-llm --lib connect_timeout`): `.no_proxy()` 를 빼면 실패(리뷰어 재현과 같음), 넣으면 세 번 돌려 세 번 통과. 같은 환경에서 분기를 뒤집으면 세 번 돌려 세 번 `left: Timeout` 으로 실패.
  - 입력 칸 이름: `apiKeyLabels` 의 `input` 을 예전처럼 `<키 이름> 키` 로 → `API 키 줄: …` 시험 실패(311 중 1).
  - `RESULTS` 에서 새 경로 넷을 뺌 → `rerun_stt_keeps_metadata_and_hides_transcripts` 실패. 조각의 두 경로만 뺌 → 같은 시험이 조각 `provider` 단언에서 실패.

## 사람이 확인할 것

- `docs/guides/manual-check.md` 「API 키」 행: 「API 키」 화면의 줄이 `anthropic-fast` 와 상태 칩으로 시작하고 `keychain:` 글자가 주 줄에 없다. 「자세히」를 펼치면 「설정의 참조: `keychain:anthropic`」이 보인다. 「기본 설정 → 정리」의 API 키 줄과 「음성 인식」 탭의 원격 키 줄도 같은 모습이다. 줄 사이 간격·「자세히」 글자 크기가 「정리」 탭 아래의 「자세히」와 어울리는지 본다.

## 남은 것

- 첫 실행 안내 API 단계의 안내 문구(`Onboarding.tsx` 「키는 OS 보안 저장소에만 넣고, 설정에는 참조(keychain:…)만 남아요」)에도 `keychain:` 이 기본 문구로 있다. 공용 줄이 아니라 이 묶음에서는 고치지 않고, 모든 문구를 다시 다루는 D-70 UI 다국어 작업으로 넘긴다(코디네이터 판정).
