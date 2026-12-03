# 2026-12-03 공개 전 정리 — 평가 매니페스트를 저장소 밖으로

- 결정: [D-83](../../adr/d-83-private-eval-manifest.md)(사용자 결정, D-14 보완). 무음 트랙. 브랜치 `chore/prepublic`.
- 이 기록에는 사용자가 받아쓴 글과 개인 경로를 적지 않는다. 히스토리 정리(지난 커밋에서 매니페스트 지우기)는 이 작업 밖이다.

## 한 것

1. **시험을 합성 픽스처로 옮겼다(먼저 커밋).** 개인 매니페스트를 읽던 시험은 셋이다(`git grep` 의 `eval/manifest.yaml` 줄과 `Manifest::load` 호출 자리를 따로 세어 같았다).
    - `crates/ffi/src/session_tests.rs` `manifest_items_give_the_same_deterministic_result_through_ffi_and_core` 와 `crates/host/tests/relay_parity.rs` `steps_and_relay_give_the_same_result_for_the_manifest` 는 새 파일 `eval/fixtures/synthetic-manifest.yaml`(매니페스트 형식, 새로 지은 12문장)을 읽는다. 시험 이름은 그대로 두었다(지난 판단 기록이 그 이름으로 가리킨다). 개수 단언은 픽스처에 맞게 바꿨다: 견준 수가 항목 수와 같음, ffi 는 정리 8 이상·건너뛴 발화 1 이상·치환 3 이상, host 는 검사 통과·실패·치환·다른 언어 층이 모두 1 이상.
    - `crates/eval/tests/manifest.rs` `repository_manifest_matches_the_cards` 를 넷으로 나눴다: 카드 50장·holdout 10(`cards_define_fifty_items_with_ten_holdout`), 예시 매니페스트가 카드를 따름(`example_manifest_follows_the_cards`), 픽스처의 모든 항목에 정답이 있음(`synthetic_fixture_has_answers_for_every_item`), 개인 매니페스트와 카드 대조(`private_manifest_matches_the_cards`, `#[ignore]`).
    - `Manifest::load` 가 파일이 없으면 새 변형 `ManifestError::NotFound` 로 「저장소에 없다, `eval/manifest.example.yaml` 을 복사해 채워 두거나 `--manifest` 로 준다」고 알린다. `talkloft eval`·`eval score`·`eval durations`·`prompt propose --eval-manifest` 가 모두 이 길을 탄다. 기본 경로는 그대로다.
    - `prompt propose`(와 MCP 같은 도구)는 기본 자리에 파일이 없으면 전처럼 평가 세트를 건너뛴다. 건너뛴 까닭 문구와 MCP 도구 설명에 「저장소에 없는 개인 파일」을 더했다.
2. **매니페스트를 트리에서 지웠다.** 파일 삭제 커밋, 루트 `.gitignore` 의 생성 블록 밖(평가 오디오 줄 아래)에 `/eval/manifest.yaml`.
3. **문서:** D-83 과 결정 로그 표(83개, D-14 「D-83에서 보완」), D-14 상태 줄, `evaluation.md` 「매니페스트」·「저장 위치」, `eval/README.md`(파일 표와 새 절 「매니페스트」: 예시를 복사해 채우는 순서와 카드 대조 명령), `eval/cards.md`, `ffi.md`·`relay.md` 의 동등 시험 입력, `packs/ko/README.md`·`packs/ko/eval/README.md`(없어진 파일로 가던 링크를 예시로), `CONTRIBUTING.md`.
4. **그 밖의 공개 전 정리:**
    - 판단 기록 두 개(`2026-12-01-relay-desktop-voice.md`, `2026-12-01-ui-languages-c.md`)의 scratchpad 절대 경로(사용자 이름이 든 것)를 「그 워커 세션의 scratchpad」로, 키체인 부분 목록의 실제 Apple Team ID 를 `<팀 ID>` 로 바꿨다.
    - `CONTRIBUTING.md` 「Documentation and decisions」에 「에이전트 지침 파일은 관리자가 비공개 서버의 `guideline` 도구로 관리하고, 외부 기여자는 `guideline update`·지침 스킬을 돌리지 않아도 된다(`pnpm install` 의 `guideline apply` 는 오프라인으로 돈다)」를 넣었다. `guideline.json`·D-26 의 서버 주소는 지우지 않았다.
    - `CHANGELOG.md` 를 새로 만들었다(영어, Keep a Changelog 1.1.0). `[0.1.0] - Unreleased` 에 README 「Features」를 바탕으로 첫 공개 판의 기능을 적었다.

## 브리프에 없던 판단

- **픽스처와 예시를 두 파일로 나눴다.** 예시(`eval/manifest.example.yaml`)는 카드 ID 를 쓴 세 항목으로 사람이 복사해 쓰는 형식 견본이고, 픽스처(`eval/fixtures/synthetic-manifest.yaml`)는 두 동등 시험이 기대는 경우(출력 검사 실패 자리 `i % 3 == 2`, `줘`·`Next.js`·`pnpm` 치환, 4단어 이하로 LLM 을 건너뛰는 발화, messenger 의 다른 언어 층)를 일부러 담은 12항목이다. 한 파일로 합치면 예시가 시험 사정으로 커지고, 카드 ID 를 쓰면 시험 항목이 카드 대조에 묶인다. 픽스처 ID 는 카드와 겹치지 않게 `fx-NN` 이다.
- **개인 매니페스트 대조는 「있으면 돌고 없으면 건너뜀」 대신 `#[ignore]` 다.** 있으면 도는 시험은 기기마다 실행 개수가 달라지고, 건너뛴 것이 통과로 읽힌다. 이 기기에서 지우기 전에 `--ignored` 로 돌려 통과를 확인했다.
- **판단 기록의 인증서 이름도 지웠다.** `2026-11-01-llm-cleanup-manual-check.md` 의 `Developer ID Application: <실명>` 을 `…` 로 바꿨다. 브리프는 경로·Team ID 만 말했지만 같은 종류의 개인 정보다. 커밋 작성자 이름·이메일은 브리프대로 그대로다.
- **GitHub 계정 이름(`jang2162`)은 두었다.** 저장소 주소(README·업데이트 주소·`LICENSE`)와 지난 브랜치 이름에 쓰여, 공개 저장소에서 어차피 보이는 값이다.
- **시험 코드의 가짜 경로는 두었다.** `/Users/me`·`/Users/CANARY`·`ABCDE12345`(Team ID 꼴의 가짜 값, `scripts/tests/macos-updater-artifacts.sh`)는 실제 값이 아니다.
- **영어 팩의 매니페스트(`packs/en/eval/manifest.yaml`)는 두었다.** `make-audio.sh` 가 읽는 파일이고, 합성 음성으로 읽힌 새로 지은 문장이다. `CONTRIBUTING.md` 「Language packs」에 「팩 매니페스트는 커밋되어 공개된다」를 더했다.
- **`docs/guides/design/evaluation.md` 의 매니페스트 예시 블록(`code-001`)은 두었다.** D-14 설계(2026-10-09, 녹음 전)에 쓴 형식 예시이고, `reads_design_example` 시험이 그 블록을 읽는다. 문단에 「예시의 문장은 형식을 보이려고 지은 것」을 더했다.

## 세는 방법(두 번)

- 매니페스트를 읽던 자리: ① `git grep -n "manifest.yaml"` 의 모든 줄을 열어 「파일을 읽는 코드」만 고름 ② `git grep -n "Manifest::load"` 의 호출 자리. 둘 다 ffi 1·host 1·eval 시험 1(+ `/nonexistent` 시험과 CLI 의 `--manifest` 값)로 같았다. CLI 시험(`apps/cli/tests/eval*.rs`, `proposal.rs`)은 임시 폴더에 자기 매니페스트를 써서 읽어 저장소 파일과 무관하다.
- 경로·Team ID: ① `git grep -nE '/Users/jang2162|/private/tmp/claude-|/tmp/claude-[0-9]|jang2162'` ② `rg` 로 같은 패턴(추적 안 되는 파일 포함). 둘 다 29파일, 사용자 이름이 든 경로는 판단 기록 두 개뿐이고 나머지는 GitHub 주소·브랜치 이름이었다. Team ID 꼴은 `teamid|team.?id|팀 ID` 와 「영문 대문자·숫자 섞인 10자」 정규식(`git grep -P`) 두 가지로 찾아 실제 값 하나(위)와 가짜 값만 나왔다. 고친 뒤 두 방법 모두 0건이다.

## 구분력

수정을 먼저 커밋하고 되돌려 보았다(복구는 `git checkout HEAD -- <파일>`, 끝에 `git status` 깨끗함).

| 되돌린 것 | 결과 |
| --- | --- |
| `manifest.rs` 의 `NotFound` 안내 문구를 옛 문구(「읽을 수 없다」)로 | `load_reports_missing_file_path` 실패(예시 위치를 알리지 않음) |
| `manifest.rs` 를 이 작업 전 판으로(변형 자체가 없음) | 시험이 컴파일되지 않음(`no variant named NotFound`) |
| ffi `session_tests.rs`·host `relay_parity.rs` 를 이 작업 전 판으로(개인 매니페스트를 읽음) | 둘 다 실패(`NotFound`, 트리에 파일이 없음) — 지운 뒤에도 옛 시험이 남았다면 깨졌을 것이다 |
| 픽스처의 `messenger` 항목을 모두 `document` 로 | `relay_parity` 실패(`other language layer 0`) — 픽스처 구성이 단언에 걸린다 |

## 검증

- `cargo fmt --all --check` 통과. `cargo clippy --workspace --all-targets -- -D warnings` 경고 0.
- `cargo test --workspace --no-fail-fast`: 통과 2485 · 실패 0 · 무시 67(106개 시험 실행 파일).
- 매니페스트를 읽던 시험이 0개 실행으로 바뀌지 않았다(이름으로 확인): `manifest_items_give_the_same_deterministic_result_through_ffi_and_core` ok, `steps_and_relay_give_the_same_result_for_the_manifest` ok(`relay parity: 12 items, guard passed 7, rejected 4, replaced 3, other language layer 4`), `cards_define_fifty_items_with_ten_holdout`·`example_manifest_follows_the_cards`·`synthetic_fixture_has_answers_for_every_item`·`load_reports_missing_file_path` ok, `private_manifest_matches_the_cards` 무시(지우기 전 `--ignored` 로 1 통과).
- 링크 검사(git ls-files 기준 상대 링크): 이 작업이 고친 파일에 깨진 링크 0. 기존 것은 「남은 것」.
- 트리: `git ls-files` 에 `eval/manifest.yaml` 없음. 남은 매니페스트 꼴 파일은 `eval/manifest.example.yaml`·`eval/fixtures/synthetic-manifest.yaml`(이 작업에서 새로 지은 문장)과 `packs/en/eval/manifest.yaml`(영어 팩, 합성 음성)뿐이다. 백업 사본과는 대조하지 않았다(브리프).

## 사람이 확인할 것

- 병합하면 최상위 체크아웃의 `eval/manifest.yaml` 이 지워진다(추적하던 파일을 지우는 커밋이라서). 백업해 둔 사본을 그 자리에 다시 두면 `.gitignore` 가 가린다. 두고 나서 `cargo test -p talkloft-eval --test manifest -- --ignored private_manifest` 로 카드와 맞는지 본다.
- 지난 히스토리에는 매니페스트가 남아 있다(코디네이터가 따로 정리). 정리 뒤에도 지난 판단 기록 몇 곳은 매니페스트의 집계(발화 수·길이 합·지표)를 적고 있다 — 글은 없다.
- `CHANGELOG.md` 의 `Unreleased` 를 태그를 붙일 때 날짜로 바꾼다. 기능 목록이 첫 공개 판의 범위와 맞는지 본다(Android 는 README 대로 넣지 않았다).
- 07-release-check 목록 가운데 이 작업이 본 것은 `CHANGELOG.md` 와 링크(아래)뿐이다. 나머지(이미지, 설치 명령, 배지, 라이트·다크 화면 등)는 확인하지 않았다.

## 남은 것

- 링크 검사(git ls-files 기준)에서 이 작업과 무관한 기존 깨진 상대 링크가 판단 기록 몇 곳에 있다(`2026-11-02-playground-a·b·c.md`, `2026-11-12-preview-b.md`, `2026-11-28-log-capture-tests.md`, `2026-11-28-sync-keys-f.md`). 고치지 않았다.

## 띄운 것 / 끈 것

없다. 앱·서버·데몬을 띄우지 않았다(시험 안의 가짜 서버와 릴레이는 시험이 끝날 때 함께 끝난다).

## 리뷰 뒤 고친 것

리뷰 판정(고친 뒤 병합)에 따라 셋을 고쳤다.

1. **말투 시험의 실제 발화 꼴 문장.** `crates/eval/tests/tone.rs` 의 짝 짓기 시험(조각 합침·연결 말·목록 나누기·한 문장 나누기·말투 바뀜)과 `crates/core/src/tone/tests.rs` 의 같은 갈래 문장은 평가에서 걸린 발화를 줄여 만든 것이라 개인 매니페스트와 겹쳤다. 새로 지은 문장으로 바꾸고 「걸린 발화를 줄여 만든 꼴」 주석을 「그 꼴을 본떠 새로 지은 문장」으로 고쳤다.
    - **시험 힘:** 두 파일의 `tone_retention_of`·`tone_unpaired_of`·`kept` 호출 21쌍을 옛 문장과 새 문장으로 각각 돌려(임시 시험, 커밋하지 않고 지움) 문장별 말투 등급·연결 말 여부·짝 짓기 결과·유지율·짝 없는 수를 견줬다. 21쌍 모두 같았다. 「순서대로면 2/4」 같은 주석의 전제(문장별 등급)도 그대로다.
2. **`.gitignore`:** 블록 밖 규칙을 `/eval/*.yaml`·`!/eval/manifest.example.yaml`·`/eval/*.durations-tmp`(`eval durations --write` 의 임시 파일 `manifest.yaml.durations-tmp`)·`/eval/*.bak` 으로 넓혔다. `git check-ignore --no-index` 로 `eval/manifest.yaml`·`.durations-tmp`·`.yaml.bak`·`.bak`·다른 `eval/*.yaml` 은 가려지고 `eval/manifest.example.yaml`·`eval/fixtures/synthetic-manifest.yaml`·`eval/cards.md` 는 가려지지 않음을 확인했다.
3. **`CHANGELOG.md`:** 녹음 알약은 텍스트 커서 아래, 앱이 커서 위치를 내주지 않으면 화면 아래 가운데에 뜬다고 고쳤다(`manual-check.md` 「녹음 알약」).

### 겹침 대조

저장소 밖 백업의 `verbatim`·`expected` 와 `git ls-files` 전체(1142파일)를 기계로 견줬다. 기준은 공백을 정규화한 줄 일치, 20자 이상 공통 부분 문자열, 한글 8자 이상이 든 12자 공통 부분 문자열이다(줄 전체와 그 안의 따옴표 문자열 각각). 출력에는 파일·줄·길이·발화 ID 만 찍었고 글은 이 기록에 옮기지 않는다.

| | 겹친 줄 |
| --- | --- |
| 이 고침 전 | 45 |
| 이 고침 뒤 | 32 |
| 그 가운데 말투 시험 두 파일 | 13 → 0 |

남은 32줄은 셋으로 갈린다. 지우지 않았다.

- **녹음 카드의 문구(`eval/cards.md` 8줄).** 사람이 카드의 의도·용어 힌트를 보고 말했으므로 카드 문구가 발화에 그대로 들어간다. 카드는 D-83 이 저장소에 두기로 한 것이다.
- **영어 용어 이름(12줄).** `React Testing Library`·`Next.js App Router`·`race condition` 같은 낱말 묶음이 카드 힌트와 STT·용어 시험, 영어 팩 카드·매니페스트, 기록 하나에 나온다. 한글이 2자 이하다.
- **설계 예시와 짧은 낱말(12줄).** 정리 프롬프트의 예시 문장(`packs/ko/pack.yaml` 과 그 스냅숏 6줄, `cleanup-prompt.md`, core cleaner 시험)에 12자가 겹치고(한 줄짜리 흔한 요청 꼴), `over_restoration` 시험의 카드 꼴 문장, 4~5자 낱말 줄(`config.md`·`replace` 시험)이 줄 일치로 잡혔다. 프롬프트 예시는 D-12 설계에서 녹음 전에 쓴 것이다.

옛 말투 문장으로 되돌려 같은 대조를 돌리면 다시 45줄이 나온다(대조가 그 겹침을 잡는다). 되돌린 파일은 `git checkout HEAD --` 로 복구했다.

### 검증(리뷰 뒤)

- `cargo fmt --all --check` 통과. `cargo clippy --workspace --all-targets -- -D warnings` 경고 0.
- `cargo test --workspace --no-fail-fast`: 통과 2485 · 실패 0 · 무시 67(106개 시험 실행 파일). 바꾼 시험은 이름으로 실행을 확인했다: eval `tone` 5개(`merged_stt_fragments_keep_tone` 등), core `tone::tests` 19개(`continuing_fragments_are_skipped` 등).
