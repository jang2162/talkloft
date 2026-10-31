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
- **설치된 앱의 하위 폴더는 한 단계까지만 본다**(`/Applications/<회사>/<앱>.app`). `/Applications/Utilities` 처럼 목록에 있는 폴더를 두 번 읽어도 번들 ID 로 하나만 남긴다.
- 설정 화면 「정리 방식」의 프로필 줄 아래 안내를 「프로필에서 고쳐요」 링크로 바꿨고, 「기본 설정」 끝의 안내도 프로필을 가리키게 했다.
- [첫 실행 안내](../../guides/design/onboarding.md) 「1단계 범위」 끝 문장을 지금 상태(7단계를 더했다)로 고쳤다.

## 원본과 다르게 한 것

없다. D-50 후보로 물을 것은 생기지 않았다.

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

## 남은 것

- 실제 앱 확인(코디네이터·사용자): [수동 확인 절차](../../guides/manual-check.md) 「설정 화면 (프로필)」·「첫 실행 안내 7단계」.
- 「받기」 진행 문구는 `model-download` 이벤트를 그대로 보여, 다른 화면에서 시작한 기본 모델 받기의 진행도 프로필 칸에 보인다.
- 창 제목 정규식은 더하기·빼기만 있다. 고치려면 빼고 다시 더한다.
- 고른 프로필은 경로에 남지 않는다(화면을 다시 열면 첫 프로필이다).
- D-49 「확인할 것」의 `dev` 평가(고른 조합이 `eval/reports/final-dev-rt.md` 보다 나빠지지 않았는지)는 하지 않았다.
