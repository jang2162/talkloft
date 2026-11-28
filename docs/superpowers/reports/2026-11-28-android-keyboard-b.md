# 2026-11-28 D-75 작업 B: Android 받아쓰기 키보드

- 원본: [D-75](../../adr/d-75-android-ime-app.md) 「구현 나누기」 B 줄, 사용자 결정 1(받아쓰기 전용 키보드)·2(hybrid 마이크 단추), 「키보드 모양」·「녹음 흐름」·「입력」·「프로필」·「개인정보」·「시험과 확인」. [D-78](../../adr/d-78-insert-failed-status.md) 결정 6(키보드가 내려가면 `FAILED`, 「넣기」 뒤 `INSERTED`).
- 앞 작업이 넘긴 것: [D-72 B2](2026-11-26-ffi-b2.md) 「남은 것」(`android_package` 를 다른 OS 쪽 `unmatchable` 에도), [D-72 C](2026-11-26-ffi-c.md) 「남은 것」(`output.mode`·`press_enter`·`android_package`·Silero 자산 → `set_vad_model`), [D-75 A](2026-11-26-android-a.md)(파사드 계약 표에 새 겉면).
- 설계: [Android 앱](../../guides/design/android.md) 「키보드 (작업 B)」, [FFI](../../guides/design/ffi.md) 「받아쓰기 세션」, [설정](../../guides/design/config.md) 「profiles.yaml」.
- 트랙: 무음. 에뮬레이터를 띄우지 않았다. 기기 확인은 아래 「사람이 확인할 것」.

## 한 것

```mermaid
flowchart TB
    subgraph rust["Rust (커밋 69440b8)"]
        cfg["config: match.android_package · context.exclude_apps.android_package<br/>꼴 검증 · 기본 프로필 · Android 제외 기본값"]
        core["core: ProfileMatcher · selection::excluded 의 Android 갈래"]
        host["host: dictation::needs_leading_space"]
        ffi["ffi: choose_profile · needs_leading_space · 결과의 insert_mode·press_enter<br/>선택 텍스트 제외에 패키지"]
        desk["데스크톱 프로필 화면: android_package 보이기 (bindings.ts, ko/en)"]
    end
    subgraph kt["Kotlin (커밋 daf3dfd)"]
        bridge[":core-bridge 파사드의 세션 겉면<br/>DictatedText · Dictation · 가짜·실제 · 계약 표"]
        ime[":app 키보드<br/>서비스 · Compose · 상태 기계 · AudioRecord · 입력"]
        asset["Silero 자산 (Gradle) · VadModel → setVadModel"]
        lint[":lint-rules TalkloftSensitiveLog"]
    end
    cfg --> core --> ffi
    host --> ffi
    ffi --> bridge --> ime
```

| 커밋 | 내용 |
| --- | --- |
| `69440b8` | Rust 쪽 전부와 데스크톱 프로필 화면, 생성 Kotlin·`bindings.ts` 재생성 |
| `daf3dfd` | Android 키보드·파사드·Silero 자산·lint 규칙·CI 단계 |
| (이 기록의 커밋) | 설계 문서(android.md·ffi.md·text-insertion.md·workspace.md)와 이 기록 |

## 브리프에 없던 판단

1. **hybrid 기준은 0.5초(경계 포함).** D-75 는 「0.4초 넘게」라고 쓰고 「작업 B 가 데스크톱 값을 확인해 같게 둔다」고 맡겼다. 데스크톱 hybrid 는 0.5초다(hotkeys-profiles.md, `crates/platform` `hybrid_hold_boundary_is_half_a_second`). 그래서 `KeyboardController.HOLD_MS = 500`. 결정 문서와 다른 것이 아니라 그 문서가 맡긴 확인의 결과다.
2. **ffi 에 `choose_profile(appPackage, profileId)` 를 더했다.** D-75 「위 줄: 이번 입력 칸에서 쓸 프로필」을 녹음 전에 보이려면 매칭 결과가 필요하다. Kotlin 에 매칭을 두지 않고(D-75 「iOS 를 막지 않는 선」) `start_dictation` 과 같은 매처를 부른다. 결과는 `ProfileChoiceView { profileId, source: CHIP·APP_MATCH·DEFAULT }`.
3. **띄어쓰기는 ffi 자유 함수 `needs_leading_space(beforeCursor, SensitiveText)`** 이다. 넣을 글을 `String` 으로 다시 Rust 에 넘기지 않으려고 `SensitiveText` 를 받는다. 규칙: 커서 앞 글자가 유니코드 글자·숫자이고 결과가 공백·문장부호(ASCII, U+2000–U+206F, U+3000–U+303F, 전각 문장부호)로 시작하지 않으면 붙인다. 이모지 같은 기호로 시작하면 붙인다. D-75 는 「문장부호」의 범위를 정하지 않았다.
4. **결과에 `insert_mode`·`press_enter` 를 실었다.** 미리보기 띠(작업 C) 전이라 키보드는 **`output.mode` 와 상관없이 바로 넣는다** — D-75 사용자 결정 3(「`output.mode` 를 따른다」)은 C 가 띠를 넣으면 지켜진다. 그 사이 `preview`·`preview_on_change` 프로필도 바로 들어간다(시험 `previewModesAreInsertedDirectlyUntilTheStripExists` 가 이 임시 동작을 고정하고, C 가 뒤집는다). 기록의 `output_mode` 는 그대로 `auto` 다.
5. **파사드의 세션 겉면은 Kotlin 타입으로 감쌌다.** `SensitiveText` 는 생성자가 Rust 를 불러 가짜 파사드가 못 쓴다(android.md 「자리」가 이 작업에 맡김). `DictatedText`(실제는 `SensitiveText` 를 감싸고 가짜는 글자), `Dictation`, `DictationResult`, `DictationListener`, `DictationRequest`. 셋 다 `toString` 에 내용이 없다. 선택 텍스트는 `CharSequence` 로 받아 실제 파사드가 감싼다.
6. **Android 제외 기본값은 플랫폼별이다.** `GlobalContextConfig::for_platform(Android)` 는 비밀번호 관리자 패키지만 갖고 데스크톱 두 목록은 비어 있다. 데스크톱 기본(`Config::default()`)과 `config.yaml` 은 바뀌지 않았다(`android_package` 가 비어 있고 쓰지 않는다). 기기 설정이라 동기화되지 않으므로 다른 OS 목록을 들 까닭이 없다. `config.android.yaml` 에도 같은 값을 적었다.
7. **목록만 쓴 `exclude_apps: [...]` 는 `android_package` 를 채우지 않는다.** 처음에는 채웠다가, 패키지 이름 꼴 검증 때문에 옛 목록(`[KeePassXC.exe]`)이 Android 에서 설정 오류가 되는 것을 보고 되돌렸다. 목록 형식은 데스크톱 두 OS 몫으로 남는다(시험 `list_form_exclusions_do_not_become_android_packages`).
8. **패키지 이름 꼴이 틀리면 오류이고, 모든 OS 가 같은 규칙으로 본다.** 꼴: 점으로 나뉜 두 마디 이상, 마디는 영문자로 시작하고 영문자·숫자·`_` 만(Android `applicationId` 규칙). 데스크톱도 보게 한 까닭은 동기화된 프로필이 기기마다 다르게 읽히지 않게 하려는 것이다.
9. **`window_title` 이 있는 프로필은 `android_package` 가 맞아도 Android 에서 자동 선택되지 않는다.** D-75 「`window_title` 이 있는 프로필은 Android 에서 자동 선택되지 않는다」를 글자 그대로 따랐다. 기본 `ai_coding` 은 Android 패키지가 없어 영향이 없다.
10. **D-72 B2 의 「다른 OS 쪽 unmatchable」:** macOS·Windows 의 `unmatchable` 계산에 `android_package` 를 넣었다 — 안 그러면 `android_package` 와 창 제목만 가진 프로필이 데스크톱에서 창 제목만으로 맞는다(시험 `an_android_only_profile_is_unmatchable_on_desktop`). 데스크톱 설정 화면 요약(`profilesLogic.ts`)도 같은 판정으로 고쳤다.
11. **「입력하지 못한 받아쓰기」는 메모리에만 든다.** 내용을 SharedPreferences·파일에 쓰지 않는다(규칙 3 의 줄기). 프로세스가 죽으면 줄은 사라지고 기록에만 `insert_failed` 로 남는다. 한 번 보인 뒤 다시 열면 치운다. 「같은 연결」은 `InputConnection` 의 동일성으로 본다 — 같은 칸이라도 연결이 바뀌면 그때는 넣지 않고 줄로 남긴다.
12. **선택 텍스트는 아직 넘기지 않는다(작업 C).** `commitText` 는 선택을 대체하므로 C 전에는 선택이 있는 칸에서 선택이 결과로 바뀐다.
13. **기본 프로필의 메일 쪽은 `document` 다.** D-75 는 「메일: `com.google.android.gm`」이라 적었고, 기본 프로필에서 메일 앱을 맡는 것은 `document`(「문서」, `com.apple.mail`·`OUTLOOK.EXE`)라 거기에 Gmail 을 넣었다.
14. **Silero 자산.** `:app` 의 `sileroAsset<Variant>` 가 `-Ptalkloft.rust=true` 일 때만 `target/silero/silero_vad_v4.onnx`(`-Ptalkloft.sileroModel`)의 sha256 을 fetch 스크립트의 `SILERO_SHA256` 줄과 맞춰 보고 자산으로 넣는다. CI `android` 잡에 받기 단계를 더했다(공유 파일 `ci.yml` 의 그 잡 블록 한 곳). 앱은 core 를 연 뒤 한 번 풀어 `setVadModel` 을 부른다(`TalkloftApp` 의 범위를 `Dispatchers.IO` 로 바꿨다 — 파일 쓰기와 core 열기가 블로킹이다).
15. **lint 규칙 모듈 `:lint-rules`.** 이 저장소의 첫 Kotlin JVM 모듈이라 `org.jetbrains.kotlin.jvm`(판은 같은 `kotlin`)을 판 목록에 더했다. lint 판은 AGP 판 + 23.0.0(32.5.1)이라 AGP 와 함께 올려야 한다(android.md 에 적음).
16. **옛 판 데스크톱이 `android_package` 를 받으면** config 의 모르는 키 오류가 난다(`de.rs` 「unknown keys are errors」). D-75 「동기화와 맞추기」대로 D-71 「이 판이 모르는 값」 보류 길이고, D-75 는 이 키를 더하는 판을 데스크톱·Android 에 함께 내라고 적었다. 이 작업은 그 판이다.

## 패키지 이름 확인 (D-75 「확인할 것」)

2026-11-28 에 웹 검색으로 확인한 것은 **Bitwarden `com.x8bit.bitwarden`(Bitwarden 공식 다운로드 쪽이 이 ID 를 가리킴)·Discord `com.discord`** 둘뿐이다. 검색 결과에 KeePassDX 는 `com.kunzisoft.keepass.libre` 가 나왔고 `.free` 는 확인하지 못했다. 1Password `com.onepassword.android`, Slack `com.Slack`, 카카오톡 `com.kakao.talk`, Gmail `com.google.android.gm` 은 확인하지 못했다(D-75 의 기억 값 그대로). 기기 확인 때 설치된 앱의 패키지 이름으로 맞춘다(아래).

## 검증

마지막 트리(이 기록의 커밋 직전, `daf3dfd` + 문서)에서:

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 통과.
- `scripts/gen-ffi-bindings.sh` 뒤 생성 Kotlin 은 커밋본과 같다(재생성 diff 를 `69440b8` 에 넣음). `scripts/check-ffi-sensitive.sh` 통과.
- `cargo run -p talkloft-app --example export_bindings` 뒤 `bindings.ts` 는 커밋본과 같다(+2 줄을 `69440b8` 에 넣음).
- UI(CI 와 같은 명령): `pnpm --filter talkloft-ui typecheck`·`lint`·`test`(345 통과·0 실패)·`build` 통과.
- `cargo test --workspace --no-fail-fast`: `test result:` 줄 101개 합계 통과 2282·실패 0·무시 58(그 가운데 `talkloft-ffi` 39 통과·1 무시). 시험 줄로 다시 세면 `ok` 2281 — 하나 적은 것은 앞 작업 기록과 같이 병렬 출력이 한 줄에 섞인 것으로 본다
- Gradle(`ANDROID_HOME=~/Library/Android/sdk`, `-Pandroid.builder.sdkDownload=false`): `assembleDebug testDebugUnitTest lintDebug :lint-rules:test -Ptalkloft.hostFfiDir=target/debug` 성공. 실행 수: `:app` 36 통과·0 실패, `:core-bridge` 36 가운데 1 건너뜀(`.so` 없는 열기 — 호스트 ffi 가 있으면 건너뛴다)·0 실패(`RealFfiTest` 가 새 시나리오까지 실제 ffi 에 돌았다), `:lint-rules` 2 통과. lint 의 새 경고·오류 없음(남은 경고는 판 올리기 안내·앱 아이콘 등 작업 A 때부터 있던 것).
- Silero 자산(`-Ptalkloft.rust=true :app:mergeDebugAssets`, NDK 없이 자산까지만): 모델이 있으면 자산 1,807,522 바이트, 다른 파일을 주면 sha256 이 다르다며 실패, 없는 경로면 받는 명령을 말하며 실패. `cargoNdk` 를 쓰는 전체 `-Ptalkloft.rust=true assembleDebug` 는 NDK 가 없어 돌리지 않았다 — CI `android` 잡이 본다.

## 구분력

수정을 커밋한 뒤 프로덕션 코드를 되돌려 보고 `git checkout HEAD --` 로 복구했다. 매번 `git status` 가 깨끗했다.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| Android 갈래의 앱 목록을 빈 것으로(옛 동작) | core `android_matches_its_package_list_case_sensitively`, ffi `the_chip_shows_the_profile_the_package_picks` |
| Android 도 대소문자를 가리지 않음 | core `android_matches_its_package_list_case_sensitively` |
| macOS `unmatchable` 에서 `android_package` 를 뺌 | core `an_android_only_profile_is_unmatchable_on_desktop` |
| Android 의 `window_title` 판정을 뺌 | core `a_window_title_makes_a_profile_unmatchable_on_android`, `android_matches_no_desktop_app_or_window_title_and_uses_the_default` |
| `selection::excluded` 의 Android 갈래를 `false` 로 | core `android_matches_only_package_lists_with_case`, ffi `an_excluded_package_ignores_the_selection` |
| ffi 선택 텍스트 제외에 패키지 대신 `None` | ffi `an_excluded_package_ignores_the_selection` |
| 패키지 이름 검증을 끔 | config `android_package_names_must_look_like_package_names` |
| 띄어쓰기의 문장부호를 ASCII 만 | host `a_space_goes_between_a_word_and_a_word` |
| 결과의 `insert_mode`·`press_enter` 를 늘 `AUTO`·거짓 | ffi `the_outcome_carries_the_matched_profile_and_its_output_settings` |
| Android 제외 기본값에서 Bitwarden 을 뺌 | config `default_config_file_equals_the_built_in_defaults` (ffi 시험은 통과 — 처음 값 `config.android.yaml` 이 같은 목록을 저장해 효과가 같다. 기대한 결과다) |
| `FieldInfo` 에서 `WEB_PASSWORD` 를 뺌 | `passwordFieldsAreTheFourD75Combinations` |
| 처리 끝의 「같은 연결」 판정을 뺌 | `aNewConnectionToTheSameFieldIsNotTheSameTarget` |
| 「넣기」의 같은 칸 판정을 뺌 | `aPendingResultInAnotherFieldOnlyOffersHistoryAndShowsOnce` |
| 넣지 못한 때의 `reportInsert(FAILED)` 를 뺌 | `aNewConnectionToTheSameFieldIsNotTheSameTarget`, `aResultAfterTheKeyboardWentDownIsInsertedLaterInTheSameField`, `commitTextFailingReportsFailedAndOffersInsert` |
| 가짜 파사드의 띄어쓰기에서 CJK 문장부호를 뺌 | `FakeContractTest.fakeMatchesEveryScenario` |
| 키보드 코드에 `log("… ${text.expose()}")`, 파사드 코드에 `log.info("x", t.expose())` | `:app:lintDebug`·`:core-bridge:lintDebug` 가 `TalkloftSensitiveLog` 오류로 실패 — 규칙이 두 모듈의 lint 에 실제로 걸린다 |

키보드 시험을 처음 돌렸을 때 2개가 실패했다: 짧게 탭해 핸즈프리가 된 것이 상태(`KeyboardUi.handsFree`)에 반영되지 않았다(값만 바꾸고 화면 상태를 다시 내지 않음). 고쳐서 커밋했다.

## 사람이 확인할 것 (기기, 음성 트랙 — D-75 작업 F)

android.md 「릴리스 확인」에 키보드 줄을 더했다. 이 작업 몫으로 특히:

- **포그라운드 서비스 없이 마이크가 소리를 받는지**(D-75 「확인할 것」 첫째, 제조사별). 안 되면 녹음하는 동안만 `microphone` 포그라운드 서비스를 켜는 작은 결정이 필요하다.
- 시스템 입력기 목록에 「talkloft 받아쓰기」가 보이고 켜지는지, Compose 입력 뷰가 그려지는지, 키보드를 여러 번 내렸다 올려도 그려지는지, 높이·창 인셋.
- hybrid 0.5초의 손맛, 음량 고리, 지우기 반복, 「키보드 바꾸기」(API 28 이상은 앞 키보드, 아래는 고르기 창), 엔터의 보내기·검색 동작, `press_enter`, 「앱 열기」.
- 비밀번호 칸에서 마이크가 꺼지는지, Chrome 시크릿 탭이 `IME_FLAG_NO_PERSONALIZED_LEARNING` 을 보내 「기록하지 않음」이 뜨는지.
- 처리 중 키보드를 내린 뒤 같은 칸에서 「넣기」, 다른 칸에서는 「기록에서 보기」만.
- Silero 모델이 풀려 `vad_failed` 가 나지 않는지, 16 kHz 를 주지 않는 기기의 받아쓰기.
- 프로필 자동 선택(카카오톡·Slack·Discord → 「메신저」, Gmail → 「문서」)과 **패키지 이름**(위 「패키지 이름 확인」의 확인하지 못한 것), 비밀번호 관리자의 제외(선택 텍스트는 작업 C 뒤).
- `getTextBeforeCursor` 가 `null` 인 앱(띄어쓰기를 붙이지 못함), `commitText` 가 참을 돌려주고도 들어가지 않는 앱.

## 남은 것

- **작업 C:** 미리보기 띠(`insertMode`, `preview_on_change` 판정, 기록의 `output_mode`), 선택 텍스트(`getSelectedText` → `DictationRequest.selection`, 선택 끝으로 옮기기, 비밀번호 칸에서는 읽지 않음). 시험 `previewModesAreInsertedDirectlyUntilTheStripExists` 를 그때 뒤집는다.
- **작업 D:** 「기록에서 보기」가 기록 화면을 열게(지금은 앱을 연다), 키보드 위 줄의 전송 표시(`SttDisclosure`·`PipelineDisclosure`), 「앱 열기」가 권한·음성 인식 단계로 바로 가게.
- **`RealFfiTest` 의 실제 세션 한 바퀴**는 여전히 없다 — ffi `SettingValue` 가 스칼라뿐이라 Kotlin 에서 원격 STT 제공자를 만들 수 없다(D-72 C 후속). 이번에는 새 core 의 `no_stt`, `reportInsert`, `chooseProfile`, `needsLeadingSpace` 를 계약 표로 실제 ffi 에 돌렸다.
- lint 규칙이 보지 않는 것(변수에 담은 뒤 로그, 함수 값 로그 출구 — `KeyboardController` 의 `log`)은 리뷰 몫이다.

## 지침 보고

- **무엇이 비었나:** 새 워크트리에 `apps/android/local.properties` 가 없고 셸에 `ANDROID_HOME` 이 없어, Gradle 을 돌릴 때마다 `ANDROID_HOME=$HOME/Library/Android/sdk` 를 붙였다. 개인 환경 문제라 저장소 지침에 넣을 것은 아니다 — 사람이 `~/.zshrc` 등에 `ANDROID_HOME` 을 두면 된다.

띄운 것: Gradle 데몬(빌드·시험·lint 여러 번), `cargo test` 한 번(끝까지 돌고 끝남) / 끈 것: `./gradlew --stop`. 받은 Silero 모델·ONNX Runtime 은 저장소의 `target/`(gitignore)에 있다. NDK 는 받지 않았다.

## 리뷰 반영 (2026-11-28, 판정 「고친 뒤 병합」)

| 지적 | 반영 |
| --- | --- |
| 고칠 것 1: 처리 중 내려갔다가 결과 전에 같은 칸·같은 연결로 다시 올라오면 자동 입력하고 `INSERTED` | `onFieldFinished` 가 처리 중인 발화에 `wentDown` 을 표시하고, 결과의 「같은가」 판정에 넣었다. 그런 발화는 같은 연결이 돌아와도 넣지 않고 `FAILED` + 「입력하지 못한 받아쓰기」(그 칸이면 바로 「넣기」)다. `FAILED` 를 내려간 순간이 아니라 **결과가 온 때** 보내는 까닭: 기록 행은 처리가 끝나야 생겨(`insert_unconfirmed`), 그 전의 `report_insert` 는 바꿀 행이 없어 `false` 로 버려지고 나중에 생긴 행은 `insert_unconfirmed` 로 남는다. 「넣지 않는다」는 결정은 내려간 순간에 정해진다. 리뷰어의 임시 시험을 `goingDownWhileProcessingNeverAutoInsertsEvenIfTheSameConnectionComesBack` 로 넣었다 |
| 고칠 것 2: `TalkloftSensitiveLog` 가 11 꼴 가운데 3 꼴만 잡음 | `expose()` 에서 바깥으로 올라가며 로그 호출, 예외 만들기(`Throwable` 생성자, `error`·`require`·`check`·`requireNotNull`·`checkNotNull`·`TODO`, 지연 메시지 람다), 문자열 만들기(마디 하나짜리 틀 포함한 문자열 틀, `+`, `String.plus`, `append`·`appendLine`·`insert`, `String.format`·`"…".format`)를 만나면 막는다. 11 꼴 가운데 10 꼴을 잡는다(꼴마다 lint 시험 하나, `"…".format` 과 `require {}` 람다를 더해 12). 못 잡는 꼴(변수에 담은 뒤, `listOf(…).joinToString()` 같은 일반 함수 인자, 함수 값 로그 출구)은 규칙 KDoc 「보지 않는 것」과 android.md 「`HostInfo`·로그」에 적고 시험 `testDocumentedBlindSpotsAreNotFlagged` 로 범위를 고정했다. 람다 경계(람다를 받는 호출이 내보내는 곳이 아니면 멈춤)는 `testALambdaStopsTheWalkUnlessItsCallIsASink` 가 본다. `:app` 에 예외 생성자·`error`·한 마디 틀을 넣으면 `:app:lintDebug` 가 오류 3개로 실패했다 |
| nit 1: `join(500)` 초과 뒤 녹음 스레드가 닫힌 세션에 `feed` | `feed` 람다가 모든 `Exception` 을 잡아 로그 한 줄로 끝낸다(시험 `aFeedThrowingAnyExceptionDoesNotEscapeTheMicThread`, 가짜 `throwOnFeed`) |
| nit 2: `currentInputConnection` 이 `null` 이면 앞 칸이 남음 | 그때 `onFieldFinished()` 를 부른다 |
| nit 3: 줄이 보이는 중 `restartInput` 이면 바로 치워짐 | 고치지 않았다. android.md 「키보드」의 알려진 한계와 「릴리스 확인」(기기 확인)에 적었다 |
| nit 4: `textBeforeCursor(1)` 의 짝 없는 대리 문자 | 고치지 않았다(공백을 붙이지 않는 쪽으로만 틀림). android.md 「키보드」 알려진 한계에 적었다 |
| hybrid 0.5초 | 보완 결정 없이 둔다(코디네이터 판정). `docs/adr/readme.md` 의 D-75 줄 상태 칸에 「길게 누르기 기준은 데스크톱과 같은 0.5초(D-75 작업 B)」 |
| 릴리스 노트감 둘 | android.md 「릴리스 확인」에 한 항목으로: 기존 데스크톱 프로필에는 `android_package` 가 없어 Android 가 `default` 를 씀, 새 데스크톱이 저장한 `android_package` 를 옛 판 기기가 모르는 키로 보류함 |
| 수 세기 | 위 「검증」의 `test result:` 줄 수 101개를 리뷰어는 98개로 셌다(합계는 같다). 이 기록은 로그의 `^test result` 줄을 센다 — 그 가운데 20줄은 0개 실행인 문서 시험·빈 대상이라 셈에서 줄 수만 다르다. 합계로 맞대면 된다 |

**rebase:** main(`259586b`, D-73 E·D-71 D 병합) 위로 옮겼다. 충돌은 생성물 `crates/ffi/bindings/kotlin/dev/talkloft/ffi/talkloft_ffi.kt` 하나였고 `scripts/gen-ffi-bindings.sh` 로 다시 만들어 풀었다(`bindings.ts` 도 다시 만들었다). 나머지는 저절로 합쳐졌다. rebase 뒤 두 생성기를 다시 돌려 diff 가 없음을 봤다.

**구분력(리뷰 반영분, 커밋 뒤 되돌려 봄, 복구는 `git checkout HEAD --`, 끝에 `git status` 깨끗):**

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| 「같은가」에서 `wentDown` 을 뺌 | `goingDownWhileProcessingNeverAutoInsertsEvenIfTheSameConnectionComesBack` |
| `feed` 람다를 `TalkloftException` 만 잡게 | `aFeedThrowingAnyExceptionDoesNotEscapeTheMicThread` |
| lint 의 예외 생성자·전제 조건 갈래를 뺌 | `testExceptionConstructor`, `testErrorFunction`, `testLazyRequireMessage` |
| 문자열 틀을 마디 둘 이상으로(옛 조건) | `testSingleInjectionTemplate` |
| `append`·`format`·`plus` 갈래를 뺌 | `testStringBuilderAppend`, `testStringFormat`, `testKotlinFormat`, `testStringPlus` |
| 람다 경계를 뺌 | 처음에는 아무것도 실패하지 않았다 — 그 갈래를 보는 시험이 없었다. `testALambdaStopsTheWalkUnlessItsCallIsASink` 를 더해 커밋한 뒤 다시 되돌리니 그 시험이 실패했다 |

**합친 트리의 검증(`e5ff8f3` 뒤 lint 시험 커밋까지):**

- `cargo fmt --all --check`·`cargo clippy --workspace --all-targets -- -D warnings` 통과, `check-ffi-sensitive.sh`·`check-forbidden-deps.sh` 통과, 두 바인딩 생성기 뒤 diff 없음.
- `cargo test --workspace --no-fail-fast`: `test result:` 줄 101개(0개 실행 20줄 포함) 합계 통과 2318·실패 0·무시 59, 시험 줄 `ok` 2317(병렬 출력 섞임 하나). `talkloft-ffi` 40 통과·1 무시.
- UI(CI 명령): typecheck·lint·test(346 통과·0 실패)·build 통과.
- Gradle `--rerun-tasks assembleDebug testDebugUnitTest lintDebug :lint-rules:test -Ptalkloft.hostFfiDir=target/debug` 성공: `:app` 38 통과·0 실패, `:core-bridge` 36 가운데 1 건너뜀(`openWithoutNativeLibraryIsUnavailable` — 호스트 ffi 가 있으면 건너뛴다)·0 실패, `:lint-rules` 15 통과. `TalkloftSensitiveLog` 지적 0.

띄운 것: Gradle 데몬, `cargo test` / 끈 것: `./gradlew --stop`.
