# D-75 작업 D: Android 앱 화면 — 판단 기록

- 날짜: 2026-11-28
- 브랜치: `feat/android-screens-d`(시작 `3a3147e`)
- 원본: [D-75](../../adr/d-75-android-ime-app.md) 「구현 나누기」 D, 설계 [Android 앱](../../guides/design/android.md) 「화면」, [FFI](../../guides/design/ffi.md) 「설정 화면」, [첫 실행 안내](../../guides/design/onboarding.md)
- 트랙: 무음(빌드·JVM·Robolectric). 에뮬레이터·기기는 띄우지 않았다.

## 한 것

| 커밋 | 내용 |
| --- | --- |
| `cc2ec07` | ffi 겉면: `SettingValue::Map`(제공자 정의를 맵 하나로), `DeviceSettingsView` 의 제공자 목록·`llm.timeout_ms`·기록 칸, `ProfileView` 의 대상 앱·창 제목·이 기기 STT 없음·통합 처리·릴레이 없음, `check_stt`, `language_settings`·`set_dictation_language`, `history`·`history_detail`·`delete_history`·`save_correction`, `diagnostics_settings`. Rust 시험 6개(`screens_tests.rs`), 바인딩 재생성 |
| `51364c6` | Kotlin 파사드(`Talkloft`·`RealTalkloft`·`FakeTalkloft`)에 같은 겉면, 기록·진단 사본의 파사드 타입(`HistoryEntry`·`HistoryDetail`·`DiagnosticsFile`), 계약 표 시나리오 5개(가짜·실제 모두) |
| `f473845` | 앱 화면(`ui/`): 첫 실행·홈 준비 상태·음성 인식·정리·릴레이·프로필·사전·기록·일반·판 정보와 라이선스, 키 칸 `FLAG_SECURE`, QR 읽기(CameraX + ZXing)·그리기, 키보드 위 줄 전송 표시, 릴레이 폴백 실패 문구, 「기록에서 보기」, 앱 아이콘, ONNX Runtime 고지 자산, 문구 두 벌 |
| `33e38fd` | 시험(`LogicTest`·`CodecTest`·`ScreensTest`·키보드 시험 2개), `THIRD_PARTY_NOTICES.md` 의 틀린 sha256 고침 |
| (이 커밋) | 설계 문서(android.md 「화면」·시험 표·릴리스 확인, ffi.md 「설정 화면」), 이 기록 |

## 브리프에 없던 판단

1. **ffi 를 「최소」보다 넓게 더했다.** 브리프는 stt.providers 를 만드는 겉면만 짚었지만, D-72 「무엇을 내보내는가」의 기록(목록·한 발화·수정 로그)·진단 겉면이 아직 없었고 기록 화면·진단 내보내기는 그것 없이 만들 수 없다. 설계(D-72 표)에 이미 있는 겉면이라 결정을 바꾸지 않는다고 보고 더했다. 데스크톱 `apps/desktop/src-tauri/src/history.rs` 의 보일 결과 순서·「같으면 쓰지 않음」 규칙을 ffi `screens.rs` 에 옮겨 적었다(앱 크레이트라 ffi 가 쓰지 못한다) — 두 곳이 갈릴 수 있다(남은 것).
2. **맵 값은 `SettingValue::Map { entries: [SettingEntry { key, value }] }`(재귀).** uniffi 0.33 이 재귀 레코드를 받는 것을 빌드로 확인했다. 칸마다 쓰는 길(`stt.providers.home.kind` → `base_url` …)은 첫 쓰기가 「`base_url` 없음」으로 검증에 걸려 안 된다. 이미 있는 제공자는 화면이 칸마다 써서 화면에 없는 키(`timeout_ms` 등)를 지킨다.
3. **(리뷰 반영에서 바뀜 — 아래) 진단 사본은 `export(redact: true)` 한 단계.** 데스크톱 진단은 그 뒤 runtime `sanitize_config`(가린 글에 평문 비밀이 남았는지 다시 대조)를 한 번 더 한다. 그 함수는 runtime 에 있고 ffi 는 runtime 을 들이지 못한다(금지 의존). 설정 DB 의 값은 쓰기 경로가 평문 키를 거절하므로 첫 단계로 닫힌다고 보고 옮기지 않았다. 사본은 프롬프트 사용자 층이 들 수 있어 `SensitiveText` 로 건넌다.
4. **(리뷰 반영에서 바뀜 — 아래) 받아쓰기 언어 쓰기 순서.** 주 언어가 바뀌면 혼용을 비우고 → 주 언어 → 혼용. 없는 팩은 쓰기 전에 거절하고, 주 언어 쓰기가 거절되면 비운 혼용을 되돌린다. 세 쓰기는 한 트랜잭션이 아니다(host 쓰기 경로에 묶음 쓰기가 없다).
5. **첫 실행의 동기화 단계(5)는 숨겼다.** 동기화 화면은 작업 E 몫이라 빈 단계를 사람에게 보이지 않으려고 `SYNC_STEP_AVAILABLE = false` 로 두었다(진행이 「n / 5」). 작업 E 가 켠다.
6. **(리뷰 반영에서 바뀜 — 아래) 앱별 언어는 Android 13 이상만.** D-75 「언어」는 13 아래를 AndroidX AppCompat 의 앱별 언어로 한다고 적었지만, 그 길은 `AppCompatActivity`·AppCompat 테마가 필요해 Compose `ComponentActivity` 인 이 앱에 의존과 화면 틀이 한 겹 는다. 13 아래는 「시스템 언어를 따라요」 한 줄로 두었다. **D-75 와 다르다** — 13 아래 기기에서 앱 언어를 따로 고를 쓸모가 보이면 AppCompat 을 들인다(코디네이터 판정 필요).
7. **진단 정보는 공유 창에 글로.** 파일(zip)을 만들지 않고 `ACTION_SEND`(`text/plain`, `EXTRA_TEXT`)로 보낸다 — `FileProvider` 와 캐시 파일 없이 「앱이 파일로 남기지 않는다」를 지킨다. 로그 500줄 + 설정 사본은 수십 KB 라 인텐트 한도(약 1 MB) 안이다.
8. **ONNX Runtime 고지 원문을 커밋했다.** `ThirdPartyNotices.txt`(325,054 바이트)는 저장소에 없었다. 같은 판 PyPI 배포본(`onnxruntime-1.24.2-cp312-cp312-macosx_14_0_arm64.whl`, sha256 `d8a50b422d45c0144864c0977d04ad4fa50a8a48e5153056ab1f7d06ea9fc3e2` = PyPI JSON)에서 꺼내 `app/src/main/assets/notices/` 에 두었다. 원문 sha256 은 앞 작업이 적은 값과 같다. **`THIRD_PARTY_NOTICES.md` 의 줄임 표기가 틀려 있었다**(`0e07b95f…fee2`, 실제 끝은 `…cee2`) — 새 시험 `CodecTest` 가 잡았고, 두 줄을 전체 64자로 고쳤다.
9. **준비 상태에서 LLM 키 없음은 세지 않는다.** 새 Android 기본 체인 맨 앞이 키 없는 `anthropic-fast` 라 늘 할 일이 된다. 원격 STT 의 키 없음만 센다. 「STT 없음」은 기기 `stt.remote` 와 통합 처리 릴레이만 본다(프로필 `stt.remote` 로만 받아쓰는 설정은 「없음」으로 보인다 — 남은 것).
10. **키보드 위 줄의 릴레이에는 구름을 붙이지 않는다.** 업스트림이 클라우드인지는 연결 확인 결과가 있어야 안다(`PipelineDisclosure.cloudVendors`). 키보드가 뜰 때마다 네트워크를 묻지 않으려고(규칙 11) 호스트만 보인다.
11. **CameraX 1.6.2·ZXing 코어 3.5.3.** CameraX 1.6.2 는 2026-01-29 판(2주 넘음)이고 `compileSdk 36` 으로 AAR 판 검사를 지났다. ZXing 3.5.4(2025-11)도 2주가 지났지만 앞 판 3.5.3 으로 두었다(바뀐 것이 빌드 쪽이라 이득이 없다).

## D-75·브리프와 다른 것

- (처음 판) D-75 「언어」의 13 아래 AppCompat: 위 판단 6. 리뷰 반영에서 AppCompat 없이 D-75 대로 넣었다(아래). 내장 팩은 main(`e7d1f3f`)에 영어 팩 `packs/en`(실험)이 들어와 D-75 와 같아졌다.

## 구분력

수정을 커밋한 뒤(`33e38fd`) 프로덕션 코드를 되돌려 `--no-fail-fast` 로 돌리고 `git checkout HEAD --` 로 복구했다. 매번 `git status` 깨끗.

| 되돌림 | 실패한 시험 |
| --- | --- |
| `SecretField` 가 `SecureWindow()` 를 부르지 않음 | `ScreensTest.theSttKeyFieldIsSecureWhileShownAndEmptiesAfterSaving` |
| 릴레이 연결 직후 `pipeline.mode: integrated` 를 씀 | `ScreensTest.aRelayConnectionWaitsForThePersonToConfirmIntegratedProcessing`, `…turningIntegratedOffBeforeConfirmingWritesNothing` |
| 첫 실행 단계 기록을 저장하지 않음 | `ScreensTest.theFirstRunMovesStepsAndRecordsThemWithoutWritingSettings` |
| 음성 인식 칸이 늘 제공자 맵 하나로 씀 | `LogicTest.anUnchangedProviderWritesNothingAndAChangedFieldWritesOnlyThatField` |
| 실패 알림이 `relayOutcome` 을 보지 않음 | `KeyboardControllerTest.aFailedRelayFallbackSaysTheRelayWasUnreachable` |
| 위 줄 전송 표시를 늘 `null` | `KeyboardControllerTest.theTopLineShowsWhereThisUtteranceGoes` |
| QR 읽기가 행 간격을 무시 | `CodecTest.aDrawnQrReadsBackAndNoiseReadsNothing` |
| (Rust) 같은 글이어도 수정 로그를 남김 | `history_lists_shows_corrects_and_deletes` |
| (Rust) 진단 사본 `redact: false` | `the_diagnostics_settings_copy_is_redacted` |
| (Rust) `integrated_without_relay` 를 늘 거짓 | `profiles_carry_the_android_screen_flags` |
| (Rust) `SettingValue::Map` 을 `Null` 로 | 맵을 쓰는 시험 넷(위 셋과 `a_remote_stt_provider_is_written_as_one_map_and_read_back`·`the_stt_check_reports_…`) |
| (Rust) 없는 팩 사전 검사만 끔 | **실패하지 않았다** — 주 언어 쓰기가 같은 `invalid`/`language.primary` 로 거절되고 되돌리기가 혼용을 되살려 결과가 같다 |
| (Rust) 사전 검사와 되돌리기를 함께 끔 | `the_dictation_language_switches_primary_and_mixed_in_a_valid_order`(혼용이 빈 채 남음) |
| (Rust) 되돌리기만 끔 | 통과(사전 검사가 막는다) — 둘은 서로를 받치는 이중 방어다 |

## 검증

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음.
- `cargo test --workspace --no-fail-fast`: 결과 줄 104개 합계 통과 2406·실패 0·무시 60(ffi `screens_tests` 6개 포함).
- `scripts/check-ffi-sensitive.sh`·`scripts/check-forbidden-deps.sh` 통과. `scripts/gen-ffi-bindings.sh` 뒤 바인딩 diff 없음(재생성분은 `cc2ec07` 에 커밋).
- `ANDROID_HOME=~/Library/Android/sdk ./gradlew assembleDebug testDebugUnitTest lintDebug :lint-rules:test --rerun-tasks -Ptalkloft.hostFfiDir=target/debug`: 성공(116 작업 실행). `:app` 79 통과, `:core-bridge` 36 가운데 1 건너뜀(`.so` 없는 열기 — 호스트 ffi 가 있어서)·`RealFfiTest` 12 실행, `:lint-rules` 15, 실패 0. lint 오류 없음(경고는 의존 판·`targetSdk` 등 앞부터 있던 종류). 끝에 `./gradlew --stop`.
- 띄운 것: Gradle 데몬, 시험 안 wiremock / 끈 것: 둘 다(`./gradlew --stop`, 시험 종료).
- 주의: `mipmap-anydpi-v26` → `mipmap-anydpi` 로 옮긴 뒤 증분 빌드가 `processDebugResources` 에서 「`mipmap/ic_launcher` 없음」으로 한 번 실패했다. `--rerun-tasks` 로는 통과한다(낡은 중간물).

## 사람이 확인할 것(기기, 음성 트랙 — 작업 F)

android.md 「릴리스 확인」의 「화면(작업 D)」 줄 전부. 특히: `FLAG_SECURE` 가 최근 앱 미리보기·화면 녹화를 실제로 막는지, CameraX 미리보기와 실제 QR(데스크톱·릴레이 화면) 인식, 시스템 입력기 설정에서 돌아온 뒤 상태가 바뀌는지, 기록 복사의 클립보드 미리보기 가림(13 이상), 공유 창, 앱별 언어 화면, ONNX Runtime 고지(약 320 KB)를 펼칠 때 느린지, 앱 아이콘(적응형·단색).

## 남은 것

- 준비 상태의 동기화 보류·가져온 팩 없음(작업 E·동기화 겉면 뒤), 프로필 `stt.remote` 만 있는 설정의 「STT 없음」 판정.
- 첫 실행의 동기화 단계와 동기화 화면(작업 E, `QrScanner`·`QrImage` 를 쓴다).
- 기록 규칙(보일 결과·같으면 쓰지 않음)이 데스크톱 `history.rs` 와 ffi `screens.rs` 두 곳에 있다 — host 로 옮겨 하나로 쓰기.
- **배포 전에 필요하다:** Cargo 의존 라이선스 목록이 앱에 없다(도구가 생기면 같은 자산으로, android.md 「릴리스 확인」).
- `SttProviderView`·`LlmProviderView` 의 `baseUrl` 은 평범한 `String` 이라 레코드 `toString` 에 주소가 찍힌다(userinfo·쿼리에 키가 든 주소면 키도). `check-ffi-sensitive` 의 낱말 밖이다 — 그 레코드를 로그에 넣지 않는 것을 리뷰가 본다(android.md 「릴리스 확인」).
- `RealFfiTest` 의 세션 겉면: 이제 `SettingValue.Map` 으로 원격 STT 를 만들 수 있다(ffi.md 「다음 작업이 더할 자리」 C 후속).

## 리뷰 반영 (2026-11-28, 판정 「고친 뒤 병합」)

main `e7d1f3f`(D-76 작업 D: 영어 팩 내장) 위로 충돌 없이 옮긴 뒤 넣었다.

| 지적 | 반영 |
| --- | --- |
| 1. 13 아래 앱별 언어 | 리뷰어 대안(`ui.language` 를 `attachBaseContext` 에서)은 D-75 「언어」(Android 는 `ui.language` 를 읽지도 쓰지도 않음)와 부딪히고, `attachBaseContext` 가 core 를 열기 전에 돌아 막혀 멈추고 물었다. 코디네이터 판정 A: 앱 SharedPreferences `app_locale`(system·ko·en, 백업 끔)에 두고 `MainActivity`·IME 서비스의 `attachBaseContext` 에서 `createConfigurationContext` 로 적용, 고르기는 13 아래에서만 일반 화면에. 시험 `AppLocaleTest` 2개, 설정 DB·`ui.language`·진단 사본에 없음을 `ScreensTest.theAppLanguagePickerNeverTouchesTheSettingsDatabase` 가 고정한다. 결정 문서는 없다(D-75 를 그대로 지킨다) |
| 2. 영어 팩 | `LanguagePackView.experimental`, 안정 팩 먼저(데스크톱 `dictation_view` 와 같은 안정 정렬), 화면은 「English · 실험」. 받아쓰기 언어는 쓰기 하나(`Change::Batch`)가 됐다 — 앞 판의 「혼용 비우기 → 주 언어 → 혼용」 세 쓰기와 되돌리기를 걷었다(판단 4 대체). 기본값(주 언어 `ko`, 혼용 `[en]`)은 키를 지운다(language-packs.md 「설정 화면」). 시험: Rust 언어 시험(정렬·한 번의 쓰기·키 삭제), 계약 시나리오 「stable packs first」, `ScreensTest.anExperimentalPackIsMarkedAndListedAfterTheStableOne` |
| 3. 기본값 굳힘의 구분력 틈 | `ScreensTest.turningADefaultOnBackRemovesTheKeyInsteadOfWritingTheDefault`: 기록 켜기·프로필 켜기·릴레이 통합 처리 끄기가 키를 지우는지. 가짜 파사드의 `removeProfileKey("enabled")` 가 켜짐으로 돌아가지 않던 어긋남도 고쳤다 |
| 4. 진단 사본 두 번째 단계 | runtime `logging/secrets.rs`(`sanitize_config`)를 config `sanitize.rs` 로 옮겨(runtime 은 다시 내보내기만, 데스크톱 동작 같음) ffi `diagnostics_settings` 가 `export(redact: true)` 뒤 같은 함수를 부른다(판단 3 대체). 키 이름 규칙은 runtime 에 있던 사본 대신 config `de::is_secret_name` 하나를 쓴다(두 사본의 본문은 같았다). 시험: ffi `the_second_redaction_pass_masks_secret_names_and_withholds_unreadable_files`(카나리아) |
| 4의 덤 — 데스크톱 결함 | 옮기며 맞붙여 보니 첫 단계가 URL 쿼리를 `?<redacted>` 로 바꾼 사본을 두 번째 단계가 다시 읽으면 `<redacted>` 를 「남은 비밀」로 세어 그 파일을 통째로 뺐다 — 데스크톱 진단 zip 도 같은 순서라 쿼리 붙은 주소가 있는 `config.yaml` 이 빠지고 있었다. 가림 표시와 똑같은 값은 세지 않게 고쳤다. 시험 config `an_already_redacted_copy_is_kept` |
| 5. 기록만 | 위 「남은 것」과 android.md 「릴리스 확인」의 「배포 전에 할 것」 |
| 6. 잔손질 | android.md 「다음 작업이 더할 자리」의 낡은 「`SettingValue` 는 스칼라뿐」, `app/build.gradle.kts` 의 `NoticesTest` → `CodecTest` |

구분력(수정을 `80b9d0a`·이 반영 커밋에 넣은 뒤 되돌리고 `git checkout HEAD --` 로 복구, 매번 `git status` 깨끗):

| 되돌림 | 실패한 시험 |
| --- | --- |
| (Rust) 주 언어 `ko` 도 값으로 씀 | `the_dictation_language_switches_primary_and_mixed_in_a_valid_order`(저장된 키 `["primary"]`) |
| (Rust) 안정 팩 먼저 정렬을 뺌 | 같은 시험(`[("en", true), ("ko", false)]`) |
| (Rust) 두 번째 단계를 건너뜀 | `the_second_redaction_pass_masks_secret_names_and_withholds_unreadable_files` |
| (config) 가림 표시도 비밀로 셈 | `an_already_redacted_copy_is_kept` |
| 기록 켜기를 `setSetting(true)` | `turningADefaultOnBackRemovesTheKeyInsteadOfWritingTheDefault` |
| 프로필 켜기를 `setProfileKey(enabled, true)` | 같은 시험 |
| 통합 처리 끄기를 `setSetting(steps)` | 같은 시험 |
| 실험 표시를 뺌 | `anExperimentalPackIsMarkedAndListedAfterTheStableOne` |
| `AppLocale.wrap` 이 늘 문맥을 그대로 | `AppLocaleTest.belowThirteenTheChosenLanguageWinsOverTheSystem` |

검증(합친 트리, main `e7d1f3f` 위): `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음, `cargo test --workspace --no-fail-fast` 결과 줄 105개 합계 통과 2415·실패 0·무시 60, `check-ffi-sensitive`·`check-forbidden-deps` 통과, 바인딩 재생성 diff 없음. `ANDROID_HOME=~/Library/Android/sdk ./gradlew assembleDebug testDebugUnitTest lintDebug :lint-rules:test --rerun-tasks -Ptalkloft.hostFfiDir=target/debug` 성공(116 작업 실행): `:app` 84, `:core-bridge` 36 가운데 1 건너뜀·`RealFfiTest` 12 실행, `:lint-rules` 15, 실패 0. 끝에 `./gradlew --stop`. 띄운 것: Gradle 데몬, 시험 안 wiremock / 끈 것: 둘 다.

