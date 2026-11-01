# 순서 2(앱별 프로필) 구현 판단 기록

- 날: 2026-11-01
- 대상: 브랜치 `jang2162/feat-profiles`(기준 main `2c34ce1`)
- 관련: [D-47](../../adr/d-47-feature-first-roadmap.md) 순서 2, [D-49](../../adr/d-49-profile-editor.md), [설정](../../guides/design/config.md) 「설정 화면: 프로필」, [첫 실행 안내](../../guides/design/onboarding.md) 「프로필」, [단축키와 프로필](../../guides/design/hotkeys-profiles.md)

## 만든 것

| 묶음 | 자리 | 내용 |
| --- | --- | --- |
| 쓰기 경로 | `talkloft-config` `settings::Change`, `talkloft-runtime` `settings::parts_of` | 프로필 본문의 키 정하기·지우기, 전용 단축키(녹음 단축키와 같은 「맵이면 그 안만」 규칙), 더하기(같은 `id` 거부)·지우기(기본이면 `default` 도)·한 칸 옮기기, `default` 정하기·지우기, 프로필 STT 모델 고르기, 여럿을 한 번에(`Batch`) |
| STT 모델 고르기 | `Change::SetProfileSttModel` | `stt.default` 제공자의 양자화와 같은 모델·양자화의 로컬 제공자(`transcribe_cpp`, `model_path` 없음, 대소문자 무시)가 있으면 그것을, 없으면 기기 설정에 `local-<카탈로그 ID 소문자>`(겹치면 `-2`…)를 `stt.default` 의 `quant`·`device` 로 만들고 프로필이 가리키게 한다. 한 바꿀 것이라 두 몫이 한 트랜잭션이다. 양자화가 그 모델에 있는지는 화면 단계(`profiles::profile_change`)가 카탈로그로 본다 |
| 설치된 앱 | `talkloft-platform` `apps` | 표준 폴더 다섯 곳의 `.app` 과 `.app` 이 아닌 하위 폴더 한 단계 아래 `.app` 의 `Info.plist`(이진·XML, `plist` 크레이트)에서 이름(`CFBundleDisplayName` → `CFBundleName` → 파일 이름)과 번들 ID. 번들 ID 중복은 처음 것, 이름 순. macOS 밖은 빈 목록. `Debug` 는 가리고 로그에는 개수만(`debug`) |
| 화면 값·명령 | 앱 `settings_screen::profiles`, 명령 `save_profile`·`installed_apps`·`start_profile_model_download` | `ScreenView.profiles`(목록, `default`, 고를 수 있는 스타일, 목록에 없는 프로필의 이 기기 덮어쓰기). 칸마다 `ProfileEdit` → `Change` → `Edit::Screen` |
| 설정 화면 | UI `Profiles.tsx`, 경로 `/profiles`, 탐색 막대 「프로필」 | 왼쪽 목록(새로 만들기·복제·지우기 확인·↑↓, 위에 매칭 순서 한 줄), 오른쪽 칸 7묶음 |
| 첫 실행 안내 7단계 | `OnboardingStep::Profiles`(6단계 다음, 8단계 앞), `OnboardingPick::ProfileEnabled`, UI `ProfilesStep` | 프로필마다 이름·켜짐·기본·맞는 설치 앱 이름(없으면 「이 기기에 맞는 앱이 없어요」)·전용 단축키, 켜기·끄기만 저장(같은 값은 쓰지 않음) |
| 문서 | [수동 확인 절차](../../guides/manual-check.md) 「확인 방법」 | 「설정 화면 (프로필)」·「첫 실행 안내 7단계」 행 |

## 브리프에 없던 판단

- **`Change::Batch` 를 더했다.** 정리 방식 「설정 화면의 방식 따름」은 `llm.chain` 을 지우고 `llm.enabled` 를 켜야 해 키 둘을 한 쓰기로 바꾼다. 체인 셋도 꺼져 있던 프로필을 켜야 해 같다. 하나라도 실패하면 아무것도 얹지 않는다.
- **`llm.enabled` 를 켤 때는 키를 지운다**(앱 기본값이 켜짐). 「정리 안 함」은 `false` 를 쓴다. 반면 **「켜기」 칸(`enabled`)은 값 그대로 쓴다**(`true`·`false`). D-49 표가 그 키를 쓴다고 했고, 7단계는 지금 값과 같으면 쓰지 않으므로 처음 값에 없던 `enabled: true` 가 생기는 것은 사용자가 껐다 켠 경우뿐이다.
- **비우면 키를 지우는 칸:** 이름(녹음 알약에 `id`), 붙여넣기 키 「기본으로」, 색 「기본 색으로」, 아이콘, 스타일·건너뛸 단어 수의 「기본값으로」, 앱·창 제목 목록이 비었을 때(비게 된 `match` 도 지운다). 설계의 「키 없음과 `null`」 규칙을 따랐다.
- **전용 단축키 「없음」은 `hotkey` 키를 지운다**(`keys: null` 이 아니라). 녹음 단축키와 달리 프로필 단축키는 없음이 기본값이라 방식을 남길 까닭이 없다. 단축키가 없으면 방식 고르기를 흐리게 둔다.
- **「기본 해제」를 두었다.** D-49 는 「기본 프로필로」만 적었지만, 기본 프로필을 지우지 않고 `default` 만 없애는 길이 없으면 가져오기로만 할 수 있다.
- **목록에 없는 프로필의 이 기기 덮어쓰기를 화면 아래에 모아 보이고 지우기 단추를 두었다.** D-49 는 지운 프로필의 덮어쓰기를 「칸 아래 경고로」 보인다고 했는데, 지운 뒤에는 그 프로필의 칸이 없다. 저장 결과의 경고(설정 검증)도 함께 보인다.
- **지우기 확인은 화면 안의 확인 줄**이다(OS 대화 상자가 아니다). 기본 프로필이면 D-49 문장을, 덮어쓰기가 있으면 「남는다」를 더한다.
- **같은 모델의 제공자를 찾을 때 `stt.default` 제공자를 먼저 본다.** 같은 모델·양자화면 녹음 때 모델을 바꿔 올리지 않는다. 양자화는 `Option` 끼리 비교한다 — `stt.default` 에 `quant` 가 없으면 `quant` 를 적은 제공자는 같은 것으로 치지 않는다(카탈로그 기본 양자화로 풀어 비교하려면 config 크레이트가 카탈로그를 알아야 한다).
- **「받기」는 한 번에 하나다.** `Services::start_download_of` 로 넓혔고, 다른 받기가 도는 중이면 새 까닭 `CommandError::ModelDownloadBusy` 다. 받는 동안 트레이에는 기본 모델 받기와 같은 「모델 받는 중」이 보인다. 다 받으면 기본 모델 올리기를 부르는데, 이미 올라가 있으면 아무것도 하지 않는다.
- 설정 화면 「정리 방식」의 프로필 줄 아래 안내를 「프로필에서 고쳐요」 링크로 바꿨고, 「기본 설정」 끝의 안내도 프로필을 가리키게 했다.
- [첫 실행 안내](../../guides/design/onboarding.md) 「1단계 범위」 끝 문장을 지금 상태(7단계를 더했다)로 고쳤다.

## 원본과 다르게 한 것

- **설치된 앱 목록은 표준 폴더의 `.app` 에 더해, `.app` 이 아닌 하위 폴더 한 단계 아래의 `.app` 도 읽는다**(`/Applications/<회사>/<앱>.app`). D-49·설계는 「표준 폴더의 `.app`」만 적었다. 회사 폴더에 넣어 설치하는 앱(Adobe·JetBrains Toolbox·Microsoft 일부 등)이 흔해, 그대로 두면 목록에서 빠지고 번들 ID 를 직접 입력해야 한다. 한 단계로 멈춰 읽는 양과 시간을 묶었고, `/Applications/Utilities` 처럼 목록에 있는 폴더를 두 번 읽어도 번들 ID 로 하나만 남긴다. 읽는 폴더(표준 다섯 곳)와 로그 규칙은 그대로라 결정의 뜻(표준 위치의 앱을 고르게 한다)을 넓힐 뿐 바꾸지 않는다고 보고 D-50 은 제안하지 않았다. 다르게 정하려면 D-49 「대가」의 「표준 폴더의 앱만 읽는다」를 보완하는 결정이 필요하다.
- **`stt.default` 제공자가 파일(`model_path`)이면 새 제공자에 그 `quant` 를 옮기지 않는다**(카탈로그 기본 양자화). D-49 는 「`stt.default` 제공자의 `quant`·`device`로 만든다」고만 적었다. 파일 제공자의 `quant` 는 그 파일의 양자화라 다른 카탈로그 모델에 그대로 옮기면 그 모델에 없는 양자화가 되기 쉽고, 그러면 D-49 의 「양자화가 그 모델에 없으면 저장하지 않는다」에 걸려 파일을 쓰는 사용자는 프로필 모델을 고를 수 없다. 카탈로그 모델을 쓰는 `stt.default` 의 `quant` 는 그대로 옮긴다(아래 「리뷰 반영」 첫 줄). 결정의 문장과 갈리므로 D-50 으로 적을지는 코디네이터가 정한다.

## 검증

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음.
- `cargo test --workspace --no-fail-fast`: 63개 시험 바이너리에서 통과 1304, 실패 0, 무시 55. 새 Rust 시험은 31개다(config 5, runtime 2, platform 5, 앱 화면 17, 7단계 2).
- UI(`apps/desktop/ui`): `pnpm typecheck`·`pnpm lint` 통과, `pnpm test` 86개 통과(새 시험 11개), `pnpm build` 통과. 바인딩은 `cargo run -p talkloft-app --example export_bindings` 로 다시 만들었다.
- `scripts/check-forbidden-deps.sh` 통과(platform 에 `plist` 를 더했다).
- 새 `#[cfg(target_os = "macos")]` 블록은 `talkloft_platform::installed_apps` 하나다. 블록 밖에서만 쓰이는 변수·가져오기는 없다(`standard_folders`·`read_apps` 는 `pub`). Windows·Linux 판정은 CI 에 맡긴다.

### 구분력

프로덕션 코드를 하나씩 되돌리고 관련 시험을 `--no-fail-fast` 로 돌려 실패하는지 봤다. 되돌린 것 38가지 모두 하나 이상의 시험이 실패했다. 처음 돌렸을 때 「설치 앱 이름 맞추기를 대소문자 구분으로 바꿈」은 실패하지 않아, 7단계 시험의 번들 ID 하나를 대문자로 바꿔 시험을 보강한 뒤 실패를 확인했다.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| 프로필 키 쓰기 무시 | `profile_keys_are_set_and_removed_inside_one_profile` |
| 전용 단축키가 맵을 통째로 덮음 | `profile_hotkey_keeps_the_other_half` |
| 지우기가 `default` 를 남김 | `profiles_are_added_removed_and_moved_by_id`, `profiles_can_be_removed_recreated_and_reordered`, `deleting_the_default_profile_clears_default_in_the_same_write` |
| 옮기기 무시 | 위 둘과 `moving_and_defaulting_change_only_the_order_and_default` |
| 같은 모델 제공자를 다시 쓰지 않음 | `profile_stt_model_reuses_or_creates_a_local_provider`, `stt_model_pick_reuses_or_creates_a_provider` |
| 제공자를 만들지 않음 | 위 둘과 `a_profile_model_pick_writes_both_parts_in_one_transaction`, `model_ready_is_filled_only_for_catalog_models` |
| `Batch` 가 반쯤 얹힘 | `a_batch_applies_all_or_nothing` |
| 앱 이름에서 `CFBundleDisplayName` 무시 / 하위 폴더 안 읽음 / 번들 ID 중복 남김 / XML 만 읽음 / `~/Applications` 빠짐 / `Debug` 가 이름을 냄 | `names_fall_back_…`, `one_level_of_subfolders_…`(둘), `binary_info_plists_are_read`, `standard_folders_are_the_five_in_the_design`, `debug_hides_names_and_ids` |
| 화면: 기본 표시 틀림 / `[]` 체인을 「따름」으로 봄 / 남은 덮어쓰기 안 모음 | `view_shows_the_default_profiles_as_stored`, `llm_method_of_a_profile`, `hotkey_overrides_are_shown_and_cleared_from_this_device` |
| 빈 `id` 를 거르지 않음 / 복제가 `hotkey` 를 남김 / 「기본 프로필로」 무시 / 빈 이름을 지우지 않음 | `create_refuses_…`, `duplicate_copies_…`, `moving_and_defaulting_…`, `each_field_writes_one_key_of_one_profile` |
| 편집 `Debug` 가 지시문·정규식을 냄 | `edit_debug_hides_instructions_and_patterns` |
| 빈 붙여넣기 키 / 입력 키 단축키 / 중복 앱을 화면에서 거르지 않음 | `write_path_validation_…`, `profile_hotkey_uses_the_recorder_rules`, `apps_and_window_titles_are_added_and_removed` |
| 체인 방식이 `enabled` 를 남김 / 다른 모델 안내 안 함 / 양자화를 보지 않음 / `model_ready` 안 채움 | `llm_method_writes_chain_and_enabled`, `stt_model_pick_…`, `a_quant_the_model_lacks_…`, `model_ready_…` |
| 7단계가 같은 값도 씀 / 없는 프로필을 화면에서 거르지 않음 | `step_seven_writes_only_the_enabled_key_…`, `step_seven_refuses_a_profile_that_is_gone` |
| UI: 「따름」 판정 안 함 / 설치 앱 대소문자 구분 / 기본 프로필 확인 문장 빠짐 / 다른 언어를 고르기 값으로 봄 / 고른 앱을 목록에 남김 / 사용자 지정 모델을 「따름」으로 / 7단계가 순서에 없음 / 프로필 경로 모름 | `screen.test.ts`·`logic.test.ts` 의 해당 시험 |

`profile_edits_are_not_recorded` 는 새 코드가 아니라 기존 `Edit::recorded`(화면 쓰기는 기록하지 않음)를 프로필 쓰기에 대해 다시 본다. 새 코드를 되돌려 깨지는 자리가 없다.

## 리뷰 반영

리뷰(「고친 뒤 병합」)의 지적을 커밋 `3acfa13` 에서 고쳤다.

| 지적 | 고친 것 |
| --- | --- |
| [중요] 화면의 양자화 검사와 쓰기 경로의 제공자 생성이 다른 양자화를 봤다(`stt.default` 가 `model_path` 인데 `quant: BF16` 이 남아 있으면 화면은 카탈로그 기본으로 검사하고 쓰기는 BF16 을 복사) | `Settings::profile_model_quant` 하나가 「새 제공자에 쓸 양자화」를 정한다: `stt.default` 제공자가 카탈로그 모델(`model_path` 없음)이고 `quant` 를 적었으면 그 값, 아니면 `None`(카탈로그 기본). 파일 제공자의 `quant` 는 그 파일의 것이라 다른 모델에 옮기지 않는다. 화면이 이 값으로 카탈로그를 검사하고 **그 값을 `Change::SetProfileSttModel { quant }` 에 실어** 쓰기 경로가 같은 값으로 찾고 만든다. 함수만 같게 하고 쓰기 경로가 잠금 안에서 다시 계산하면, 화면을 연 뒤 CLI 가 `stt.default` 를 바꿨을 때 검사하지 않은 양자화가 저장될 수 있어 값으로 실었다(「무엇을 바꾸는가」 원칙의 예외가 아니라 「검사한 이 양자화로」가 바꿀 것의 내용이다). `device` 는 그대로 `stt.default` 에서 옮긴다 |
| [사소] `Option` 양자화 비교 시험 없음 | `(None, Some)`·`(Some, None)` 을 각각 같은 것으로 바꾸면 실패하는 시험 |
| [사소] 「정리 안 함」 → 「따름」 시험 없음 | 정리 방식 시험에 두 단계를 더했다(`llm.enabled` 가 남으면 실패) |
| [사소] `parts_of(SetProfileSttModel)` 을 지키는 시험 없음 | 기록하는 쓰기(에이전트 적용)로 고른 뒤 되돌리면 두 몫이 다 돌아오는지 본다(기록의 `kinds` 가 `config`·`profiles`) |
| [사소] 앱·창 제목 목록을 트랜잭션 밖 값으로 통째로 쓰고, 창 제목은 화면 자리로 뺐다 | `Change::AddProfileListItem`·`RemoveProfileListItem`(값 하나 더하기·빼기, 이미 있으면·없으면 그대로, 비게 된 목록과 `match` 는 지운다, 목록이 아니면 `EditError::NotAList`). 화면의 `remove_window_title` 은 `index` 대신 `pattern` 을 받는다(바인딩 다시 만듦). 번들 ID 의 대소문자 무시 중복 거부는 화면 단계에 그대로 두고, 바꿀 것은 같은 문자열만 같은 값으로 본다 — 창 제목 정규식은 대소문자가 뜻을 바꾸므로 한 규칙으로 두었다. 창 제목은 같은 정규식을 두 번 더해도 하나만 남는다 |
| [사소] `start_download_of` 주석과 판정이 달랐다 | 같은 파일을 이미 받는 중이면 `busy_is_error` 여도 오류 없이 그대로 둔다(단추를 두 번 눌러도 이어진다). 다른 파일이면 프로필 단추만 `ModelDownloadBusy`. 판정은 `model_setup::when_downloading` 이고 `DownloadJob` 이 받는 파일을 안다 |
| 판단 기록 | 하위 폴더 한 단계 읽기를 「원본과 다르게 한 것」으로 옮겼다 |

검증: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음. `cargo test --workspace --no-fail-fast` 63개 바이너리에서 통과 1311, 실패 0, 무시 55(새 시험 7개: config 3, runtime 1, 앱 화면 2, 받기 판정 1. 「정리 안 함 → 따름」은 기존 시험에 더했다). UI `pnpm typecheck`·`pnpm lint` 통과, `pnpm test` 86개 통과.

구분력(되돌린 것 → 실패한 시험):

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| 만드는 제공자가 실은 양자화 대신 `stt.default` 의 `quant` 를 복사 | `the_quant_for_a_new_profile_provider_ignores_a_file_providers_quant`, `a_provider_is_reused_only_when_both_quants_are_absent_or_equal`, `a_file_default_providers_quant_is_neither_checked_nor_copied` |
| `profile_model_quant` 가 `model_path` 를 보지 않음 | `the_quant_for_a_new_profile_provider_…`, `a_file_default_providers_quant_…` |
| 양자화 `(None, Some)` 을 같다고 봄 / `(Some, None)` 을 같다고 봄 | `a_provider_is_reused_only_when_both_quants_are_absent_or_equal`(각각) |
| 「따름」이 `llm.chain` 만 지움 | `llm_method_writes_chain_and_enabled` |
| `parts_of(SetProfileSttModel)` 이 `profiles` 하나 | `undoing_a_recorded_profile_model_pick_restores_both_parts` |
| 더하기가 이미 있는 값도 더함 / 빼기가 빈 목록을 남김 | `profile_list_items_are_added_and_removed_by_value`(각각) |
| 화면의 앱 더하기·빼기가 화면 값으로 목록을 통째로 씀 | `list_fields_build_on_the_list_read_inside_the_write`(각각) |
| 같은 파일을 받는 중에도 프로필 단추가 `ModelDownloadBusy` | `a_second_download_request_while_one_runs` |

## 남은 것

- 실제 앱 확인(코디네이터·사용자): [수동 확인 절차](../../guides/manual-check.md) 「설정 화면 (프로필)」·「첫 실행 안내 7단계」.
- 「받기」 진행 문구는 `model-download` 이벤트를 그대로 보여, 다른 화면에서 시작한 기본 모델 받기의 진행도 프로필 칸에 보인다.
- 창 제목 정규식은 더하기·빼기만 있다. 고치려면 빼고 다시 더한다.
- 고른 프로필은 경로에 남지 않는다(화면을 다시 열면 첫 프로필이다).
- D-49 「확인할 것」의 `dev` 평가(고른 조합이 `eval/reports/final-dev-rt.md` 보다 나빠지지 않았는지)는 하지 않았다.

## 병합 판정 (코디네이터)

- 재리뷰(opencode) 판정 「병합 가능」. 리뷰어가 다시 돌린 검증: `cargo test --workspace --no-fail-fast` 통과 1311·실패 0·무시 55, UI `pnpm test` 86, fmt·clippy 깨끗. 구분력 실증 4건 모두 의도한 시험이 실패했다.
- 파일 기본 제공자의 양자화 규칙은 [D-50](../../adr/d-50-profile-stt-quant-from-file-default.md)으로 남겼다(위 「원본과 다르게 한 것」).
- 재리뷰의 사소 지적 셋은 이월한다:
    - 같은 창 제목 정규식을 다시 더하면 알림 없이 그대로다(앱은 「이미 있는 앱이다」로 거부). 같은 문자열이면 거부해 맞춘다.
    - 화면은 번들 ID 중복을 대소문자 무시로 거부하지만 `AddProfileListItem`은 대소문자까지 같아야 같은 것으로 본다. 화면을 연 사이 CLI가 대소문자만 다른 ID를 넣는 경합에서만 둘이 생긴다.
    - `Settings::profile_model_quant`가 `model_path: null`도 파일 제공자로 본다(`contains_key`). 파싱된 설정은 `null`을 없음으로 본다. 값이 `null`이 아닌지까지 본다.

## D-47 dev 평가

[D-47](../../adr/d-47-feature-first-roadmap.md)·D-49 「확인할 것」. 검증 워커가 기준 실행(`final-dev-rt`)의 설정 스냅숏을 몫 파일로 꺼내 같은 조합(STT `local-qwen`, 체인 `anthropic-fast → lm-gemma4e4b`, realtime, dev 40발화, 같은 길이 비율 기준)으로 돌렸다. 결과 [eval/reports/profiles-dev-rt.md](../../../eval/reports/profiles-dev-rt.md).

| 지표 | final-dev-rt | profiles-dev-rt |
| --- | --- | --- |
| 최종 CER | 31.3% | 30.2% |
| 영어 용어 정확도 (최종) | 56.8% | 56.8% |
| 말투 등급 유지율 | 72.1% | 75.4% |
| 과잉 복원율 | 0.0% | 0.0% |
| 꼬리 지연 p50 / p90 (정상 경로) | 1177 / 1667 ms | 1096 / 1453 ms |
| 폴백 비율 | 5.0% | 5.0% |

판정: 나빠지지 않았다. STT 결과는 40발화 모두 같고, 바뀐 9발화는 LLM 응답만 달랐다(정리·프롬프트 코드는 기준 뒤 바뀌지 않았다). 그래서 차이는 LLM 응답의 흔들림이다.

- 기준 실행은 `--guard-min-term-chars 100`을 줬는데 이 옵션은 D-45(`5764b60`)에서 없어졌다. 새 실행은 D-45 동작(사전 용어 손실만 셈)이라 출력 검사 분모가 36에서 34로 바뀌었다.
- 이월: 새 실행의 `fix-003`은 `anthropic` 시도가 `invalid_output`인데 그 발화의 `run.llm.guard`가 비어 「출력 검사에 걸림」에 세지 않았다. 평가 보고의 집계 구멍일 수 있다(이번 변경과 무관). 따로 본다.

## 실제 앱 확인 (2026-11-02)

main `f2baede` 개발 빌드(같은 Developer ID 인증서). 사용자가 자리를 비운 동안 코디네이터가 Orca computer-use(백그라운드 클릭)와 System Events 키 보내기로 했다. 키는 보내기 직전마다 맨 앞 앱을 확인했다. 받아쓰기는 `say -v Yuna` 음성을 스피커로 틀어 내장 마이크로 받았다. 저장값은 `talkloft settings export`, 받아쓰기는 앱 로그와 `talkloft traces show`로 봤다. 확인 전 설정을 내보내 두었다가 끝난 뒤 가져오기로 되돌렸고, 세 몫 모두 확인 전과 같다.

| 수동 확인 행 | 결과 |
| --- | --- |
| 설정 화면 (프로필) — 목록 | 통과. 「앱 매칭은 위에서부터…」 줄, `slack` 만들기(목록 끝), 빈 id·같은 id 칸 옆 오류, `messenger` 복제(`messenger2`에 `name`·`hotkey` 없음), ↑로 옮긴 순서가 내보내기에 반영, 기본 프로필 지우기 확인 문구(D-49 문장)와 「그만두기」 |
| — 대상 앱 | 통과. 「설치된 앱에서 더하기」에 이 기기의 앱 이름, Slack을 고르면 번들 ID 저장, 직접 입력, 설치된 번들 ID는 앱 이름(TextEdit)으로 보임, 빼기 |
| — 전용 단축키 | 통과. 글자 키 하나는 「저장하지 않았어요 … 늘 등록되는…」으로 거부, `ctrl+option+k` 저장. 그 키로 TextEdit 에서 녹음하면 알약이 「테스트 프로필 · 단축키」이고 로그 `profile="slack"` |
| — STT 모델 | 통과. Whisper Small을 고르면 「첫 조각이 늦어져요」, 받은 모델이라 「받기」 없음, `local-whisper-small`(기본 제공자의 `quant`·`device`)이 생기고 프로필이 가리킴. 그 프로필 받아쓰기의 트레이스 STT 모델이 `whisper-small`. `messenger2`에서 같은 모델을 골라도 제공자가 늘지 않음 |
| — 정리 방식 | 통과. 「로컬만」: 로컬 정리가 되어 군말이 빠짐(꼬리 지연 1,478 ms). 「정리 안 함」: `llm skipped reason="disabled"`, 원문 그대로 |
| 첫 실행 안내 7단계 | 통과. 6단계 다음 7단계, 프로필마다 켜짐·기본·맞는 설치 앱·전용 단축키. `document` 끄기 → `enabled: false`, 다시 켜기 → `enabled: true`. 화면 변경은 `settings history`에 없음. 「다음」 뒤 `onboarding.json`에 `profiles: done` |

보지 못한 것:

- `right_option`(기본 녹음 키)으로 녹음해 앱 매칭으로 프로필이 골라지는 것. 수정 키 하나만 누르는 것은 스크립트 키로 만들어지지 않아 단축키 감시가 받지 않았다. 앱 매칭은 1단계 수동 확인에서 본 경로라 전용 단축키로 대신했다.
- 「이 기기에 맞는 앱이 없어요」(모든 프로필에 설치된 앱이 있었다), 7단계 「그대로 뒀어요」(체크 상자로는 지금 값과 같은 값을 고를 수 없다), 「이 기기 덮어쓰기 지우기」.

찾은 것:

1. **다른 앱을 앞으로 띄우면 설정 창이 사라진다.** 트레이로 설정 창을 열고 TextEdit 을 앞으로 띄우면 창이 화면에 없고 System Events 의 창 수가 0이다. 트레이로 다시 열면 그 자리에 다시 보인다. 이번 변경 전부터 있었는지 모른다(D-38 Accessory 정책과 관련 있을 수 있다). 사용자 확인 뒤 따로 본다.
2. **로컬 LLM 모델이 내려가 있으면 첫 정리들이 모두 원문으로 간다.** LM Studio가 모델을 내려 둔 상태에서는 첫 요청이 모델을 올리느라 8.4초 걸렸고, 앱의 2초 제한(`timeout_ms`)에 매번 끊겨 두 번 연속 원문이 입력됐다. 직접 한 번 요청해 모델이 올라간 뒤에는 1.3초에 정리됐다. 코드 결함은 아니고, 로컬 서버의 모델 자동 내림(TTL)과 시간 제한의 조합이다. 정확도 작업이나 순서 3 전에 안내(「로컬 서버에서 모델을 올려 두세요」)나 준비 운전을 둘지 정한다.
3. 7단계에서 껐다 다시 켠 프로필에는 `enabled: true`가 남는다(처음 값은 키 없음). 판단 기록 「브리프에 없던 판단」에 적힌 의도대로지만, 앱 기본값과 같은 값을 굳히지 않는다는 다시 실행 규칙의 취지와는 어긋난다. 켤 때 키를 지우는 쪽으로 바꿀지 이월한다.
