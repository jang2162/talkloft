# D-75 작업 E: Android 동기화 화면 판단 기록

- 날짜: 2026-11-28
- 범위: [D-75](../../adr/d-75-android-ime-app.md) 「구현 나누기」 E(연결·QR·첫 동기화 미리보기·상태·기기 목록·해제·끊기, `SyncWorker`, IME·설정 화면·변경 5초 뒤의 동기화)와 그 밑의 ffi 동기화 겉면([D-72](../../adr/d-72-android-ffi-boundary.md) 작업 D). D-75 작업 D 가 남긴 첫 실행 동기화 단계와 홈 준비 상태의 동기화 줄, [D-71](../../adr/d-71-self-hosted-sync.md) 작업 D 의 기록 몫(기본 꺼짐, 켤 때 대가 문장), [D-79](../../adr/d-79-sync-key-rotation-handover.md) 의 키 교체·복구.
- 설계: [FFI](../../guides/design/ffi.md) 「동기화」, [Android 앱](../../guides/design/android.md) 「동기화」.
- 무음 트랙이다. 에뮬레이터·기기를 띄우지 않았다. 기기 확인은 android.md 「릴리스 확인」의 동기화 줄(작업 F).

## 한 것

| 층 | 내용 |
| --- | --- |
| ffi (`crates/ffi/src/sync.rs`) | host `SyncDriver` 를 감싼 `sync_*` 겉면 16개, 레코드(`SyncStatusView` 등), `SyncTrigger` 와 부르는 때의 판정 `should_run`, 연결 흐름 기다림(`firstPending`), 받은 값이 설정을 바꾸면 `poll_settings` |
| 검사 | `check-ffi-sensitive.sh` 의 낱말에 `passphrase`·`link`·`invite` |
| 파사드 (`:core-bridge`) | `Talkloft` 의 동기화 메서드, `RealTalkloft`(받자마자 `SensitiveText`), `FakeSync`(대본 서버), `SyncLinkCode` |
| 앱 (`:app`) | `ui/SyncScreen.kt`·`ui/SyncLogic.kt`, `sync/SyncScheduler.kt`·`SyncWorker.kt`·`SyncNotifyingTalkloft.kt`·`LinkCodeClipboard.kt`, 홈 「동기화」 줄과 준비 상태 셋, 첫 실행 동기화 단계 켬, IME·`MainActivity` 의 트리거, 문구(values·values-ko 135개), WorkManager 2.12.0, 매니페스트 `FOREGROUND_SERVICE` 빼기 |

## 브리프에 없던 판단

1. **부르는 때의 판정은 Rust, 타이머는 Kotlin.** D-72 표가 「클라이언트에는 타이머가 없다」고 했으므로 5초 디바운스·WorkManager·IME 훅은 Kotlin 에 두고, 서버에 물을지(연결 안 함·흐름 기다림·겹침·변경 뒤 올릴 것 없음·IME 1분)는 ffi `sync_on(trigger)` 하나가 정한다. 데스크톱 `should_run` 과 같은 규칙을 Rust 시험으로 고정하고 Kotlin 이 다시 판정하지 않게 하려는 것이다.
2. **겹쳐 돌지 않게:** `sync_on` 끼리는 ffi 의 원자 깃발로 늦게 온 쪽이 바로 `null`(서버에 묻지 않음)이고, 「지금 동기화」·첫 동기화처럼 사람이 누른 것이 돌고 있으면 host 의 `running` 을 보고 넘긴다. 사람이 누른 「지금 동기화」는 판정 없이 host 잠금에서 기다린다. IME·워커·화면은 같은 프로세스의 같은 `TalkloftCore` 를 쓰므로(D-72 「앱 프로세스에 하나」) 프로세스 사이 잠금은 두지 않았다.
3. **IME 의 1분은 마지막으로 서버에 물은 때부터 잰다.** D-72 는 「마지막 동기화에서 1분」이라 했다. 마지막 성공(`last_synced_at`)으로 재면 오프라인일 때 키보드를 띄울 때마다 요청이 나가므로, 이 프로세스에서 마지막으로 `sync_on` 이 물은 때로 잰다. 프로세스가 새로 뜨면 첫 IME 는 묻는다.
4. **연결 흐름 기다림은 메모리에만.** 데스크톱 `sync_first_pending` 과 같이 설정 DB 에 두지 않는다. Android 는 프로세스가 자주 죽으므로 흐름 중에 죽으면 다음 주기가 합치기로 돈다 — 데스크톱 앱을 다시 켤 때와 같은 결과다. 동기화 화면을 다시 열었을 때 아직 기다리면 흐름을 ②부터 보이고 ③(복구 암호문구)은 건너뛴다(어느 기기로 붙었는지 잊었으므로, 첫 기기의 암호문구를 말없이 바꾸지 않는 쪽).
5. **흐름을 떠나는 때:** 동기화 화면은 뒤로 가기(위 단추·시스템)만 「떠남」으로 본다. 첫 실행 단계는 구성이 사라질 때 보되 화면 돌리기(`isChangingConfigurations`)는 뺀다 — 돌리기로 기다림이 풀리면 사람이 바꾸기를 고르는 사이에 합치기가 먼저 돌 수 있다.
6. **연결 코드 클립보드:** 데스크톱처럼 60초 뒤 「아직 그 코드면」 지운다. 표는 라벨과 `ClipDescription.timestamp` 다. Android 10 이상은 앞에 있지 않은 앱이 클립보드를 읽지 못해 그 판정을 할 수 없다 — 그때는 지우지 않고 기다렸다가 앱이 다시 앞에 올 때(`MainActivity.onResume`) 본다. 모르고 지우면 사람이 다른 앱에서 복사한 것을 지울 수 있어 그쪽을 골랐다. 대가: 복사 뒤 곧장 다른 앱으로 가서 돌아오지 않으면 코드가 클립보드에 남는다(13 이상은 민감 표시로 미리보기에 보이지 않고, 연결 코드는 10분·한 번이다).
7. **WorkManager 권한:** 합친 매니페스트에 WorkManager 가 `WAKE_LOCK`·`RECEIVE_BOOT_COMPLETED`·`FOREGROUND_SERVICE` 를 더한다. android.md 가 이 판단을 작업 E 에 맡겼다. 앞의 둘은 남겼다 — 재부팅 뒤 주기 작업을 다시 거는 데 `RECEIVE_BOOT_COMPLETED` 가 필요하고(빼면 D-72 사용자 결정 4 의 15분 주기가 재부팅에서 끊긴다), 둘 다 사람에게 묻지 않는 일반 권한이다. `FOREGROUND_SERVICE` 는 `tools:node="remove"` 로 뺐다(포그라운드 작업을 쓰지 않는다). D-75 「권한 목록」(확정)은 다섯 개를 적었으므로 이것은 그 목록을 넓힌 것이다 — 리뷰 판정대로 보완 결정 [D-81](../../adr/d-81-android-workmanager-permissions.md) 로 옮겼다(`RECEIVE_BOOT_COMPLETED` 도 빼는 길은 고르지 않은 쪽에 적었다).
8. **변경 알림은 파사드를 감싸서.** 화면마다 「바뀜」을 부르게 하지 않고 `TalkloftApp` 이 연 파사드를 `SyncNotifyingTalkloft` 로 감싸 성공한 동기화 몫 쓰기만 알린다. 기록 몫(켰을 때)의 행도 올릴 것이라 받아쓰기 결과 알림·고치기·지우기도 알린다 — 몫이 꺼져 있으면 올릴 것이 없어 `CHANGED` 는 서버에 묻지 않는다.
9. **기록 몫을 켤 때:** 대가 문장(데스크톱 `historyCost` 와 같은 뜻)을 몫 줄 아래에 늘 보이고, 켜려면 스위치 뒤 「켜기」를 한 번 더 누른다. 끄는 것은 한 번이다.
10. **실제 서버 시험의 포트:** 「워크트리 전용 포트」는 `127.0.0.1:0`(OS 가 고르는 임의 포트)으로 했다. 다른 워크트리의 시험·사람의 서버와 겹치지 않고, 시험이 끝나면 서버를 멈추고 그 스레드를 기다린다. 서버는 바이너리와 같은 `talkloft_sync_server::serve`·`Db` 를 임시 데이터 폴더로 쓴다. D-72 작업 D 가 적은 「메모리 서버로 두 기기 수렴」은 이 실제 서버 시험으로 대신했다.
11. **연결 전 상태에는 몫이 없다.** host `status` 가 연결 전에는 몫 목록을 싣지 않는다. 화면은 연결 뒤에만 몫을 보이므로 그대로 두고 계약 시험(가짜·실제)에 고정했다.
12. **복구 암호문구는 Rust 가 거절한다.** 화면은 12자(NFC 뒤 글자 수, 데스크톱 `passphraseOk` 와 같음)보다 짧으면 단추를 끄고 안내하지만, 판정의 원본은 sync 크레이트이고 짧으면 `Sync { recovery }` 다.
13. **설정 화면 트리거에 1분 간격(리뷰 반영).** `MainActivity.onResume` 은 앱 전환·권한 창·QR·시스템 설정에서 돌아올 때마다 불려 D-72 「설정 화면을 열 때」보다 훨씬 잦다. `onCreate` 로 좁히면 앱을 오래 뒤에 두었다가 돌아온 때를 놓치므로, IME 와 같은 1분 간격(마지막으로 물은 때 기준)을 `SETTINGS_OPENED` 에도 둔다(ffi `should_run`). 연결 흐름을 떠난 뒤의 「곧 한 번」은 그 간격에 걸리지 않게 `PERIODIC` 으로 부른다.
14. **받은 값의 반영을 시험으로 고정(리뷰 반영).** `after_sync` 의 `poll_settings` 를 지워도 걸리는 시험이 없었다. 실제 서버 시험이 A 에 대상 앱이 있는 프로필을 두고, B 의 첫 동기화·평소 동기화 뒤 실행 중 구성의 매처(`choose_profile`, 키보드 칩과 받아쓰기 시작이 쓰는 것)가 그 패키지를 고르는지 본다. 저장된 설정(`dictionary()` 등)만 보던 단언은 이것을 놓쳤다.
15. **동기화 비밀의 로그 카나리아를 상시 시험으로(리뷰 반영).** 리뷰어가 임시로 돌린 Trace 카나리아를 `sync_secrets_stay_out_of_the_log` 로 넣었다. workspace.md 「시험」 규칙대로 자식 프로세스(`talkloft_core::test_support::run_log_child`)에서 Android 와 같은 전역 로그 출구를 건다.

## 비밀이 남지 않는 것

- ffi 레코드: 연결 코드는 `SyncLinkCodeView.linkCode: SensitiveText`. 입력은 모두 `SensitiveText` 인자. `check-ffi-sensitive.sh` 에 `passphrase`·`link`·`invite` 를 더했다. **위반 사본 실증:** 생성 Kotlin 사본에서 `linkCode` 를 `kotlin.String` 으로 바꾸면 새 검사는 실패(`link`), 옛 검사(커밋 앞 판)는 통과 — 구분력이 있다. `recoveryPassphrase: String?`·`inviteUrl: List<String>` 를 넣은 사본도 실패.
- Kotlin: 파사드는 `CharSequence` 로 받아 `RealTalkloft` 가 바로 감싸고 닫는다. 화면은 `remember` 만 쓴다 — `SyncScreensTest.theLinkCodeIsDrawnAndCopiedButNeverSavedInScreenState` 가 `SaveableStateRegistry.performSave()` 결과에 연결 코드·암호문구가 없음을 본다. 로그에는 오류 코드만(`sync <때> failed: <code>`).
- Rust 로그: 동기화 오류는 `kind` 만(`sync call failed`). host 의 연결 코드 `Debug` 는 만료 시각만.

## 검증

| 명령 | 결과 |
| --- | --- |
| `cargo fmt --all --check` | 통과 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 통과 |
| `cargo test --workspace --no-fail-fast` | 통과 2423·실패 0·무시 61(시험 묶음 106). 새 `sync_tests` 4개 포함 |
| `scripts/check-ffi-sensitive.sh` | 통과(1 파일). 위반 사본 셋은 실패 |
| `scripts/check-forbidden-deps.sh` | 통과(ffi 의 새 의존 `talkloft-sync-server` 는 dev 의존이라 보지 않는다) |
| `scripts/gen-ffi-bindings.sh` 뒤 `git diff` | 커밋한 바인딩과 같음 |
| `./gradlew assembleDebug testDebugUnitTest lintDebug :lint-rules:test --rerun-tasks -Ptalkloft.hostFfiDir=target/debug` | 통과. `:app` 106·`:core-bridge` 37(건너뜀 1 — `.so` 없는 열기는 호스트 ffi 가 있으면 건너뛴다)·`:lint-rules` 15, 실패 0. `RealFfiTest` 12 실행(건너뜀 0) — 새 동기화 시나리오 둘이 실제 ffi 에 돌았다 |

구분력(수정을 커밋한 뒤 프로덕션 코드를 되돌려 `--no-fail-fast`, 복구는 `git checkout HEAD -- <파일>`, 복구 뒤 `git status` 깨끗):

| 되돌림 | 실패한 시험 |
| --- | --- |
| `should_run` 의 `Changed` 가 올릴 것을 보지 않음 | `the_trigger_asks_the_server_only_when_it_should`, 실제 서버 시험 |
| `sync_connect` 가 흐름 기다림을 켜지 않음 | 실제 서버 시험 |
| `sync_on` 의 겹침 깃발 없앰 | 실제 서버 시험(두 트리거가 둘 다 돎) |
| IME 1분 간격 없앰 | 판정 표, 실제 서버 시험 |
| `SyncNotifyingTalkloft.addTerm` 이 알리지 않음 | `SyncSchedulerTest` 둘 |
| 클립보드가 다른 것이 올라와도 지움 | `LinkCodeClipboardTest.somethingCopiedLaterIsLeftAlone` |
| 기록 몫을 한 번에 켬 | `historySyncNeedsASecondPressAfterTheCostSentence` |
| 회전 암호문구 칸을 `rememberSaveable` 로 | `theLinkCode…NeverSavedInScreenState`(「암호문구가 저장 상태에 없다」) |
| 흐름을 떠날 때 `syncLeaveFlow` 를 부르지 않음 | `leavingTheFlowReleasesTheWaitAndAsksForASync` |
| 매니페스트의 `FOREGROUND_SERVICE` 빼기 없앰 | `ManifestTest.requestedPermissionsAreExactlyTheD75List` |
| 워커의 네트워크 조건 없앰 | `SyncWorkerTest` |

### 리뷰 반영 뒤 (main e1b2292 위로 rebase 한 합친 트리)

| 명령 | 결과 |
| --- | --- |
| `cargo fmt --all --check`·`cargo clippy --workspace --all-targets -- -D warnings` | 통과 |
| `cargo test --workspace --no-fail-fast` | 통과 2439·실패 0·무시 66(시험 묶음 106). 새 카나리아 시험과 그 자식(자식은 `ignored` 로 센다) 포함 |
| `check-ffi-sensitive.sh`·`check-forbidden-deps.sh`, 바인딩 재생성 diff | 통과, 통과, diff 없음 |
| `./gradlew assembleDebug testDebugUnitTest lintDebug :lint-rules:test --rerun-tasks -Ptalkloft.hostFfiDir=target/debug` | 통과. `:app` 106·`:core-bridge` 37(건너뜀 1)·`:lint-rules` 15, 실패 0, `RealFfiTest` 12 실행. 뒤에 `./gradlew --stop` |

리뷰 반영의 구분력(커밋 뒤 되돌림, 복구는 `git checkout HEAD -- crates/ffi/src/sync.rs`, 복구 뒤 `git status` 깨끗):

| 되돌림 | 실패한 시험 |
| --- | --- |
| `after_sync` 의 `poll_settings` 없앰 | 실제 서버 시험(B 의 매처가 받은 프로필을 고르지 않음) |
| `SETTINGS_OPENED` 의 1분 간격 없앰 | 판정 표, 실제 서버 시험 |
| `sync_connect` 에 입력을 `debug!` 로 남김 | `sync_secrets_stay_out_of_the_log`(자식 시험이 실패) |

## 사람이 확인할 것

android.md 「릴리스 확인」의 동기화 줄(작업 F): 데스크톱 QR 을 Android 로 읽기·반대로, 클립보드 미리보기 가림과 1분 지우기(앞에 둔 채, 뒤로 보냈다 돌아온 뒤), 키보드·사전 변경 뒤 다른 기기에 오는 시간, 재부팅 뒤 주기 작업, WorkManager 주기가 밀리는 정도, 해제·키 교체 뒤 화면, 저사양 기기의 Argon2id 시간.

## 남은 것

- 열린 동기화 화면에 상태가 바뀐 것을 알리기(데스크톱 `SyncChanged` 의 자리). 지금은 누른 뒤에만 다시 읽는다.
- 「없는 언어 팩」 줄은 동기화 화면으로 간다 — Android 첫 판에 팩 가져오기가 없어서다(D-75). 가져오기가 생기면 그 화면으로.
- **check-ffi-sensitive 는 함수 인자를 보지 않는다.** 동기화 비밀의 입구는 전부 함수 인자(`SensitiveText`)라 새 낱말이 지키는 것은 `linkCode` 필드 하나다 — 인자를 `String` 으로 바꿔도 검사가 통과한다(리뷰가 `syncSetRecovery(passphrase: kotlin.String)` 사본으로 확인). ffi.md 「검사」의 「보지 않는 것」에 적었다. 인자까지 보게 하려면 스크립트가 함수 머리(`fun \`이름\`(…)`)의 인자도 같은 낱말로 보게 고친다.
- **흐름 중 죽은 첫 기기의 복구 암호문구:** 초대로 붙은 첫 기기가 ③ 전에 죽으면 다시 연 흐름은 ③ 을 건너뛰어 복구본 없이 끝나고, 상태에 「복구본 없음」 표시가 없어 따로 알리지 않는다(「복구 암호문구 바꾸기」 칸은 늘 있다). 서버에 복구본이 있는지 묻는 겉면이 생기면 상태에 싣고 화면이 알린다.
- **클립보드 기다림은 메모리에만 있다.** 복사 뒤 60초 안에 프로세스가 죽으면 지울 일을 잊는다(13 이상은 OS 가 1시간 뒤 비운다). 기본 키보드가 talkloft 면 뒤에서도 클립보드를 읽을 수 있어 60초에 지운다(리뷰).
