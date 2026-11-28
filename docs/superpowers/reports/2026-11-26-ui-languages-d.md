# D-70 작업 D(백엔드 칸 거절을 코드로) 판단 기록

[D-70](../../adr/d-70-desktop-ui-languages.md) 「구현 나누기」의 D 와 「백엔드는 문장 대신 구조를 넘긴다」를 구현하며 내린 판단을 남긴다. 사용자 결정 4(a)대로 **화면에서 직접 고치는 칸의 거절만** 코드를 달고, YAML 가져오기 진단과 그 밖의 설정 검증 진단은 한국어 문장 그대로 둔다. 사전 틀은 [작업 A 판단 기록](2026-11-26-ui-languages-a.md) 「틀의 모양」을 따른다.

## 모양

```mermaid
flowchart LR
    R[셸의 칸 거절<br/>change_for · profile_change · speech_change · picks] -->|FieldError.code| U[screen.ts fieldErrorMessage]
    D[설정 검증 진단 · EditError] -->|code: null, message| U
    U -->|코드 있음| S[i18n/ko·en fieldErrors]
    U -->|코드 없음| M[셸의 한국어 문장 그대로]
```

- `FieldError`(`apps/desktop/src-tauri/src/settings_screen.rs`)에 `code: Option<FieldErrorCode>` 를 더했다. `FieldErrorCode`(`settings_screen/field_error.rs`)는 `Notice`·`ModelProblem` 처럼 `kind` 꼬리표와 값(사용자가 적은 값, `id`, 모델 이름)만 싣는 열거형이다.
- `message` 는 지우지 않는다. 코드가 있으면 `FieldErrorCode::message()` 가 만든 문장이고, 이 문장은 **코드를 달기 전의 한국어 문장 그대로**다. 문장이 다른 크레이트에 있던 까닭(`KeysError`·`ModelProblem`·`talkloft_llm::BuildError::InvalidBaseUrl`·D-36 의 단축키 거절 두 문장)은 그 크레이트의 `Display`·상수를 그대로 부른다 — 문장의 원본이 한 곳에 남는다. 기존 시험의 한국어 문장 확인(`rejected(...)` 의 「몫: 키 경로: 이유」 줄들)이 바꾸지 않고 통과한 것이 그 근거다.
- 생성자는 둘로 갈랐다: `FieldError::coded(part, path, code)`·`FieldError::config(path, code)` 는 코드를 달고, `FieldError::new(part, path, message)` 는 코드 없이 문장만 싣는다(`from_diagnostics`·`from_edit` 와 두 문장 밖의 `record_key_refusal`·`catalog_target` 오류). 그래서 칸 거절 자리에서 문장 글자를 직접 넘길 길이 없다.
- `settings_screen::llm::model_name`·`base_url` 은 `Result<String, FieldErrorCode>` 를 돌려준다(설정 화면·원격 STT·설정 도우미가 같이 쓴다).
- UI 는 `settings/screen.ts` 의 `fieldErrorMessage(error)` 로 읽는다: 코드가 있으면 지금 언어의 사전 문장, 없으면 `message`. `fieldErrorText`(칸 옆 한 줄)·`profilesLogic.ts` 의 `dialogErrors`(이름·`id` 칸)·`PlaygroundSave.tsx` 의 진단 줄이 이것을 쓴다.
- 사전은 `i18n/ko/fieldErrors.ts`·`i18n/en/fieldErrors.ts`(`fieldErrors` 영역)다. 키는 `kind` 이고 `ko/` 는 `satisfies { [K in FieldErrorCode["kind"]]: unknown }` 로 바인딩의 `kind` 가 다 있는지, `en/` 은 `satisfies Messages["fieldErrors"]` 로 같은 꼴인지 `tsc` 가 본다. 값을 싣는 코드는 `fieldErrorCodeText` 의 `switch` 에서 꺼내고, 값 없는 코드는 `default` 에서 글자로 읽는다 — 값 있는 코드의 `case` 를 빠뜨리면 `default` 로 함수가 와 `tsc` 가 막는다(확인함). `as Record` 는 쓰지 않았다.
- `bindings.ts` 는 `cargo run -p talkloft-app --example export_bindings` 로 다시 만들었다.

## 범위

코드를 단 자리:

- 설정 화면 `settings_screen::change_for`(단축키·녹음 방식·입력 장치·카탈로그 모델·받아쓰기 언어·사전 용어·치환 규칙·정리 모델·로컬 서버·타이핑 속도·화면 언어), `model_file_change`. A 가 넘긴 `SetUiLanguage` 거절(「모르는 화면 언어」)도 여기다.
- 프로필 화면 `settings_screen::profiles::profile_change` 의 `refuse` 전부.
- 원격 STT 칸 `settings_screen::stt::speech_change`(D-73 으로 병합된 기본 설정 「음성 인식」의 원격 서버 칸). 같은 규칙이라 함께 했다.
- 설정 도우미 `onboarding::picks::decide` 의 `Refuse` 전부.

코드를 달지 않은 자리와 까닭:

| 자리 | 까닭 |
| --- | --- |
| `FieldError::from_diagnostics`(설정 검증 진단, 가져오기·쓰기 경로) | 결정 4(a): 진단 100개 남짓은 한국어 그대로. 키 경로가 함께 보인다 |
| `FieldError::from_edit`(`EditError`) | 쓰기 경로가 바꿀 것을 얹지 못한 것으로, 화면 칸의 거절이 아니라 설정 상태의 충돌이다 |
| 저장 뒤 경고 `written_warnings`(`Saved.warnings`·`PickOutcome::Saved.warnings`·플레이그라운드 저장의 `warnings`) | 반영 진단(사전 중복·정규식 컴파일 실패)과 반영 실패 사유다. 설정 검증 진단과 같은 몫 |
| 플레이그라운드 「프로필로 저장」 거절 `PlaygroundSaveRefusal`, 회귀 확인 경고 `PlaygroundCheckWarning` | 이미 `reason`·`code` 로 넘기고 B 가 사전(`playground.save.refusals`·`warnings`)으로 옮겼다. B 기록의 「플레이그라운드 경고가 아직 한국어」는 그 안의 `FieldError` 목록(설정 검증 진단)을 말한 것으로 보았고, 그 목록은 위 첫 줄대로 한국어다. `PlaygroundSave.tsx` 의 진단 줄은 `fieldErrorMessage` 로 바꿔 코드가 오면 번역되게만 했다 |
| 「동기화」 화면(D-71 C, `sync.rs`) | 칸 거절이 없다. 오류는 이미 `CommandReason::Sync { problem }` 코드이고, 보류 사유 줄은 설정 검증 진단이다 |
| `record_key_refusal` 이 두 문장 밖의 문장을 줄 때, `catalog_target` 이 `UnknownModel`·`UnknownQuant` 밖을 줄 때 | 지금은 일어나지 않는다. 일어나면 문장만 실어 한국어로 보인다(`hotkey_refusal`·`model_refusal`) |
| 설정 도우미 `low_spec_model` 이 없을 때(「카탈로그에 저사양 모델이 없다」) | 칸 거절이 아니라 내부 오류(`CommandError::Internal`)다 |
| 로그·CLI·트레이스 | D-70 범위 밖. `message` 를 그대로 둬 로그와 시험이 보는 문장은 같다 |

`crates/config` 는 `hotkey.rs` 의 `TYPING_KEY_REFUSAL`·`MOUSE_BUTTON_REFUSAL` 두 상수를 `pub` 으로 연 것만 바꿨다. `FieldError` 는 `crates/config` 가 아니라 셸에 있어서 브리프의 「`crates/config` 의 `FieldError`」 자리는 고칠 것이 없었다. `record_key_refusal` 은 `&'static str` 를 돌려주므로 셸이 이 두 상수와 견줘 코드를 고른다(크레이트 쪽 반환형을 바꾸면 `crates/platform`·설정 검증까지 고쳐야 해 경계를 넘는다).

## code 목록과 문구

한국어는 셸 문장과 글자 그대로 같다(「~다」체. D-68 의 「~어요」체로 다시 쓰지 않았다 — 「한국어 화면의 문구가 지금과 같아야 한다」). 영어는 작성자가 썼고 같은 무게의 짧은 문장이다. 값은 `` `x` `` 로 보인다.

| `kind` | 값 | 한국어 | 영어 |
| --- | --- | --- | --- |
| `keys_empty` | | 단축키 표기가 비었다 | The shortcut is empty |
| `keys_empty_part` | | `+`로 나눈 단축키 표기에 빈 칸이 있다 | The shortcut has an empty part between `+` signs |
| `keys_fn_unsupported` | | `fn` 키는 macOS에서만 쓸 수 있다 | The `fn` key works only on macOS |
| `keys_unknown` | `notation` | handy-keys가 읽지 못하는 단축키 표기다: x | This shortcut isn't recognized: x |
| `typing_key` | | 수정 키(ctrl·option·cmd 등. shift 만으로는 안 된다) 없이 누르는 키는 F 키만 늘 등록되는 단축키로 쓸 수 있다. 그 키를 어느 앱에서도 칠 수 없게 되기 때문이다. 수정 키와 함께 쓴다 | Without a modifier key (ctrl, option, cmd, etc.; shift alone doesn't count), only F keys can be always-on shortcuts, because the key could no longer be typed in any app. Use it with a modifier key |
| `mouse_button` | | 마우스 왼쪽·오른쪽 단추는 수정 키(ctrl·option·cmd 등. shift 만으로는 안 된다) 없이 늘 등록되는 단축키로 쓸 수 없다 | The left and right mouse buttons can't be always-on shortcuts without a modifier key (ctrl, option, cmd, etc.; shift alone doesn't count) |
| `unknown_hotkey_mode` | `value` | 모르는 방식 `x` | Unknown mode `x` |
| `unknown_value` | `value` | 모르는 값 `x` | Unknown value `x` |
| `input_device_empty` | | 장치 이름이 비었다 | The device name is empty |
| `unknown_model` | `model` | 모델 `x` 은 카탈로그에 없다 | Model `x` isn't in the catalog |
| `unknown_quant` | `model`, `quant` | 모델 `x` 에 양자화 `q` 가 없다 | Model `x` has no quantization `q` |
| `language_not_pickable` | `value` | 화면에서 고를 수 없는 언어 `x` | Language `x` can't be picked here |
| `term_empty` | | 빈 용어는 더하지 않는다 | Empty terms aren't added |
| `match_empty` | | `match` 가 비었다 | `match` is empty |
| `model_empty` | | 모델 이름이 비었다 | The model name is empty |
| `url_empty` | | 주소가 비었다 | The address is empty |
| `url_invalid` | | base_url 이 올바른 http(s) 주소가 아니다 | The address must start with http:// or https:// and include a host |
| `typing_cpm_zero` | | 타이핑 속도는 1 이상이어야 한다 | Typing speed must be 1 or more |
| `unknown_ui_language` | `value` | 모르는 화면 언어 `x` | Unknown display language `x` |
| `path_not_absolute` | | 절대 경로만 쓴다 | Only absolute paths are allowed |
| `no_remote_server` | | 원격 서버 주소와 모델을 먼저 저장한다 | Save the remote server address and model first |
| `profile_no_remote_server` | | 설정 화면의 음성 인식(STT) 방식에서 원격 서버를 먼저 저장한다 | Save a remote server first in General › Speech Recognition |
| `name_empty` | | 이름이 비었다 | The name is empty |
| `id_empty` | | `id` 가 비었다 | `id` is empty |
| `id_taken` | `id` | `x` 는 이미 있는 프로필이나 남은 이 기기 단축키 덮어쓰기와 겹친다(대소문자 무시) | `x` matches an existing profile or a leftover per-device shortcut override (case-insensitive) |
| `copy_source_missing` | | 복제할 프로필이 없다 | The profile to duplicate doesn't exist |
| `profile_missing` | `id` | `x` 프로필이 없다 | Profile `x` doesn't exist |
| `profile_gone` | | 고치려는 프로필이 없다(다른 곳에서 지웠을 수 있다) | The profile to change doesn't exist (it may have been deleted elsewhere) |
| `bundle_empty` | | 번들 ID 가 비었다 | The bundle ID is empty |
| `app_exists` | | 이미 있는 앱이다 | This app is already added |
| `title_pattern_empty` | | 정규식이 비었다 | The regex is empty |
| `title_pattern_exists` | | 이미 있는 정규식이다 | This regex is already added |
| `paste_keys_empty` | | 붙여넣기 키가 비었다 | The paste keys are empty |

원격 서버가 없을 때의 문장이 둘(`no_remote_server`·`profile_no_remote_server`)인 것은 셸에 이미 두 상수가 있었기 때문이다 — 프로필 화면은 기본 설정 화면으로 가라고 말한다.

## 시험

- 셸 `settings_screen::field_error::tests`: 코드마다 문장이 코드를 달기 전과 같은지(값이 있는 것·다른 크레이트에서 온 것 위주로 10개), D-36 거절 두 문장이 제 코드로 가는지와 `typing_key_refusal` 의 문장과 같은지.
- 셸 `settings_screen::tests::screen_refusals_carry_a_code_and_validation_diagnostics_do_not`: 화면 언어·입력 키 단축키·읽지 못하는 단축키·로컬 서버 주소 거절이 코드를 싣고, 단축키 겹침(설정 검증 진단)은 코드가 없다. `rejections_are_structured_by_part_key_path_and_message` 의 직렬화 꼴에 `code` 를 더했다.
- UI `settings/screen.test.ts` 「칸 거절 코드」: 위 셸 시험과 같은 표로 한국어 사전이 셸 문장과 같은지, 영어 화면이 영어인지, 코드 없는 진단은 영어 화면에서도 셸 문장 그대로인지.
- 구분력: `FieldError::coded` 가 코드를 버리게 되돌리면 셸 시험 둘이, `fieldErrorMessage` 가 늘 `message` 를 돌려주게 되돌리면 UI 시험이 실패했다. `fieldErrorCodeText` 의 `case` 하나를 빼거나 `en/fieldErrors.ts` 의 키 하나를 빼면 `tsc` 가 실패했다.

## 사람이 확인할 것

- 영어 문구 훑기(D-70 결정 6). 파일은 `apps/desktop/ui/src/i18n/en/fieldErrors.ts`.
- 가장 긴 거절(`typing_key`·`mouse_button`)이 칸 옆 오류 줄에서 어떻게 접히는지 영어 화면으로 본다(실제 앱 확인은 하지 않았다).

## 리뷰 반영

리뷰 판정은 「병합」이고 사소 지적 셋을 모두 반영했다. 위 표의 영어 열은 반영한 뒤의 문장이다.

### 한국어 사전을 33개 모두 셸 문장과 대조한다

- 전에는 셸 시험이 10개, UI 시험이 12개만 봐서 `ko/fieldErrors.ts` 의 `input_device_empty` 를 바꿔도 통과했다.
- 셸 시험 `field_error::tests::shell_sentences_match_the_committed_list` 가 변형마다 하나씩(값은 `x`, 양자화는 `q8`) 만든 33개 코드의 `message()` 를 `apps/desktop/ui/src/i18n/ko/fieldErrors.shell.json` 과 대조한다. 셸 문장을 일부러 바꿨으면 `TALKLOFT_WRITE_FIELD_ERRORS=1 cargo test -p talkloft-app field_error` 로 파일을 다시 쓴다.
- UI 시험 「칸 거절 코드: 한국어 사전은 33개 모두 셸 문장과 같다」 가 그 파일을 읽어 한국어 화면의 `fieldErrorMessage` 33개를 대조하고, 파일의 `kind` 집합이 한국어 사전 키와 같은지 본다. 사전 키는 `satisfies Kinds` 로 `FieldErrorCode` 의 `kind` 전부이므로, 변형을 더하고 셸 목록(`every_code`)에 넣지 않으면 이 시험이 실패한다.
- 두 표를 33줄씩 늘리는 쪽은 두 표가 서로 같은지 아무것도 보지 않아 버렸다. 파일 하나를 두 시험이 함께 보면 셸 문장과 한국어 사전이 기계로 이어진다.
- 커밋된 파일의 문장은 코드를 달기 전 셸 문장 그대로다(리뷰어의 기계 대조와 같은 33개).
- 구분력(커밋 뒤 되돌리고 `git checkout HEAD --` 로 복구, `git status` 깨끗):

| 되돌림 | 결과 |
| --- | --- |
| `ko/fieldErrors.ts` 의 `input_device_empty` 를 「장치 이름이 없다」로 | UI 시험 1개 실패(344/1) |
| 셸 `InputDeviceEmpty` 문장을 「장치 이름이 없다」로 | 셸 시험 `shell_sentences_match_the_committed_list` 실패 |
| `fieldErrors.shell.json` 에서 마지막 항목을 빼기 | UI 시험 1개 실패(kind 집합 불일치) |

### 영어 화면 이름과 맞춘다

- `profile_no_remote_server` 를 「Save a remote server first in General › Speech Recognition」 으로 고쳤다. 사이드바 이름 `en/settings/frame.ts` 의 `nav.settings`(General)와 탭 이름 `en/settings/prefs.ts` 의 `tabs.speech`(Speech Recognition)이다. `›` 꼴은 `en/settings/home.ts` 의 「General › Input」 과 같다.
- `en/fieldErrors.ts` 에서 화면 이름을 부르는 문장은 이것 하나다.
- 칸 거절 밖에서 화면 이름을 부르는 영어 문장도 훑었다. `en/settings/onboarding.ts` 의 「under Cleanup method in the settings」 는 실제 칸 이름(`prefs.cleanup.cleanupMethod`)과 같고, 「in the settings」 는 화면 이름이 아니라 설정 창 전체를 가리켜 이번 범위(작업 D)에서 고치지 않았다. `en/errors.ts` 의 `vad.backend` 문장은 키 이름을 부르는 것이라 아래 구현 용어 쪽 몫이고, 칸 거절이 아니어서 이번 범위 밖이다.

### 영어 문구의 구현 용어를 사람이 읽는 말로 바꾼다(D-68 「구현 용어는 자세히로」)

- `keys_unknown`: 「This shortcut isn't recognized: x」(라이브러리 이름 handy-keys 를 뺐다).
- `url_invalid`: 「The address must start with http:// or https:// and include a host」(키 이름 `base_url` 을 뺐다).
- `en/fieldErrors.ts` 의 나머지 33개도 훑었다. `match_empty`(`` `match` is empty``)·`id_empty`(`` `id` is empty``)는 키 이름이지만 칸 옆 오류 줄이 이미 키 경로를 앞에 붙이고(`fieldErrorText`), 프로필 화면의 칸 이름을 따로 정하는 것은 이번 범위가 아니라 두었다. 사람이 영어 문구를 훑을 때 함께 본다.
- 한국어는 코드를 달기 전과 글자까지 같아야 하므로 고치지 않았다. 같은 노출이 남아 있다: `keys_unknown`(「handy-keys가 읽지 못하는 단축키 표기다」), `url_invalid`(「base_url 이 …」), `match_empty`·`id_empty`, 그리고 화면 이름이 어긋난 `profile_no_remote_server`(「설정 화면의 음성 인식(STT) 방식」 — 실제 이름은 「기본 설정」 › 「음성 인식」). 한국어 문장을 고치는 것은 셸 문장·`fieldErrors.shell.json` 과 함께 고치는 별도 작업이다.

### 검증(main `e7d395f` 위로 rebase 한 뒤)

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: 통과.
- `cargo test --workspace --no-fail-fast`: 통과 2184, 실패 0, 무시 57(결과 줄 98개).
- `pnpm --filter talkloft-ui typecheck`·`lint`·`test`·`build`: 모두 exit 0. UI 시험 345 통과, 0 실패(새 시험 1개).
- `cargo run -p talkloft-app --example export_bindings`: `bindings.ts` diff 없음.
