# D-76 작업 E 판단 기록: 팩 안내와 CI packs 단계

- 날짜: 2026-11-28. 브랜치 `fix/packs-docs-e`(시작 커밋 `e7d1f3f`, 리뷰 뒤에도 main 이 그대로라 rebase 할 것이 없었다). 무음 트랙(앱·데이터 폴더·단축키·클립보드를 건드리지 않음).
- 원본: [D-76](../../adr/d-76-language-packs.md) 「형식」·「기여 안내와 기여 검증」·「구현 나누기」 E 줄. 설계: [언어 팩](../../guides/design/language-packs.md) 「판」·「기여 검증 (CI)」(이 작업이 더함). 앞 기록: [작업 D](2026-11-28-language-packs-d.md).

## 한 것

- **`packs/README.md`(영어)**: 팩이 무엇인지, 디렉터리 꼴, `pack.yaml` 키 표, 로더가 막는 것, 한도, `talkloft packs check·test·show·schema`·`prompt show --pack`, 「Contributing a language pack」(이슈 먼저 → 영어 팩을 복사해 만들기 → `BUNDLED_SOURCES` 에 넣기 → 로컬 확인 → 평가·보고 → 팩 README → 그 언어 화자의 리뷰), 「Changing an existing pack」(revision 규칙과 한국어 바이트 동일 경고), 라이선스, CI 가 보는 것.
- **core 통합 시험 `crates/core/tests/language_packs.rs`**(넷): 디렉터리를 훑어 모든 `packs/*/pack.yaml` 을 `parse_pack` 으로 읽고 `id` = 디렉터리 이름·`license: MIT`, 디스크의 팩 = 내장 팩(원문까지 같음), 치환 시험, 조립 프롬프트 스냅숏.
- **스냅숏 `packs/<id>/prompt-snapshot.txt`**: 팩 × 혼용 조합(이름 순 부분집합, `MAX_MIXED` 까지) × 내장 스타일 셋의 system 전문과 버전 ID. 사용자 층은 비우고 사전은 팩 사전 그대로다. `ko` 6개(`[]`·`[en]`), `en` 3개. 다시 쓰기는 `TALKLOFT_WRITE_PACK_SNAPSHOTS=1`(스키마 시험의 `TALKLOFT_WRITE_PACK_SCHEMA` 와 같은 꼴).
- **`scripts/check-pack-revisions.sh`**: PR 모드(`<기준 커밋>`)는 작업 트리를 기준과 한 번 비교하고, push 모드(`--range <before> <after>`)는 `git rev-list --first-parent before..after` 의 커밋마다 첫 부모와 비교한다. 바이트가 다른 `pack.yaml` 은 `revision` = 이전 + 1, 새 팩은 1. 얕은 체크아웃이면 PR 모드는 기준 커밋 하나를, push 모드는 전체 이력을 받아 온다. 시험 `scripts/tests/check-pack-revisions.sh`(임시 저장소, 12개).
- **CI `rust-linux` 잡의 `cargo test $CRATES` 뒤에 `packs:` 단계 다섯**: 읽기·라이선스·스키마, 치환 시험·스냅숏·한국어 바이트 동일(core `cleaner::tests` 의 바이트 동일 시험 둘 포함), 스크립트 시험, revision(PR 은 `pull_request.base.sha` 와 한 번, `main` push 는 `event.before..github.sha` 의 병합마다, 태그 push 로 출시 워크플로가 부를 때는 둘 다 건너뜀). cargo 단계는 같은 `$CRATES` 로 불러 다시 빌드가 없다.
- **설계 문서** `language-packs.md`: 상태 줄, 「판」 끝 문장, 새 절 「기여 검증 (CI)」.
- **팩 README 를 영어로**: `packs/en/README.md` 를 옮기고 `packs/ko/README.md` 를 새로 썼다. `packs/ko/eval/README.md` 도 영어로 옮겼다 — 영어 `packs/ko/README.md` 가 가리키는 글이라 같은 언어끼리 잇게 했다(브리프에 없던 것).

## 브리프에 없던 판단

1. **한국어판을 두지 않았다.** `packs/README.md` 는 기여자 안내이고 그 기여 절은 나중에 `CONTRIBUTING.md` 로 옮긴다. public-docs 지침 `03-i18n.md` 가 `CONTRIBUTING.md` 를 「영어로만 둔다」고 정했으므로 같은 글을 영어 하나로 둔다. 팩마다의 `README.md`(지금 `packs/en/README.md` 는 한국어)는 이번 경계 밖이라 그대로 두었다 — 아래 「남은 것」 2.
2. **새 잡이 아니라 `rust-linux` 잡의 `cargo test $CRATES` 뒤에 붙였다(시간 기준).** 팩 시험은 config·core 만 빌드하면 되고 그 잡이 이미 빌드한다. 새 잡은 rustup·캐시 복원·config/core/store(rusqlite 번들 C 빌드 포함) 빌드를 한 번 더 한다. 처음에는 `-p talkloft-core` 처럼 패키지 하나로 불렀는데, 패키지 집합이 다르면 기능 통합이 달라 config·core 를 다시 컴파일했다(로컬 재보기: 1.3초·1.9초, 리뷰 지적). 그래서 같은 `$CRATES` 에 `--test`·`--lib` 필터를 붙여 부르고, 로컬에서 `cargo test $CRATES` 뒤에 `Compiling` 이 한 줄도 없음을 봤다. D-76 이 「Linux」 라 정한 것과도 맞는다.
3. **CI 는 `talkloft` CLI 가 아니라 같은 함수를 부르는 Rust 시험을 돌린다.** CLI 는 runtime·engine(transcribe-cpp)에 의존해 Linux 잡의 OS 비의존 크레이트 목록에 없다. `packs check`·`packs test` 가 부르는 `parse_pack`·`run_pack_tests` 를 시험이 그대로 부르므로 같은 판정이다. 기여자 안내는 CLI 를 쓴다.
4. **시험은 내장 목록이 아니라 디렉터리를 훑는다.** 그래야 새 팩 디렉터리를 더하고 `BUNDLED_SOURCES` 에 넣지 않은 PR 을 잡는다. 「저장소 팩은 모두 내장한다」는 D-76 「어디서 받는가」(저장소 `packs/<id>/pack.yaml` 이 내장 팩의 정본) 에서 읽었다.
5. **revision 검사는 바이트로 본다 — 주석만 바뀌어도 판을 올린다.** 셸에서 YAML 주석과 블록 문자열 안의 `#` 줄을 가르지 못하고, 덜 올리는 것(같은 판에 다른 내용 — 트레이스의 팩 판으로 「언제부터 달라졌나」를 가를 수 없게 됨)이 더 올리는 것보다 나쁘다. 정확히 +1 만 받는다(「병합마다 1 올린다」). `packs/README.md` 에 적었다.
6. **스냅숏의 사전은 팩 사전이다.** 사용자 사전을 비우면 용어가 프롬프트에 실리지 않아 팩의 `vocabulary` 변경이 스냅숏에 보이지 않는다. 그래서 `ko` + `[en]` 스냅숏의 버전 ID 는 1단계 바이트 동일 시험의 「bare」 해시(빈 사전)와 다르다. 바이트 동일은 그 시험을 같은 단계에서 따로 돌려 본다.
7. **`full_assembly_is_the_design_template_with_layers_filled_in` 도 바이트 동일 단계에 넣었다.** 설계 문서 「바이트 동일 조건」이 그 시험을 조건의 하나로 든다.
8. **push 모드는 병합마다 본다(리뷰 지적).** 이 저장소는 PR 없이 로컬에서 병합한 뒤 한 번에 push 하므로 push 하나에 병합이 여럿 묶인다. before 와 after 를 한 번에 비교하면 1→2→3 을 묶어 올린 push 는 거짓 실패(`expected 2`), 한 병합이 올리고 다음 병합이 안 올린 push 는 거짓 통과다. first-parent 커밋마다 첫 부모와 비교하면 병합 커밋 하나가 그 병합 전체다.
9. **빨리 감기로 들어온 커밋은 하나씩 본다.** first-parent 로는 빨리 감기 병합과 main 에 바로 한 커밋을 가를 수 없다. 팩을 바꾸는 브랜치는 `--no-ff` 로 병합하거나 바꿈과 판 올림을 한 커밋에 담으라고 `packs/README.md` 에 적었다.
10. **force push 는 따로 셈하지 않는다.** `before..after` 는 after 에서 닿고 before 에서 닿지 않는 커밋이라 force push 에서도 merge-base 뒤의 커밋이 그대로 고른다. 처음에 넣은 merge-base 계산은 이것과 같은 범위라 구분력 실증(그 블록을 꺼도 시험이 통과)에서 쓸모없음이 드러나 걷었다. 공통 이력이 없으면 after 의 이력 전부를 본다.
11. **건너뛰지 않고 실패한다 — 0 SHA 만 건너뛴다.** 처음에는 before 를 받아 오지 못하거나 공통 이력이 없으면 경고를 내고 종료 0 으로 건너뛰었는데, 구분력 실증에서 그 길이 다른 고장(얕은 클론을 풀지 않음)을 통과로 덮었다. 검사가 돌지 않은 push 가 통과로 보이면 안 되므로 before 를 끝내 찾지 못하면 실패한다. 그래서 시험도 종료 코드와 함께 출력 문구(「checked 2 commit(s)」 등)를 본다.

## 구분력

수정을 먼저 커밋(`5864b62`)한 뒤 팩을 직접 바꿔 보고 `git checkout HEAD -- <파일>` 로 되돌렸다. 끝에 `git status` 가 깨끗했다.

| 바꾼 것 | 결과 |
| --- | --- |
| `en` 규칙 줄 한 낱말, `revision` 그대로 | 스크립트 실패(`revision is 1 (expected 2)`, 종료 1) |
| 같은 바꿈 + `revision: 2` + changelog 줄 | 스크립트 통과(`1 -> 2`), 시험은 스냅숏 하나만 실패 |
| `revision: 3`(2 올림) | 스크립트 실패(`expected 2`). changelog 에 3 의 줄이 없어 로더도 실패 |
| 주석 한 줄만 바꿈 | 스크립트 실패 |
| `license: Apache-2.0` | `every_repo_pack_loads_and_is_mit` 실패, `packs check --license MIT` 도 실패 |
| 치환 시험 기대 글 바꿈 | `every_repo_pack_passes_its_replacement_tests` 실패(자리·입력·기대·결과를 보임) |
| 내장하지 않은 새 디렉터리 `packs/xx` | 내장 여부·스냅숏 시험 실패. 스크립트는 「new pack, revision 1」 통과 |
| 같은 새 팩을 `revision: 2` 로 | 스크립트 실패(`a new pack starts at revision 1`) |
| `ko` 규칙 줄 한 낱말 | 바이트 동일 시험 둘 실패 |

얕은 클론(`--depth=1`)에서 없는 기준 커밋을 주면 스크립트가 그 커밋을 받아 와 비교했다(PR 의 `actions/checkout` 기본값과 같은 상황).

**리뷰 뒤 push 모드(커밋 `4ec97ac`·`c354694` 뒤 스크립트를 직접 바꿔 `scripts/tests/check-pack-revisions.sh` 를 돌림, 복구 `git checkout HEAD --`, 끝에 `git status` 깨끗):**

| 바꾼 것 | 결과 |
| --- | --- |
| push 범위를 before 와 after 한 번 비교로(옛 방식) | 5 실패: 1→2→3(거짓 실패), A 올림·B 안 올림(거짓 통과), force push 둘, 얕은 클론 |
| 0 SHA 건너뛰기를 뺌 | 「zero before SHA」 실패 |
| `--first-parent` 를 뺌(브랜치 안 커밋까지 봄) | 3 실패(본 커밋 수가 다름) |
| 얕은 클론을 풀지 않음 | 「shallow clone」 실패 |

처음 판(건너뛰기를 종료 0 으로 둔 것)에서는 0 SHA·force push·얕은 클론 변형이 실패하지 않았다 — 판단 10·11 로 고친 뒤 위 표가 나왔다. 실제 저장소 이력(main first-parent 33커밋, `99e3745..HEAD`)도 push 모드로 통과하고 `ko`·`en` 이 들어온 병합을 「new pack, revision 1」 로 본다.

## 검증

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 0.
- `cargo test --workspace --no-fail-fast`: 통과 2411 · 실패 0 · 무시 60(시험 바이너리 106). 리뷰 뒤 다시 돌려도 같다(Rust 코드는 바뀌지 않음).
- `actionlint`(1.7.12, shellcheck 0.11.0 함께): 지적 3개, 모두 이 작업 전부터 있던 `$CRATES` 의 SC2086(info). 새 `$CRATES` 줄에는 `# shellcheck disable=SC2086` 을 달아 새 지적 0. `shellcheck` 두 스크립트 지적 0.
- CI 단계 명령을 로컬에서 그대로(리뷰 뒤): `cargo test $CRATES` 1036 통과 뒤 `--test packs --test language_packs` 21 + 2 통과, 치환·스냅숏 2 통과, core 바이트 동일 2 통과(셋 다 `Compiling` 없음), 스크립트 시험 12 통과, PR 모드(기준 `main`) 종료 0. `talkloft packs check packs/ko packs/en --license MIT`·`packs test` 통과, `packs schema` 출력 = `packs/pack.schema.json`.

## 남은 것

1. **`CONTRIBUTING.md` 「언어 팩」 절.** README 재작성 작업이 파일을 만들 때 `packs/README.md` 의 「Contributing a language pack」·「Changing an existing pack」·「License」 를 옮기고, `packs/README.md` 에는 그리로 가는 링크를 남긴다.
2. (리뷰 뒤 함) 팩 README 는 영어 원본이다. 한국어판은 지금 만들지 않았다 — public-docs 지침 03 대로 만들 때는 같은 이름·구조로 둔다.
3. **`prompt show --pack` 은 설정 DB 가 있어야 돈다.** 앱을 설치하지 않은 기여자는 `prompt-snapshot.txt` 로 조립 결과를 본다(안내에 적었다).
4. 사람이 확인할 것: GitHub 에서 PR 하나를 열어 `packs: revision …` 단계가 `pull_request.base.sha` 를 받아 오는지(로컬은 얕은 클론으로 흉내만 냈다).
