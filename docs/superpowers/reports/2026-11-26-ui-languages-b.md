# D-70 작업 B(설정 창 나머지 화면) 판단 기록

[D-70](../../adr/d-70-desktop-ui-languages.md) 「구현 나누기」의 B 를 구현하며 내린 판단을 남긴다. 틀은 [작업 A 판단 기록](2026-11-26-ui-languages-a.md) 「틀의 모양」을 그대로 따랐고, 설계는 [workspace.md](../../guides/design/workspace.md) 「화면 언어」와 [onboarding.md](../../guides/design/onboarding.md) 「단계」의 화면 목록에 더했다.

## 범위

- 설정 창의 나머지 화면 열(API 키·문제 해결·가져오기·내보내기·사전·기록·결과 고치기·통계·프로필·플레이그라운드와 「프로필로 저장…」 창·설정 도우미)의 문구를 사전으로 옮기고 영어를 썼다. 이 화면들이 쓰는 `screen.ts`·`logic.ts` 의 문구와, `format.ts` 중 명령 오류(`commandErrorText`)·모델 받기 실패(`downloadFailureText`)·할 일(`todoText`)·기록 상태(`historyStatus`)·기록 시각(`formatWhen`)·고친 결과 저장(`saveMessage`)도 옮겼다.
- 설정 도우미 첫 화면의 「화면 언어」 고르기(`WizardLanguage`).
- 기본 프로필 이름: 셸의 비교(`src-tauri/src/default_profile_name.rs`)와 설정 창 쪽 자리(`i18n/profileName.ts`).
- API 키 공용 줄 `KeyRow`·`apiKeyLabels`(「자세히」·「설정의 참조」·「이유」·입력 칸 안내·`aria-label` 의 「키」)의 영어. 「정리」·「음성 인식」 탭이 그리는 키 줄도 이것으로 영어가 됐다.
- 첫 실행 안내 6단계의 `keychain:` 안내를 D-68 규칙대로 「자세히」 아래로 내렸다([후속 묶음 판단 기록](2026-11-26-followups.md) 「남은 것」).

## 사전 영역

A 의 「키 꼴」 그대로다(코드 값으로 찾는 표는 코드 값을 키로, 표에 `as Record` 를 붙이지 않고 `lookup()`, 변수가 있으면 함수, 문장 중간에 링크·코드가 끼면 `…Before`·`…After` 조각). 새 영역 파일과 화면:

| 영역 | 화면·모듈 |
| --- | --- |
| `errors` | `format.ts` 의 명령 오류·받기 실패·할 일·기록 상태·시각·고친 결과 저장 |
| `profileNames` | 기본 프로필 셋의 화면 언어 이름(아래 「기본 프로필 이름」) |
| `settings/keys` | `ApiKeys.tsx`, `KeyRow`, `apiKeyText`·`apiKeyLabels` |
| `settings/troubleshoot` | `Troubleshoot.tsx`, `contentDebugView` |
| `settings/transfer` | `Transfer.tsx`, 몫 이름(`partLabel`, 칸 오류 위치도 쓴다)·변경 출처·미리보기 요약 |
| `settings/dictionary` | `Dictionary.tsx`, `dictionaryLogic.ts` |
| `settings/history` | `History.tsx`, `historyLogic.ts`, `Editor.tsx`(`history.editor`) |
| `settings/stats` | `Stats.tsx`, `statsLogic.ts` |
| `settings/profiles` | `Profiles.tsx`, `profilesLogic.ts`, `screen.ts` 의 프로필 문구 |
| `settings/playground` | `Playground.tsx`, `playgroundLogic.ts`, `PlaygroundSave.tsx`, `playgroundSaveLogic.ts` |
| `settings/onboarding` | `Onboarding.tsx`, `logic.ts` 의 단계 이름·권한·모델 파일·저장 결과·연습 과제, `screen.ts` 의 키 확인 결과 |

이름을 바꾼 상수(A 의 목록에 이어): `STEP_TITLES`→`stepTitle()`, `RANGE_CHOICES`→`rangeChoices()`, `WEEKDAYS`→`weekdays()`, `TYPING_INVALID`→`typingInvalid()`, `PROFILE_ORDER_TEXT`→`profileOrderText()`, `PROFILE_LLM_METHODS`→`profileLlmMethods()`, `PROFILE_LANGUAGES`→`profileLanguages()`, `NO_MATCHING_APP_TEXT`→`noMatchingAppText()`, `LOADS_ANOTHER_MODEL_TEXT`→`loadsAnotherModelText()`, `REMOTE_FALLBACK_MODEL_TEXT`→`remoteFallbackModelText()`. `playgroundLogic.ts` 의 `FIELDS` 는 `label` 을 걷고 `fieldLabel(key)` 로 읽는다. 플레이그라운드가 따로 갖던 STT 방식·정리 방식·언어 표는 걷고 설정 화면의 것(`speechModes()`·`profileLlmMethods()`·`profileLanguages()`)을 같이 쓴다 — 글자가 같았다. 입력 방식은 플레이그라운드만의 짧은 이름이라 `playground.outputModes` 에 남겼다.

조사(을/를)는 한국어 사전 함수 안에서 고른다. `profilesLogic.ts` 의 `objectParticle` 을 `i18n/ko/particle.ts` 로 옮겨 한국어 사전만 쓰게 했고(`profilesLogic.ts` 는 다시 내보낸다), 플레이그라운드가 따로 두던 더 단순한 조사 함수는 걷었다(한글로 끝나는 칸 이름에서는 두 함수의 답이 같다 — 시험 `objectParticle` 표가 그대로 통과한다).

## 영어 문구 훑기 (D-70 결정 6)

영어는 작성자가 썼다. 화면별로 훑을 파일은 위 표의 `apps/desktop/ui/src/i18n/en/<영역>.ts` 다(한국어 원문은 같은 자리의 `ko/`). 꼴은 A 와 같다: 내비·제목은 macOS 설정 앱처럼 Title Case(「Import & Export」·「Change Log」), 단추는 Title Case(「Choose Folder and Export」), 안내 문장은 문장 꼴. 복수형은 `count`·`plural`(`en/plural.ts`). 한국어 원문이 한국어에 묶인 자리는 영어에서 뜻만 옮겼다:

- 사전 화면 아래 줄의 예(「리액트를 → React를」)는 한국어 조사를 보이는 예라 영어 문장에서 뺐다(「A Korean particle attached to a word is kept when the word is replaced.」).
- 프로필 요약 문장은 한국어가 「<앱> 에서 말하거나 <키> 를 누르면 …」 꼴이라 영어는 조각 순서가 다르다: 「Speak in <앱>, or press <키> to dictate with this profile.」. 그래서 조각 함수 다섯(`appsBefore`·`appsAfter`·`titlesOnly`·`keysBefore`·`keysAfter`·`end`)으로 나눴다.
- 연습 결과의 「N번째」는 서수(「1st」·「2nd」·「3rd」, 넷째부터 「Nth」).

## 기본 프로필 이름 (D-70 「기본 프로필 이름」)

- **셸의 비교.** `default_profile_name::is_default_name(id, name)` 이 기본 YAML(`talkloft_config::defaults::default_text(Profiles)` 를 `parse_profiles` 로 읽은 것)의 그 `id` 이름과 저장된 `name` 을 글자 그대로 견준다. 기본 YAML 은 한 번만 읽는다(`LazyLock`). `crates/config` 의 공개 함수만 써서 `crates/runtime`·`crates/host` 는 건드리지 않았다.
- **넘기는 자리.** 설정 창이 받는 화면 값 넷에 `name_is_default: bool` 을 더했다: `ProfileView`(프로필·설정 도우미 7단계·기록·통계가 이것으로 이름을 찾는다), `ProfileLlmView`(정리 탭의 프로필 줄), `ProfileSpeechView`(음성 인식 탭의 프로필 줄), `PlaygroundProfileOption`(플레이그라운드 시작 프로필·저장 창). 알약의 `PillProfile`·미리보기의 `PreviewProfile` 은 C 몫이라 더하지 않았다 — C 는 같은 함수(`is_default_name`)로 값을 싣고 UI 는 `i18n/profileName.ts` 를 쓰면 된다.
- **화면.** `profileName(profile)` 은 `name_is_default` 이고 사전(`profileNames`)에 그 `id` 가 있을 때만 화면 언어 이름, 아니면 저장된 이름, 이름이 없으면 `id` 다. 이름을 보이는 함수·부품은 `i18n/profileName.ts` 의 `NamedProfile`(`id`·`name`·`name_is_default`)을 받는다. `name_is_default` 를 빠뜨린 꼴로 받으면 `tsc` 가 잡지만, `Pick<ProfileView, "id" | "name">` 처럼 좁힌 꼴로 받아 `name` 을 그대로 내면 `tsc` 는 모른다 — 홈이 그랬다(아래 「리뷰 반영」).
- **이름 칸(작성자 판단).** 프로필 머리의 이름 칸은 보이는 이름(영어 화면이면 「Messenger」)을 보인다. 그런데 칸은 떠날 때마다 값을 넘기므로(`CommitInput`), 저장된 값(「메신저」)과 견주면 칸을 지나기만 해도 「Messenger」가 저장된다 — 앱이 사용자 모르게 값을 바꾸는 것이다(D-27). 그래서 `profileNameCommit` 은 보이는 이름과 같으면 쓰지 않는다. 사용자가 고친 글자만 저장한다.
- **복제·저장 창의 처음 이름.** 「<이름> 사본」은 보이는 이름으로 만든다(영어 화면이면 「Messenger copy」). 저장되면 사용자 값이라 번역하지 않는다 — D-70 「대가」의 「복제한 사본은 번역하지 않는다」와 같다.
- **기본 YAML 의 id.** D-70 은 기본 프로필 셋을 `ai_coding`·`messenger`·`docs` 로 적었지만 기본 YAML(`crates/config/defaults/profiles.yaml`)의 셋째 `id` 는 `document` 다. 코드는 YAML 을 정본으로 하므로 `document` 를 쓴다. `i18n/profileName.test.ts` 가 한국어 사전의 이름이 YAML 의 `id`·`name` 과 같은지 본다.

## 설정 도우미 첫 화면의 언어 고르기

- 보이는 단계 목록의 첫 단계(`index === 0`)에서만 「나중에 하기」 왼쪽에 작은 고르기(시스템 언어·한국어·English)를 둔다. `missing_only` 에서도 그 모드의 첫 단계에 보인다. 언어 이름은 홈 칸과 같이 그 언어로 쓴다(`uiLanguageOptions()`).
- 쓰기는 홈의 「화면 언어」 칸과 같은 `saveSetting({ kind: "set_ui_language" })` 다(D-70 「고르면 홈의 칸과 같은 쓰기」). 새 백엔드 명령이 없다. 저장하지 못하면 고르기를 되돌리고 까닭을 옆에 둔다. 저장 결과의 체크 표시는 두지 않았다 — 저장되면 창 전체가 새 언어로 다시 그려지는 것이 곧 결과다.
- 지금 값은 `settingsScreen` 의 `ui_language` 를 읽는다. 읽기 전에는 고르기를 막는다.

## 한국어 원문을 바꾼 곳

- 프로필 「받아쓰기」 탭의 「받아쓸 언어」→「받아쓰기 언어」. A 가 기본 설정에 한 이름 나누기(D-70 「언어 고르기」)를 프로필 칸에도 맞췄다.
- 첫 실행 안내 6단계의 키 안내 「키는 OS 보안 저장소에만 넣고, 설정에는 참조(keychain:…)만 남아요.」 → 「키는 OS 보안 저장소에만 넣고 화면·로그·설정 파일에는 남기지 않아요.」 + 「자세히」 아래 「설정의 참조: `keychain:…`」(`KeyRow` 와 같은 꼴, D-68).
- 그 밖의 한국어 문구는 글자 그대로 옮겼다(기존 `*.test.ts` 가 한국어 사전으로 그대로 지나간다).

## 센 수

D-70 「세는 방법」의 명령 그대로(A = 한글 든 줄, B = 한글 든 문자열 조각, 시험 파일·주석 줄 제외). 시작 커밋 `ef33dd2`(main, A 병합) 는 `git archive` 로 꺼내 셌다.

| 자리 | 시작 (A / B) | 이 작업 뒤 (A / B) |
| --- | --- | --- |
| `settings/` 전체 | 834 / 800 | 11 / 0 (남은 11줄은 모두 JSX 주석 `{/* … */}`) |
| 이 작업의 화면 17개(위 표의 `.tsx`·`*Logic.ts`) | 744 / 707 | 8 / 0 (JSX 주석) |
| `settings/screen.ts` | 55 / 61 | 0 / 0 |
| `settings/logic.ts` | 32 / 32 | 0 / 0 |
| `format.ts` | 117 / 119 | 38 / 38 |
| `pill/`·`preview/` | 17 / 20, 68 / 87 | 그대로(C 몫) |
| `i18n/ko/` | 270 / 284 | 1154 / 1208 |

`format.ts` 에 남은 38줄은 모두 C 몫이다: 클립보드 사유(`clipboardReasons`), 준비 상태(`notReadyText`), 모델 문제(`modelProblemText` — 준비 상태가 쓰고, 할 일·모델 파일 상태·명령 오류도 이 함수를 부르므로 그 문장 안의 모델 문제 부분은 영어 화면에서도 한국어다), 알림(`noticeText`·`pillNoticeText`), 선택 텍스트 명령 사유(`commandReasonText`).

다른 방법으로 한 번 더: 사전의 글자 칸(함수 포함)을 세면 `ko` 1201, `en` 1201 이다(A 끝 285 → 916 늘었다). 영역별: `errors` 81, `profileNames` 3, `keys` 20, `troubleshoot` 22, `transfer` 51, `dictionary` 31, `history` 49, `stats` 135, `profiles` 142, `playground` 223, `onboarding` 159. 옮긴 조각 수(화면 17개 707 + `screen.ts` 61 + `logic.ts` 32 + `format.ts` 81 = 881)와 가깝다 — 조각 하나를 여러 칸으로 나누거나(문장 중간의 코드·링크) 표를 함수로 바꾼 차이다. 셈 명령은 A 판단 기록 「센 수」의 것과 같다.

Rust 셸: 이 작업은 셸에 한글 문자열을 더하지 않았다(`default_profile_name.rs` 의 한글은 시험 모듈의 기본 이름뿐이다).

## 검증

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` 통과. `bindings.ts` 재생성 diff(`name_is_default` 넷)를 커밋했고, 마지막 트리에서 다시 생성해도 diff 가 없다.
- `cargo test --workspace --no-fail-fast` 1927개 통과, 실패 0, 무시 57(A 끝의 1924 에 새 Rust 시험 3개: `default_profile_name` 둘, `name_is_default_follows_the_stored_name`).
- UI(CI 와 같은 `mise exec -- pnpm --filter talkloft-ui <명령>`, 모든 수정이 끝난 트리에서): `typecheck`·`lint`·`build` exit 0, `test` 332개 통과·실패 0·건너뜀 0. 새 시험: `settings/screens.test.ts`(화면 뿌리 아홉의 처음 그림, API 키 줄, 변경 기록, 사전 용어·규칙, 기록 한 줄, 설정 도우미 두 단계와 언어 고르기, 통계·정리 탭 문구를 두 언어로), `i18n/profileName.test.ts`, `profilesLogic.test.ts` 의 영어 요약·이름 칸 시험.
- 두 언어로 그리는 시험은 영어 화면 글자(속성 `aria-label`·`placeholder`·`title` 포함)에 한글이 남지 않는지 본다. 허용한 한글은 사용자 값(받아쓴 글, 고친 프로필 이름, 치환 규칙의 찾을 말)과 그 언어로 쓴 언어 이름 「한국어」뿐이다.

구분력(커밋한 트리에서 프로덕션 코드를 되돌리고 `git checkout HEAD -- <파일>` 로 복구, 복구 뒤 `git status` 깨끗):

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| `is_default_name` 이 늘 `false` | Rust 4개(`default_profile_name` 하나, 프로필·정리·음성 인식 화면 값 셋) |
| `profileName` 이 `name_is_default` 를 무시 | UI 3개(`profileName.test.ts`, `screens.test.ts` 의 기록 한 줄·통계/정리 탭) |
| `profileNameCommit` 이 보이는 이름과 견주지 않음 | `profilesLogic.test.ts` 1개 |
| 언어 고르기를 모든 단계에 보임 | `screens.test.ts` 1개 |
| 문제 해결 제목을 한국어 글자로 박음 | `screens.test.ts` 1개 |
| `en/profileNames.ts` 에서 `document` 줄 삭제 | `tsc` 오류 3개 |

## 사람이 확인할 것 (무음 트랙이라 실제 앱을 띄우지 않았다)

- 영어 화면에서 각 화면의 폭: 프로필 왼쪽 목록 행 둘째 줄(「Slack, Discord +1 · ⌥ Option + 1」), 프로필 머리 단추, 플레이그라운드 노드 칸 이름(「Selected text context」 등)과 위 줄 단추(「Rerun from Changed Stage」), 통계 KPI 카드 단위, 설정 도우미 단계 목록(「Speech Recognition Model」·「Try It in Another App」).
- 설정 도우미 첫 화면에서 「화면 언어」를 English 로 고르면 다시 시작 없이 안내 창이 영어로 바뀌는지, 다음 단계에서는 고르기가 보이지 않는지, `missing_only` 로 열었을 때 그 첫 단계에 보이는지.
- 영어 화면에서 기본 프로필 셋이 「AI Coding Tools」·「Messenger」·「Documents」로 보이는지(프로필 목록·머리 이름 칸·기록 드롭다운·통계 표·정리/음성 인식 탭의 프로필 줄·플레이그라운드 시작 프로필), 이름 칸을 지나기만 하면 저장되지 않는지(체크 표시가 뜨지 않는다), 이름을 고치면 그 글자가 두 언어에서 그대로 보이는지.
- 첫 실행 안내 6단계의 「자세히」 아래 `keychain:` 참조.

## 남은 것

- C: 알약·미리보기 프로필 칩의 기본 프로필 이름(`PillProfile`·`PreviewProfile` 에 `name_is_default` — 셸 `dictation/mod.rs` 의 `pill_profile`·미리보기 프로필 목록에서 `default_profile_name::is_default_name` 로 싣는다), `format.ts` 의 남은 38줄.
- D: `FieldError.code` 와 거절 문장. 설정 화면 거절(`settings_screen` 의 `refuse`)·플레이그라운드 경고는 지금도 셸의 한국어 문장이라 영어 화면에서도 한국어다.
- YAML 가져오기 진단·설정 검증 진단은 D-70 대로 한국어 문장 그대로다(가져오기 화면의 「가져오지 않았어요」 아래 목록).

## 리뷰 반영

리뷰 판정 「고친 뒤 병합」의 지적을 반영했다.

- **홈이 기본 프로필 이름을 번역하지 않았다.** `homeLogic.ts` 의 `profileLabel`(`p.name ?? p.id`, 인자 `Pick<ProfileView, "id" | "name">`)을 준비됨 카드 요약 줄(`homeSummaryLine`)과 최근 기록 둘째 줄(`recentMeta`)이 썼다. 진단: 이 작업은 `profileName` 이 `name_is_default` 를 요구하면 빠뜨린 자리를 `tsc` 가 잡는다고 보았지만, 좁힌 `Pick` 을 받는 함수는 `profileName` 을 부르지 않고 `name` 을 읽어 `tsc` 가 볼 것이 없었다. 홈은 A 의 파일이라 이 작업의 grep(설정 창 B 화면)이 지나쳤다. 고침: `profileLabel` 을 걷고 `profileName` 을 쓴다. 이름을 보이는 자리의 인자 꼴을 `NamedProfile` 하나로 모아(`homeLogic.ts`·`historyLogic.ts`·`profilesLogic.ts`) `name_is_default` 를 빠뜨리면 타입 오류가 나게 했다. 영어 홈 시험(`homeLogic.test.ts`)을 더했고, 옛 꼴로 되돌리면 그 시험이 실패한다.
- **같은 꼴이 더 있는지.** `rg '\.name \?\?|name \?\? |Pick<ProfileView, "id" \| "name"|\.name\b'`(시험 파일 제외, `settings/`·`pill/`·`preview/`·`format.ts`)를 돌려 앱·모델·서버·장치 이름을 걸러 보면, 프로필 이름을 직접 읽는 자리는 알약(`pill/view.ts` 의 `profile?.name`)과 미리보기 칩(`preview/view.ts`)뿐이다. 둘 다 C 몫이라(셸이 아직 `name_is_default` 를 싣지 않는다) 두었다. 이 grep 은 이름을 변수로 옮겨 읽는 자리(구조 분해 등)를 보지 않는다.
- **플레이그라운드 시작 프로필 시험.** `start_view_marks_profiles_that_keep_their_default_name`(Rust)을 더했다. `playground.rs` 의 `name_is_default` 를 `false` 로 박으면 실패한다.
- **영어 화면에서 일부러 기본 이름의 영어를 써 넣은 경우.** 이름 칸에 「Messenger」를 직접 써도 보이는 이름과 같아 저장하지 않는다. 영어 화면에서 보이는 결과는 같지만, 한국어 화면으로 돌아가면 「메신저」다. 드문 경우라 받아들였다. 사람이 확인할 것에 둔다.
- **통계 말투 안내가 `profile_id` 를 그대로 보였다**(이 작업 전부터). 표와 같은 `names.profile` 로 보인다. 명령 줄(`toneCommand`)은 `id` 그대로다.
- **영어 서수.** 「21th」가 되던 것을 `Intl.PluralRules("en", { type: "ordinal" })` 의 `ordinal()`(`en/plural.ts`)로 고쳤다. `i18n.test.ts` 가 1·2·3·4·11·12·13·21·22·23·101 을 본다.

바꾼 문구(영어 용어는 보이는 라벨을 「Speech recognition …」로 맞추고, 통계의 지연 설명 「STT tail」만 남겼다. 한국어 「STT 모델」 등은 그대로다):

| 자리 | 전 | 뒤 |
| --- | --- | --- |
| 프로필 `cleanup.skip` (en) | Skip LLM up to (words) | Skip cleanup at or below (words) |
| 프로필 탭 `tabs.output` | 출력 / Output | 입력 / Typing (탭 안 묶음 「입력」·「Typing」과 맞춤) |
| 프로필 `output.restores.receipt` | 영수증 받은 뒤 / After receipt | 붙여넣은 것을 확인한 뒤 / After the paste is confirmed |
| 프로필 `head.clearDefault` (en) | Unset as Default | Remove as Default |
| 프로필 `speech.mode`·`speech.model` (en) | STT mode / STT model | Speech recognition mode / Speech recognition model |
| 도우미 `llm.lede` (en) | … polish what you said … | … clean up what you said … |
| 도우미 `model.notCatalogHint`·`practice.notReady` (en) | The STT provider … / … the STT model … | The speech recognition provider … / … the speech recognition model … |
| 홈 `todoShort.model*` (en) | Download STT model 등 넷 | Download speech recognition model 등 넷 |
| 할 일 `errors.todo.model_*` (en) | The STT model … 등 넷 | The speech recognition model … 등 넷 |
| API 키 `intro` (en) | … remote STT servers … | … remote speech recognition servers … |
| API 키 `emptyTitle` | 키를 쓰는 LLM 제공자가 없어요 / No LLM provider uses a key | 키를 쓰는 제공자가 없어요 / No provider uses a key |
| 기록 `editor.raw` (en) | STT transcript | Speech recognition transcript |
| 기록 `corrected`·`correctedBadge`·`edit` (en) | Edited / Edited / Edit | Corrected / Corrected / Correct |
| 결과 고치기 `editor.title`·`titleLast`·`intro` (en) | Fix the Result / Fix the Last Result / Your fix … | Correct the Result / Correct the Last Result / Your correction … |
| 통계 품질 `rates`·`rateCorrected`·`corrected`·`correctedTitle`, 표 `corrected` (en) | Edit … / Edited / Edited by you / … were edited … / Edit rate | Correction … / Corrected / Corrected by you / … were corrected … / Correction rate |
| 플레이그라운드 `fields.stt_mode` (en) | STT mode | Speech recognition mode |
| 플레이그라운드 `fields.instructions`·`llm.instructions` (en) | Instructions / Profile instructions | Extra instructions / Profile extra instructions (프로필 화면과 맞춤) |
| 플레이그라운드 `fields.rules`·`save.clearRules`·`save.rules`·`refusals.rules_changed` (en) | Shared rules … | Prompt rules … (가져오기·내보내기의 몫 이름과 맞춤. 범위 칩 「Shared」는 그대로) |
| 플레이그라운드 `calls` (en) | LLM 2 calls · STT 1 run | LLM 2 calls · speech recognition 1 run |

그 문구에 기대는 문서: `docs/guides/manual-check.md` 「설정 화면 (프로필)」의 「출력 탭」→「입력 탭」, `docs/guides/design/config.md` 「설정 화면: 프로필」 표의 「출력 탭」→「입력 탭」과 클립보드 복원(「영수증」→「붙여넣은 것을 확인한 뒤」, 설정 값 `receipt`·`fixed_delay` 를 함께 적음). [D-68](../../adr/d-68-desktop-ui-redesign.md) 「프로필」의 탭 이름은 확정 문서라 고치지 않았다.

리뷰 반영 뒤 로컬 main(`eea241e`, D-72 A·D-71 B 병합까지) 위로 rebase 했다. 텍스트 충돌은 없었다.

검증(다시 얹은 트리):

- `cargo fmt --all --check`·`cargo clippy --workspace --all-targets -- -D warnings` 통과. `bindings.ts` 재생성 diff 없음.
- `cargo test --workspace --no-fail-fast` 1957개 통과·실패 0·무시 57(81 묶음. main 에 들어온 D-72 A·D-71 B 시험과 이 반영의 Rust 시험 하나를 더한 수).
- UI(`mise exec -- pnpm --filter talkloft-ui <명령>`): `typecheck`·`lint`·`build` exit 0, `test` 334개 통과·실패 0·건너뜀 0.
- 남은 한국어(D-70 「세는 방법」): `settings/` 11 / 0(JSX 주석), `format.ts` 38 / 38(C 몫) — 반영 전과 같다.
- 구분력: 홈의 두 자리를 옛 `name ?? id` 로 되돌리면 `homeLogic.test.ts` 1개 실패, 플레이그라운드 `name_is_default` 를 `false` 로 박으면 Rust 1개 실패. `git checkout HEAD -- <파일>` 로 복구, 작업 트리 깨끗.
