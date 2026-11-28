# D-76 작업 E 판단 기록: 팩 안내와 CI packs 단계

- 날짜: 2026-11-28. 브랜치 `fix/packs-docs-e`(시작 커밋 `e7d1f3f`). 무음 트랙(앱·데이터 폴더·단축키·클립보드를 건드리지 않음).
- 원본: [D-76](../../adr/d-76-language-packs.md) 「형식」·「기여 안내와 기여 검증」·「구현 나누기」 E 줄. 설계: [언어 팩](../../guides/design/language-packs.md) 「판」·「기여 검증 (CI)」(이 작업이 더함). 앞 기록: [작업 D](2026-11-28-language-packs-d.md).

## 한 것

- **`packs/README.md`(영어)**: 팩이 무엇인지, 디렉터리 꼴, `pack.yaml` 키 표, 로더가 막는 것, 한도, `talkloft packs check·test·show·schema`·`prompt show --pack`, 「Contributing a language pack」(이슈 먼저 → 영어 팩을 복사해 만들기 → `BUNDLED_SOURCES` 에 넣기 → 로컬 확인 → 평가·보고 → 팩 README → 그 언어 화자의 리뷰), 「Changing an existing pack」(revision 규칙과 한국어 바이트 동일 경고), 라이선스, CI 가 보는 것.
- **core 통합 시험 `crates/core/tests/language_packs.rs`**(넷): 디렉터리를 훑어 모든 `packs/*/pack.yaml` 을 `parse_pack` 으로 읽고 `id` = 디렉터리 이름·`license: MIT`, 디스크의 팩 = 내장 팩(원문까지 같음), 치환 시험, 조립 프롬프트 스냅숏.
- **스냅숏 `packs/<id>/prompt-snapshot.txt`**: 팩 × 혼용 조합(이름 순 부분집합, `MAX_MIXED` 까지) × 내장 스타일 셋의 system 전문과 버전 ID. 사용자 층은 비우고 사전은 팩 사전 그대로다. `ko` 6개(`[]`·`[en]`), `en` 3개. 다시 쓰기는 `TALKLOFT_WRITE_PACK_SNAPSHOTS=1`(스키마 시험의 `TALKLOFT_WRITE_PACK_SCHEMA` 와 같은 꼴).
- **`scripts/check-pack-revisions.sh <기준 커밋>`**: 바이트가 다른 `pack.yaml` 은 `revision` = 기준 + 1, 새 팩은 1. 기준 커밋이 없으면(얕은 체크아웃) 그 커밋 하나만 받아 온다.
- **CI `rust-linux` 잡에 `packs:` 단계 셋**: revision(PR 은 `pull_request.base.sha`, `main` push 는 `event.before`, 태그 push 로 출시 워크플로가 부를 때는 건너뜀), 읽기·라이선스·스키마(config `--test packs` + 새 시험 둘), 치환 시험·스냅숏·한국어 바이트 동일(새 시험 둘 + core `cleaner::tests` 의 바이트 동일 시험 둘).
- **설계 문서** `language-packs.md`: 상태 줄, 「판」 끝 문장, 새 절 「기여 검증 (CI)」.

## 브리프에 없던 판단

1. **한국어판을 두지 않았다.** `packs/README.md` 는 기여자 안내이고 그 기여 절은 나중에 `CONTRIBUTING.md` 로 옮긴다. public-docs 지침 `03-i18n.md` 가 `CONTRIBUTING.md` 를 「영어로만 둔다」고 정했으므로 같은 글을 영어 하나로 둔다. 팩마다의 `README.md`(지금 `packs/en/README.md` 는 한국어)는 이번 경계 밖이라 그대로 두었다 — 아래 「남은 것」 2.
2. **새 잡이 아니라 `rust-linux` 잡에 붙였다(시간 기준).** 팩 시험은 config·core 만 빌드하면 되고, 그 잡이 바로 다음 단계 `cargo test $CRATES` 로 같은 것을 빌드한다. 새 잡은 rustup·캐시 복원·config/core/store(rusqlite 번들 C 빌드 포함) 빌드를 한 번 더 한다(로컬 macOS 첫 빌드 15초, CI 캐시 복원까지 1~2분 추정). 붙인 단계는 이미 빌드된 시험을 돌려 몇 초다. D-76 이 「Linux」 라 정한 것과도 맞는다.
3. **CI 는 `talkloft` CLI 가 아니라 같은 함수를 부르는 Rust 시험을 돌린다.** CLI 는 runtime·engine(transcribe-cpp)에 의존해 Linux 잡의 OS 비의존 크레이트 목록에 없다. `packs check`·`packs test` 가 부르는 `parse_pack`·`run_pack_tests` 를 시험이 그대로 부르므로 같은 판정이다. 기여자 안내는 CLI 를 쓴다.
4. **시험은 내장 목록이 아니라 디렉터리를 훑는다.** 그래야 새 팩 디렉터리를 더하고 `BUNDLED_SOURCES` 에 넣지 않은 PR 을 잡는다. 「저장소 팩은 모두 내장한다」는 D-76 「어디서 받는가」(저장소 `packs/<id>/pack.yaml` 이 내장 팩의 정본) 에서 읽었다.
5. **revision 검사는 바이트로 본다 — 주석만 바뀌어도 판을 올린다.** 셸에서 YAML 주석과 블록 문자열 안의 `#` 줄을 가르지 못하고, 덜 올리는 것(같은 판에 다른 내용 — 트레이스의 팩 판으로 「언제부터 달라졌나」를 가를 수 없게 됨)이 더 올리는 것보다 나쁘다. 정확히 +1 만 받는다(「병합마다 1 올린다」). `packs/README.md` 에 적었다.
6. **스냅숏의 사전은 팩 사전이다.** 사용자 사전을 비우면 용어가 프롬프트에 실리지 않아 팩의 `vocabulary` 변경이 스냅숏에 보이지 않는다. 그래서 `ko` + `[en]` 스냅숏의 버전 ID 는 1단계 바이트 동일 시험의 「bare」 해시(빈 사전)와 다르다. 바이트 동일은 그 시험을 같은 단계에서 따로 돌려 본다.
7. **`full_assembly_is_the_design_template_with_layers_filled_in` 도 바이트 동일 단계에 넣었다.** 설계 문서 「바이트 동일 조건」이 그 시험을 조건의 하나로 든다.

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

## 검증

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 0.
- `cargo test --workspace --no-fail-fast`: 통과 2411 · 실패 0 · 무시 60(시험 바이너리 106).
- `actionlint`(1.7.12, shellcheck 0.11.0 함께): 지적 3개, 모두 이 작업 전부터 있던 `$CRATES` 의 SC2086(info). 새 지적 0. `shellcheck scripts/check-pack-revisions.sh` 지적 0.
- CI 단계 명령을 로컬에서 그대로: 스크립트(기준 `main`) 두 팩 「unchanged」 종료 0, config `--test packs` 21 통과, 새 시험 2 + 2 통과, core 바이트 동일 2 통과. `talkloft packs check packs/ko packs/en --license MIT`·`packs test` 통과, `packs schema` 출력 = `packs/pack.schema.json`.

## 남은 것

1. **`CONTRIBUTING.md` 「언어 팩」 절.** README 재작성 작업이 파일을 만들 때 `packs/README.md` 의 「Contributing a language pack」·「Changing an existing pack」·「License」 를 옮기고, `packs/README.md` 에는 그리로 가는 링크를 남긴다.
2. **`packs/ko/README.md` 가 없고 `packs/en/README.md` 는 한국어다.** D-76 「형식」은 팩마다 `README.md`(특징·출처·한계)를 둔다. 팩 README 를 영어로 둘지(기여자가 읽는 글) 정해 다음 문서 작업에서 맞춘다.
3. **`prompt show --pack` 은 설정 DB 가 있어야 돈다.** 앱을 설치하지 않은 기여자는 `prompt-snapshot.txt` 로 조립 결과를 본다(안내에 적었다).
4. 사람이 확인할 것: GitHub 에서 PR 하나를 열어 `packs: revision …` 단계가 `pull_request.base.sha` 를 받아 오는지(로컬은 얕은 클론으로 흉내만 냈다).
