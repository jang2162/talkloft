# D-70 작업 A(화면 언어 틀) 판단 기록

[D-70](../../adr/d-70-desktop-ui-languages.md) 「구현 나누기」의 A 를 구현하며 내린 판단과, 뒤 작업 B·C·D 가 따를 틀의 모양을 남긴다. 설계는 [workspace.md](../../guides/design/workspace.md) 「화면 언어」와 [config.md](../../guides/design/config.md) 「config.yaml」 규칙·「1단계 설정 화면」.

## 범위

- 기기 설정 `ui.language`(`system`·`ko`·`en`, 기본 `system`): 스키마·검증은 `talkloft-config` 의 `Config.ui` 가 맡아 가져오기·내보내기·JSON 스키마가 다른 키와 같은 길을 탄다. 홈 「화면」 묶음의 「화면 언어」 칸(`ScreenEdit::SetUiLanguage`, `system` 은 키 지우기).
- 셸: 언어 판정(`ui_language::resolve`, macOS `NSLocale.preferredLanguages`), `ui_language` 명령과 `ui-language-changed` 이벤트, 트레이 메뉴·내용 디버그 항목·Secure Input 경고·파일 고르기 창 제목과 거르개 이름의 언어별 표, `InfoPlist.strings`(`en.lproj`·`ko.lproj`).
- UI: 사전 틀과 훅, `<html lang>`, `Intl` 숫자·날짜, 설정 창 틀(내비·내비 아래 상태·토스트·시작 실패·설정을 읽지 못한 화면·공통 부품)과 홈·기본 설정 세 탭(입력·음성 인식·정리)의 영어.

## 틀의 모양 (B·C·D 가 따른다)

- **사전 자리.** `apps/desktop/ui/src/i18n/ko/`(원본)·`en/`(번역). 영역마다 파일 하나: `common.ts`(여러 화면이 쓰는 부품), `settings/frame.ts`·`settings/home.ts`·`settings/prefs.ts`. 새 영역은 `ko/settings/<화면>.ts`·`ko/pill.ts`·`ko/preview.ts`·`ko/notice.ts` 꼴로 만들고 `ko/index.ts`·`en/index.ts` 의 묶음에 같은 이름으로 더한다. `en/` 영역 파일 끝은 `satisfies Messages["<영역>"]` 다.
- **키 꼴.** 영역 → 화면 안 묶음 → 항목, camelCase(`t().prefs.speech.remoteServer`). 코드 값으로 찾는 표는 그 값을 키로 쓴다(`hotkeyTitles.paste_last`, `cleanup.methods.api_then_local`, `cleanup.listFailure.not_openai_compatible`). **표에 `as Record<string, string>` 을 붙이지 않는다** — 붙이면 `en/` 에서 키가 빠져도 `tsc` 가 잡지 못하고 화면에 코드 값(`double_tap`)이 그대로 보인다. 키는 `ko/` 의 객체 글자가 고정하고, 설정에서 온 모르는 값(`ja` 등)으로 찾는 자리는 `lookup(table, key) ?? key`(`i18n/index.ts`)로 넓힌다. 바인딩에 그 값의 타입이 있으면 `satisfies Record<그 타입, string>` 을 더해도 된다(녹음 방식은 바인딩에서 `string` 이라 두지 않았다). 변수가 있으면 함수(`todos: (count: number) => string`), 문장 중간에 링크·`<kbd>`·`<code>` 가 끼면 `…Before`·`…Link`·`…After` 조각이다.
- **읽는 법.** 컴포넌트는 `useT()`(`i18n/react.ts`)를 쓰거나 `t()` 를 그릴 때 부른다. 창의 뿌리가 `useT()` 를 불러야 언어가 바뀔 때 다시 그린다 — 설정 창은 `Settings` 가 부른다. **알약(`Pill`)·미리보기(`Preview`) 뿌리는 아직 부르지 않는다(C 몫, 이 작업은 그 디렉터리를 건드리지 않았다).** 순수 모듈은 `t()`(`i18n/index.ts`)로 읽고, 문구를 모듈 상수로 두지 않고 함수로 둔다.
- **이름을 바꾼 상수.** `NAV_GROUPS`→`navGroups()`, `HOTKEY_TITLES`→`hotkeyTitles()`, `LANGUAGES`→`languages()`, `RECORD_MODE_SPLIT`→`recordModeSplit()`, `SPEECH_MODE_SPLIT`→`speechModeSplit()`, `LLM_METHODS`→`llmMethods()`, `LOW_MEMORY_TEXT`→`lowMemoryText()`, `API_TRANSMISSION_TEXT`→`apiTransmissionText()`, `LOCAL_SERVER_INSTALL`→`localServerInstall()`, `SPEECH_MODES`→`speechModes()`, `PROFILE_SPEECH_MODES`→`profileSpeechModes()`, `REMOTE_FIRST_NO_MODEL_TEXT`→`remoteFirstNoModelText()`, `REMOTE_ONLY_MODEL_TEXT`→`remoteOnlyModelText()`. `HOTKEY_RECORDING_TEXT` 는 걷고 `hotkeyRecordingText()` 만 남겼다. B 몫 파일(`Profiles.tsx`·`Onboarding.tsx`·`Playground.tsx`·`Stats.tsx`·`statsLogic.ts`)은 이 이름 바꾸기와 `Intl` 바꾸기만 했고 문구는 그대로다.
- **숫자·날짜.** `formatNumber`·`formatDateTime`(`i18n/index.ts`). 영어 복수형은 `en/plural.ts` 의 `plural`·`count`.
- **시험.** 기존 `*.test.ts` 는 한국어 사전 그대로 지나간다(바꾼 것은 이름 바꾸기와 걷은 상수 하나). 영어는 `i18n/i18n.test.ts`(복수형, 영어 사전에 한글이 남지 않음 — 함수는 인자 `("A", 2, 3)` 으로 불러 본다)와 `settings/render.test.ts`(`react-dom/server` 로 두 언어로 그림)가 본다. `.tsx` 는 시험 파일이 `module.register("../test/tsx-hooks.mjs", import.meta.url)` 로 거는 훅이 vite 의 `transformWithOxc` 로 읽는다. 새 의존은 없다. Node 26 에서는 `module.register` 가 폐기 예고 경고(DEP0205)를 내지만 mise 의 Node 24 에서는 내지 않는다.

## 센 수

D-70 「세는 방법」의 명령 그대로(A = 한글 든 줄, B = 한글 든 문자열 조각). 시작 커밋 `e2eb136` 은 `git archive` 로 꺼내 셌다.

| 자리 | 시작 (A / B) | 이 작업 뒤 (A / B) |
| --- | --- | --- |
| `settings/` 전체 | 1100 / 1056 | 833 / 800 |
| 이 작업의 화면 12개(`Settings`·`frame`·`shared`·`useScreen`·`ui`·`Home`·`homeLogic`·`Preferences`·`prefsLogic`·`SpeechInput`·`Cleanup`·`HotkeyRecorder`) | 203 / 187 | 3 / 0 (남은 3줄은 JSX 주석 `{/* … */}`) |
| `settings/screen.ts` | 107 / 114 | 54 / 60 |
| `settings/logic.ts` | 46 / 47 | 32 / 32 |
| `format.ts` | 122 / 124 | 117 / 119 |
| `pill/`·`preview/` | 17 / 20, 68 / 87 | 그대로 |
| `i18n/ko/` | — | 270 / 284 |

다른 방법으로 한 번 더: 사전의 글자 칸(함수 포함)을 세면 `ko` 285, `en` 285(`common` 28, `frame` 39, `home` 56, `prefs` 162)다. 한글 조각 284 와 가깝다(「API (Anthropic)」처럼 한글이 없는 칸과 나눈 조각이 차이다).

```bash
cd apps/desktop/ui/src && node --input-type=module -e '
import { messagesOf } from "./i18n/index.ts";
const count = (v) => typeof v === "string" || typeof v === "function" ? 1 : Object.values(v).reduce((n, c) => n + count(c), 0);
for (const l of ["ko", "en"]) console.log(l, count(messagesOf(l)));'
```

Rust 셸: 트레이(고정 넷·준비 상태 둘·내용 디버그 셋), Secure Input 경고 셋, 파일 창 제목 넷과 거르개 이름 둘을 `ui_language.rs` 표로 옮겼다. 셸의 나머지 한글 문자열(설정 화면 거절 `refuse`, 모델 준비 오류, 로그)은 D 몫이거나 번역하지 않는 것이다.

## 브리프에 없던 판단

- **`ui` 는 `Config` 의 칸이지만 받아쓰기 흐름에 가지 않는다.** 타입을 `Config` 밖에 따로 두면 가져오기·검증·내보내기·스키마가 이 키 하나 때문에 갈라진다. 그래서 `Config.ui` 로 두고, runtime 이 설정을 읽은 직후(`LoadedSettings::check`) 떼어 `LoadedSettings.ui` 로 따로 쥔다. `Assembly` 가 받는 `ConfigSet` 의 `ui` 는 늘 기본값이다. D-70 「받아쓰기 흐름에 넘기는 설정 구조체에 넣지 않는다」를 「값이 그 구조체에 실리지 않는다」로 읽은 것이다. 시험 `ui_language_does_not_reach_the_dictation_settings` 가 `ko`·`en`·기본의 `set` 이 같은지 본다. CLI·MCP 가 `Settings::to_config_set` 을 직접 부르면 그 값에는 `ui` 가 남는다(받아쓰기 흐름이 아니다).
- **셸이 쥐는 화면 언어 설정은 `Runtime::ui()`.** 새 구성을 바꿔 넣을 때만 함께 바뀐다 — 설정이 틀려 이전 구성을 계속 쓰면 화면 언어도 이전 값이다.
- **판정 시점.** 셸이 시작할 때(설정을 읽기 전에는 `system`)와 설정이 바뀐 뒤처리마다다. `system` 이면 그때 OS 선호 언어를 다시 읽는다. 설정을 바꾸지 않는 동안 OS 언어를 바꾼 것은 따라가지 않는다(D-70 「확인할 것」의 「따라가지 않아도 되는지」 — 따라가지 않는 쪽으로 두었다).
- **트레이를 다시 쓰는 법.** 메뉴를 다시 만들지 않고 고정 항목의 글자만 바꾼다(`Tray::relabel`). 내용 디버그 항목·메뉴 막대 글자·Secure Input 경고는 반영 캐시가 문구로 비교하므로 언어가 바뀌면 다음 반영 때 저절로 다시 쓴다.
- **창은 언어를 받은 뒤 처음 그린다**(`main.tsx`). 한국어로 그렸다가 바뀌는 깜박임을 피한다. 명령이 실패하면 한국어로 그린다.
- **Windows 의 `system` 은 영어다.** 선호 언어를 읽지 않는다(D-40). Windows 지원 단계에서 읽는 길을 정한다.
- **`InfoPlist.strings` 는 `tauri.conf.json` 의 `bundle.macOS.files` 로 넣었다.** `tauri.bundle.conf.json`·`.github/workflows/` 는 건드리지 않았다. `feat/macos-signing` 의 `tauri.release.conf.json` 은 `bundle.macOS.minimumSystemVersion` 만 둬 겹치지 않는다(설정 병합이 객체를 키마다 합친다).
- **라벨 「받아쓸 언어」 → 「받아쓰기 언어」.** D-70 「언어 고르기」의 이름 나누기를 한국어 원문에도 적용했다.
- **「화면 언어」 칸.** 홈 맨 아래 새 묶음 「화면」(바로가기 뒤)의 분할 버튼 셋: 「시스템 언어」·「한국어」·「English」. 언어 이름은 그 언어로 써서(`messagesOf("ko"|"en")`) 읽지 못하는 언어 화면에서도 찾게 했다. 칸 아래 한 줄로 받아쓰기 언어는 기본 설정 「입력」에 있다고 알린다. 바뀜 점·되돌리기는 두지 않았다 — 「시스템 언어」가 곧 기본값으로 되돌리기다.
- **`format.ts` 는 `keyLabel`(왼쪽·오른쪽)과 `modeLabel` 만 옮겼다.** `commandErrorText`·`downloadFailureText`·`modelProblemText`·`todoText` 는 B·C·D 몫이라 한국어 그대로다 — 영어 화면에서도 이 오류 줄과 할 일 목록은 한국어로 보인다. `pill/view.ts`·`format.ts` `commandReasonText` 의 `toLocaleString("ko-KR")` 둘은 C 몫이라 두었다.
- **영어 문구.** 작성자가 썼다(D-70 「대가」). 내비는 macOS 설정 앱 꼴(「General」·「Import & Export」), 단추는 Title Case 로 했다.

## 검증

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` 통과. `bindings.ts` 재생성 diff 를 커밋했다.
- `cargo test --workspace --no-fail-fast` 1874개 통과, 실패 0, 무시 57(`paste::macos` 5개 포함 — [D-58](../../adr/d-58-paste-macos-tests-run-with-the-rest.md)).
- UI(CI 와 같은 `mise exec -- pnpm --filter talkloft-ui <명령>`): `typecheck`·`lint`·`build` exit 0, `test` 319개 통과·실패 0·건너뜀 0(리뷰 반영 뒤).
- 구분력(프로덕션 코드를 되돌려 실패를 확인하고 복구): `take` 를 `clone` 으로 바꾸면 runtime·설정 화면 시험 둘이 실패, `system` 의 마지막 대체를 한국어로 바꾸면 판정 시험이 실패, `en/` 에서 키 하나를 지우면 `tsc` 가 실패, 내비의 「녹음」을 글자로 박으면 `render.test.ts` 가 실패했다.

## 리뷰 반영

리뷰 판정 「고친 뒤 병합」의 지적을 반영했다.

- **`pnpm lint` 실패.** `i18n/i18n.test.ts` 의 쓰지 않는 매개변수 `path` 를 `--deny-warnings` 가 막았다. 진단: `apps/desktop/ui` 에서 `pnpm lint` 를 돌린 것은 `Home.tsx`·`main.tsx` 를 고친 직후였고, 그 뒤에 `i18n.test.ts`·`render.test.ts` 를 만들고는 lint 를 다시 돌리지 않았다. 앞의 통과를 마지막 상태의 통과로 적었다. 이번에는 모든 수정이 끝난 트리에서 CI 와 같은 명령(`pnpm --filter talkloft-ui lint`)으로 exit 0 을 확인했다.
- **`as Record<string, string>` 표.** `home.shortModes`·`prefs.modes` 네 곳(ko·en)의 단언을 걷고 읽는 자리(`homeLogic.ts` `homeSummaryLine`, `format.ts` `modeLabel`)를 `lookup` 으로 바꿨다. 실증: `en/settings/home.ts`·`en/settings/prefs.ts` 에서 각각 `double_tap` 줄을 지우면 `tsc` 가 `TS2741: Property 'double_tap' is missing` 으로 실패했고, 복구했다. 위 「키 꼴」에 규칙을 적었다.
- **창의 언어 받기 순서.** `startLanguageSync` 가 `ui-language-changed` 구독이 걸린 뒤에 지금 값을 읽고, 구독이 먼저 받은 이벤트가 있으면 명령 응답(옛 값)으로 덮지 않는다.
- **영어 홈 요약.** 「Cleanup local」을 「Cleanup with a local model」로, 모델 이름이 있으면 「Cleanup with claude-haiku-5-5」로 바꿨다.
- **기록만:** `ui.language: system` 을 YAML 로 가져오면 키가 `system` 값으로 저장돼 칸의 출처가 「저장됨」이 된다. 가져오기는 사용자가 한 일이라 D-27 위반이 아니다. 화면의 「시스템 언어」를 고르면 키를 지운다.

## 사람이 확인할 것 (무음 트랙이라 실제 앱을 띄우지 않았다)

- 홈 「화면 언어」에서 English 를 고르면 다시 시작 없이 설정 창·트레이 메뉴가 영어로 바뀌는지, 한국어로 돌아오는지. 「시스템 언어」로 두고 macOS 언어가 한국어·영어·그 밖일 때 고르는 언어.
- 영어 문구가 폼(640px)의 라벨 왼쪽·값 오른쪽 행, 분할 버튼(녹음 방식 넷·음성 인식 방식 셋), 내비 폭에 들어가는지.
- `pnpm bundle` 로 만든 번들에 `Contents/Resources/en.lproj/InfoPlist.strings`·`ko.lproj` 가 들어가고, 영어 macOS 의 마이크 권한 창이 영어인지.
- 트레이의 내용 디버그 항목·메뉴 막대 글자, Secure Input 경고가 언어를 바꾼 뒤 새 언어로 바뀌는지.
- 창을 처음 열 때 깜박임 없이 고른 언어로 그려지는지.

## 남은 것

- B: 설정 창 나머지 화면의 사전 옮기기와 영어, 설정 도우미 첫 화면의 언어 고르기, 기본 프로필 이름. `commandErrorText` 등 `format.ts` 의 나머지.
- C: 알약·미리보기 뿌리에서 `useT()` 를 불러 언어가 바뀔 때 다시 그리기, `format.ts` 의 알림·준비 상태·클립보드 사유, `pill/view.ts` 의 숫자.
- D: `FieldError.code` 와 `settings_screen` 거절. 이 작업의 `SetUiLanguage` 거절(「모르는 화면 언어」)도 그 대상이다.

## main 위로 다시 얹기

main(`ee22147`, D-71 작업 A 병합까지) 위로 rebase 했다. 텍스트 충돌은 없었다.

- **API 키 줄 「자세히」(`screen.ts` `apiKeyLabels`, `ApiKeys.tsx` `KeyRow`).** `KeyRow` 는 이 작업의 사전 틀을 지나지 않는다(새 문구는 한국어 글자 그대로). 틀과 겹치는 자리가 없어 깨진 곳은 없다. 다만 `KeyRow` 를 「정리」·「음성 인식」 탭(이 작업이 영어로 옮긴 화면)이 그대로 그리므로, 영어 화면에서도 키 줄 안의 「자세히」·「설정의 참조」·「이유」·입력 칸 안내·`aria-label` 의 「키」는 한국어다. API 키 화면은 B 몫이라 B 가 `apiKeyLabels` 와 함께 옮긴다.
- **설정 DB 2판·동기화(D-71 A).** `ui.language` 는 문서 `config` 의 키다. sync.md 「동기화 범위」대로 `config` 문서는 어느 동기화 몫에도 들지 않아 올리지도 얹지도 않는다 — D-70 「동기화 대상이 아니다」와 맞는다. 2판 설정 DB 위에서 `ui.language` 쓰기·떼기 시험이 통과한다.
- **검증(다시 얹은 트리).** `cargo fmt --all --check`·`cargo clippy --workspace --all-targets -- -D warnings` 통과. `cargo test --workspace --no-fail-fast` 1924개 통과·실패 0·무시 57(그중 `talkloft-config` 204/0/1, `talkloft-store` 118/0/1, `talkloft-runtime` 157/0/6, `talkloft-sync` 38/0/0, `talkloft-sync-proto` 2/0/0). `mise exec -- pnpm --filter talkloft-ui typecheck`·`lint`·`build` exit 0, `test` 320개 통과·실패 0·건너뜀 0. `bindings.ts` 재생성 diff 없음.
- **구분력(커밋한 트리에서 되돌리고 `git checkout HEAD -- <파일>` 로 복구).** `LoadedSettings::check` 의 `take` → `clone`: runtime·설정 화면 시험 실패. `en/settings/home.ts` 의 `double_tap` 삭제: `tsc` TS2741. 내비 「녹음」을 글자로 박음: `render.test.ts` 실패. 복구 뒤 작업 트리 깨끗.
