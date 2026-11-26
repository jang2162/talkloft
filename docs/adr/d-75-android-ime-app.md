# D-75 Android IME 앱

- 상태: 제안 (2026-11-26). 사용자 결정: 2단계([phase2](../guides/plan/phase2.md)) 가운데 iOS·Windows 를 뺀 나머지를 진행하고, 이 결정은 「모바일」의 Android 몫과 「2단계 로드맵」 5(Android IME: 서버·API 제공자 기본, 소형 로컬 STT 선택)를 정한다. 2단계 결정은 이것으로 끝난다. 갈리는 여덟 자리는 「사용자 결정 필요」에 모았고, 본문은 작성자 추천 쪽으로 썼다. 확정되면 [D-72](d-72-android-ffi-boundary.md)(세션 시작 선택 칸을 더함, 「다음 결정에 넘김」의 D-75 몫)·[D-73](d-73-cloud-stt-and-shared-routing.md)(Android 「음성 인식」 화면)·[D-74](d-74-model-relay-and-integrated-pipeline.md)(Android 첫 실행의 릴레이 단계)·[D-16](d-16-hotkeys-profiles.md)(프로필 대상 앱에 Android 패키지)·[D-20](d-20-selection-context.md)(Android 의 선택 텍스트 읽기)·[D-70](d-70-desktop-ui-languages.md)(Android 화면 언어)을 보완한다.
- 원본: [phase2](../guides/plan/phase2.md) 「모바일」·「통합 처리 모드 (선택)」·「보안과 프라이버시」·「2단계 로드맵」 5, [D-72](d-72-android-ffi-boundary.md)(`talkloft-ffi`·`DictationSession`·`SensitiveText`·콜백·`noBackupFilesDir`·Keystore, 「다음 결정에 넘김」), [D-71](d-71-self-hosted-sync.md)(기기 연결·QR, WorkManager 주기는 D-72 사용자 결정 4), [D-73](d-73-cloud-stt-and-shared-routing.md)(`RemoteSttSource`, 이 기기 STT 없음, `SttDisclosure`), [D-74](d-74-model-relay-and-integrated-pipeline.md)(모바일 기본은 단계별로 시작, 릴레이 연결 때 사람이 「통합 처리로 받아쓰기」를 확인, `PipelineDisclosure`), [D-76](d-76-language-packs.md)(받아쓰기 언어), 데스크톱 설계 [플로팅 UI](../guides/design/floating-ui.md)·[텍스트 입력](../guides/design/text-insertion.md)·[단축키와 프로필](../guides/design/hotkeys-profiles.md)·[선택 텍스트](../guides/design/selection-context.md)·[첫 실행 안내](../guides/design/onboarding.md)·[통계](../guides/design/stats-dashboard.md)·[설정](../guides/design/config.md), [구현 안내](../guides/implementation-guide.md) 규칙 3·4·5·6·10·11.
- 설계: `docs/guides/design/android.md` 는 작업 A 가 새로 쓴다. 그때까지 이 문서의 「결정」이 설계 초안이다.

D-72 는 Rust 코드를 Kotlin 에 내보내는 경계(`talkloft-ffi`)를, D-73·D-74 는 Android 가 쓸 원격 STT·통합 처리를 정했다. 남은 것은 그 경계 위에 올라가는 Android 앱 자체다: 앱이 무엇으로 이루어지는지, 키보드에서 어떻게 녹음하고 어떻게 입력하는지, 데스크톱의 미리보기·프로필·선택 텍스트 가운데 무엇을 첫 판에 옮기는지, 제공자와 키를 어디서 넣는지, 비밀번호 칸과 네트워크를 어떻게 다루는지, 무엇을 CI 에서 보고 무엇을 사람이 기기로 보는지.

## 지금 있는 것

- **D-72(확정, 구현 전):** `talkloft-ffi` 가 `TalkloftCore`(설정 읽기·쓰기, API 키, 기록, 동기화, 진단)와 `DictationSession`(`start(app_package, selection?)` → `feed(PCM, sample_rate)` → `finish()` → `DictationOutcome`, `cancel()`, `report_insert`)을 내보낸다. 콜백은 `SecretStore`·`HostInfo`·`SessionListener`·`LogSink`. 내용은 `SensitiveText` 객체(`expose()`·`charLen()`). 생성된 Kotlin 바인딩은 `crates/ffi/bindings/kotlin/`(패키지 `dev.talkloft.ffi`)에 커밋된다. 데이터 폴더는 `noBackupFilesDir/talkloft/data/`, 비밀은 Keystore AES 키로 감싼 파일. NDK API 수준 26, ABI 는 `arm64-v8a`·`x86_64`. Android 에는 보관 오디오·파일 로그·내용 디버그 모드가 없다.
- **D-73(확정):** Android 의 STT 는 원격(`openai_compatible`)과 클라우드(`deepgram`·`elevenlabs`)뿐이다. 프로필 `stt.mode: local` 은 Android 에서 `no_local_stt` 로 받아쓰지 못하고, 화면이 그 프로필에 알린다. 전송 표시 `SttDisclosure` 는 ffi 로도 나온다. Android 는 `local`·`remote_first` 를 화면에 두지 않는다.
- **D-74(확정):** Android 기본 설정은 `pipeline.mode: steps`. 첫 실행에 「릴레이 연결(QR)」 단계를 두고 연결하면 같은 화면의 「통합 처리로 받아쓰기」(기본 켜짐)를 사람이 확인해 `integrated` 를 쓴다. 명령 방식은 늘 단계별. `warming` 이면 녹음 화면이 「모델을 올리는 중」을 보인다. ffi 는 릴레이 연결·연결 확인·`PipelineDisclosure` 를 내보낸다.
- **D-71(확정):** 프로필·사전·프롬프트 사용자 층은 동기화되고 기기 설정·API 키·오디오는 아니다. QR 로 기기 연결, Android 는 WorkManager 15분 주기(D-72).
- **데스크톱:** 녹음은 전역 단축키 4동작(기본 hybrid), 프로필은 `match.macos_bundle`·`match.windows_exe`·`match.window_title` 로 포커스 앱에 맞춘다. 입력은 클립보드 붙여넣기와 읽기 영수증(D-11), 미리보기 `output.mode`(`auto`·`preview`·`preview_on_change`), 선택 텍스트 맥락(D-20)과 명령 방식(D-66), 첫 실행 안내 8단계(D-23), 통계 탭(D-18), 화면 언어 `ui.language`(D-70).
- 저장소에 Android 코드·Gradle 은 없다. `apps/` 에는 `desktop` 만 있다.

## 결정

### 1. 앱 구성

```mermaid
flowchart TB
    subgraph apk["APK 하나 (dev.talkloft.android)"]
        ime["TalkloftInputMethodService<br/>받아쓰기 키보드 (IME)"]
        act["MainActivity<br/>첫 실행 · 설정 · 기록 · 동기화 · 릴레이"]
        work["SyncWorker<br/>(WorkManager 15분)"]
        bridge["core-bridge 모듈<br/>Talkloft 파사드 · Keystore SecretStore · HostInfo · LogSink"]
    end
    ffi["libtalkloft_ffi.so<br/>(D-72, 생성 Kotlin 바인딩)"]
    ime --> bridge
    act --> bridge
    work --> bridge
    bridge --> ffi
```

- **APK 하나에 두 입구**다: 입력기 서비스(`InputMethodService`)와 런처 화면(`MainActivity`). 같은 프로세스, 같은 `TalkloftCore` 하나(D-72 「앱 프로세스에 하나」)다. IME 만 두고 설정을 IME 의 설정 화면(`android:settingsActivity`)에만 두는 꼴은 첫 실행 안내·권한 요청·기록·QR 을 담기 좁다. 런처 화면이 IME 의 설정 화면도 겸한다(`settingsActivity` 가 같은 `MainActivity` 를 연다).
- **IME 는 권한을 직접 묻지 않는다.** 서비스는 권한 창을 띄울 수 없으므로, 마이크 권한이 없으면 키보드가 「마이크 권한이 필요하다」 줄과 「앱 열기」 단추를 보이고 `MainActivity` 의 권한 단계로 보낸다.
- **자리:** `apps/android/`(Gradle 프로젝트, Gradle 래퍼 커밋). 모듈은 `:app`(IME·화면·WorkManager)과 `:core-bridge`(D-72 생성 바인딩을 소스로 가져오고, 그 위에 Kotlin 파사드 `Talkloft` 인터페이스와 실제 구현·가짜 구현, `SecretStore` Keystore 구현, `HostInfo`, `LogSink` → logcat). 화면·IME 코드는 생성 바인딩을 직접 부르지 않고 파사드만 부른다 — 화면 시험이 `.so` 없이 가짜 파사드로 돌게 하려는 것이다.
- **패키지 이름 `dev.talkloft.android`** (데스크톱 `dev.talkloft.desktop`, ffi `dev.talkloft.ffi` 와 같은 줄기).
- **UI 기술: Kotlin + Jetpack Compose**(화면과 키보드 모두). IME 의 입력 뷰는 `ComposeView` 이고, 서비스가 `LifecycleOwner`·`SavedStateRegistryOwner`·`ViewModelStoreOwner` 를 직접 구현해 뷰 트리에 붙인다(Compose 가 Activity 밖에서 도는 알려진 꼴, 「확인할 것」). 화면 목록은 아래 6.
- **판:** `minSdk 26`(D-72 의 NDK API 수준과 같다. 26 아래로 내리지 않는다는 D-72 의 선), `targetSdk` 는 작업 A 때의 Play 요구 판, `compileSdk` 도 같다. 26 을 고른 까닭: 이 앱이 쓰는 API 가운데 26 보다 높은 것이 없고(Keystore AES-GCM 23, `EditorInfo.packageName` 3, Compose 21), 판마다 다른 것(알림 권한 33, 앱별 언어 33, 녹음 표시 31)은 판 검사로 가른다. StrongBox(28)는 있으면 쓴다(D-72).
- **ABI:** D-72 대로 `arm64-v8a`·`x86_64`. 그 밖의 ABI 기기에는 설치되지 않는다.
- **Rust 빌드 이어 붙이기:** Gradle 작업 하나가 `cargo ndk -t arm64-v8a -t x86_64 -o <jniLibs> build -p talkloft-ffi`(디버그·릴리스 구분)를 부르고 ONNX Runtime 의 `.so` 를 함께 둔다(D-72 작업 C 가 정한 자리). Android SDK·NDK 는 `mise.toml` 이 아니라 Android SDK 의 `sdkmanager` 판 번호로 고정하고 개발 안내와 CI 에 적는다(D-72 「Android 빌드」와 같은 방식).
- **iOS:** 이 결정의 Kotlin 코드는 iOS 에 옮겨지지 않는다. iOS 를 막지 않는 선은 D-72 그대로다 — 키보드의 판정 규칙(아래 「비밀번호 칸」·「띄어쓰기」·「프로필 고르기」) 가운데 플랫폼을 모르는 것은 host 나 config(Rust)에 두어 Swift 셸이 같은 것을 쓰게 하고, Android 에만 뜻이 있는 것(입력 종류 비트, 패키지 이름)만 Kotlin 에 둔다.

### 2. 키보드 모양 (사용자 결정 1)

**받아쓰기 전용 키보드**다. 글자 키(두벌식·QWERTY)를 두지 않는다. Gboard 의 음성 입력처럼, 사람이 평소 쓰는 글자 키보드에서 바꿔 들어와 말하고, 끝나면 돌아간다.

```
┌──────────────────────────────────────────────┐
│ [프로필: 메신저 ▾]        relay.home ☁︎없음   │  ← 프로필 칩 · 전송 표시
│                                              │
│                 ( 🎤 )                       │  ← 마이크 단추 (음량 고리)
│               듣는 중 · 0:04                  │
│                                              │
│ [⌨ 키보드 바꾸기]  [␣]  [⌫]  [↵]   [✕ 취소]   │
└──────────────────────────────────────────────┘
```

- 아래 줄: 키보드 바꾸기(`switchToPreviousInputMethod()`, 안 되면 시스템 입력기 고르기 창), 띄어쓰기, 지우기(길게 누르면 반복), 엔터(필드의 `imeOptions` 동작이 있으면 그 동작, 없으면 줄바꿈), 녹음 중에만 보이는 취소.
- 위 줄: 이번 입력 칸에서 쓸 프로필(아래 4)과 전송 표시(아래 7).
- 높이는 시스템 글자 키보드와 비슷하게(대략 화면 높이의 3분의 1 아래) 두고, 미리보기 띠(아래 3)가 열리면 같은 높이 안에서 마이크 자리를 띠가 쓴다.
- 「다른 키보드로 돌아가기」를 받아쓰기 뒤 자동으로 하지 않는다. 사람이 이어서 말할 수 있어야 하고, 돌아갈 키보드를 앱이 고르면 사람 모르게 입력기가 바뀐다.

### 3. 녹음 흐름 (사용자 결정 2)

```mermaid
stateDiagram-v2
    [*] --> 대기
    대기 --> 녹음: 마이크 누름 (권한·STT 준비 됨, 막힌 칸 아님)
    녹음 --> 처리: 탭으로 시작했으면 다시 탭 / 길게 눌렀으면 뗌
    녹음 --> 대기: 취소 · 키보드가 내려감
    처리 --> 대기: auto → commitText
    처리 --> 미리보기: preview · preview_on_change 걸림
    미리보기 --> 대기: 넣기 → commitText / 버리기
    처리 --> 대기: 실패 → 알림 줄
```

- **마이크 단추는 hybrid** 다(데스크톱 기본 `hybrid` 와 같은 뜻): 짧게 탭하면 시작하고 다시 탭하면 끝, 길게 누르면(0.4초 넘게) 누르는 동안만 녹음하고 떼면 끝. 기준 시간은 데스크톱 hybrid 의 기준을 따른다(작업 B 가 데스크톱 값을 확인해 같게 둔다).
- 시작할 때 막는 것(녹음을 시작하지 않고 키보드에 한 줄로 알림): 마이크 권한 없음, STT 가 없음(원격·클라우드·릴레이 어느 것도 설정되지 않음, 또는 그 프로필이 `stt.mode: local` → `no_local_stt`, D-73), 비밀번호 칸(아래 7), 받아쓰기를 이미 처리하는 중.
- **오디오:** `AudioRecord`(소스 `VOICE_RECOGNITION`, 16 kHz 모노 PCM16 이 되면 그것, 안 되면 기기가 주는 비율 — 리샘플링은 Rust 가 한다, D-72)로 읽어 20~100 ms 덩이마다 `DictationSession.feed` 로 넣는다. **오디오는 디스크에 쓰지 않는다**(규칙 4): Kotlin 쪽 버퍼는 `feed` 로 넘긴 뒤 다시 쓰고, 파일·`cacheDir`·로그에 남기지 않는다. Android 에는 보관 오디오가 없다(D-72).
- **포그라운드 서비스를 두지 않는다.** 녹음은 키보드가 화면에 떠 있는 동안만 한다. 화면에 보이는 입력기는 시스템이 묶어 둔 서비스라 마이크를 쓸 수 있다고 본다(Android 11 의 백그라운드 마이크 제한에 걸리지 않음) — 이것이 실제 기기에서 맞는지는 작업 B 의 첫 확인이고, 막히면 `foregroundServiceType="microphone"` 포그라운드 서비스를 녹음하는 동안만 켜는 길로 바꾼다(「확인할 것」). 키보드가 내려가면(`onFinishInputView`, 다른 앱으로 감, 화면 꺼짐) 녹음을 **취소**한다 — 넣을 칸이 사라졌기 때문이다.
- **녹음 중 표시:** 마이크 단추의 음량 고리(`SessionListener` 음량), 상태 글(듣는 중·전사 중·정리 중·모델을 올리는 중(`warming`, D-74)), 지난 시간. Android 12 이상은 시스템이 상태 표시줄에 마이크 점을 따로 보인다. 시작·끝에 짧은 진동(시스템 햅틱 설정을 따른다).
- 녹음 길이 상한·무음·끊긴 녹음은 core 의 규칙 그대로다(D-30). Android 가 따로 두지 않는다.
- **처리 중 키보드가 내려가면** 결과는 기록에 남고(D-72 세션이 이미 기록에 쓴다) 입력하지 않는다. 다음에 키보드를 열면 「입력하지 못한 받아쓰기가 있다 · 넣기」 줄을 한 번 보인다 — 같은 앱·같은 입력 칸(`EditorInfo.packageName` + `fieldId`)일 때만 「넣기」가 보이고, 다르면 「기록에서 보기」만 보인다(D-11 「포커스 앱이 바뀌면 그 앱에 붙여넣지 않는다」와 같은 생각. Android 에는 클립보드에 남기는 길을 두지 않는다 — 아래 7).

### 4. 입력

- **`InputConnection.commitText(text, 1)`** 로 넣는다. 클립보드를 쓰지 않는다. 그래서 데스크톱의 출력 방식 가운데 `output.paste_keys`·`output.restore`·`output.on_focus_change` 는 Android 에서 읽지 않는다. **`output.mode`·`output.press_enter` 는 읽는다**: `press_enter: true` 면 넣은 뒤 엔터 단추와 같은 동작을 한 번 보낸다(D-72 가 「데스크톱 전용 키(단축키, 출력 방식)」라고 적은 것은 붙여넣기 방식을 뜻하는 것으로 읽는다 — 「다른 문서에 넣을 문장」).
- `commitText` 가 `false` 거나 그 사이 `InputConnection` 이 바뀌었으면 넣지 못한 것이다 — `report_insert(utterance_id, failed)` 와 위 3 의 「입력하지 못한 받아쓰기」 줄. 넣었으면 `report_insert(…, inserted)`.
- **띄어쓰기:** 넣기 전에 `getTextBeforeCursor(1)` 을 보고, 커서 앞 글자가 글자·숫자이고 결과가 문장부호·공백으로 시작하지 않으면 공백 하나를 앞에 붙인다. 붙인 공백은 기록의 최종 글에 넣지 않는다. 이 판정은 플랫폼을 모르므로 host 의 함수로 두고 Kotlin 이 앞 글자를 넘긴다(iOS 도 같은 것을 쓴다). 앞 글자를 읽지 못하면(일부 앱은 `null`) 붙이지 않는다.
- **미리보기 (사용자 결정 3):** 프로필의 `output.mode` 를 따른다. `auto` 는 바로 넣고, `preview` 는 늘, `preview_on_change` 는 데스크톱과 같은 판정(말투 바뀜, 출력 검사로 폴백)일 때 키보드 안에 **미리보기 띠**를 연다.
    - 띠에는 결과 글을 문장 조각(데스크톱 D-51 과 같은 조각 나누기)으로 보이고, 조각을 누르면 정리본과 원문(사전 치환까지)을 오간다 — 데스크톱의 「원문 되돌리기」의 모바일 꼴이다. 단추는 「넣기」·「버리기」 둘.
    - 데스크톱의 「조각 고치기」(글자 편집)는 첫 판에 없다: 키보드 안에 편집 칸을 두면 그 칸에 글자를 넣을 키보드가 없다(이 키보드가 받아쓰기 전용이라서). 고칠 것은 넣은 뒤 원래 앱에서 고친다.
    - 「다시 정리」(`1`~`9`)·「다시 말하기」(D-61)도 첫 판에 없다.
    - 띠에서 버리면 데스크톱 D-52 처럼 결과는 기록에 남는다. 원문으로 되돌린 조각은 데스크톱과 같은 수정 로그(`correction`)로 남는다.
    - 녹음 중 `Tab`(이번 발화만 미리보기)에 해당하는 것은 첫 판에 없다.
- **선택 텍스트 (사용자 결정 4):** 맥락 방식(D-20)만 첫 판에 둔다. 녹음을 시작할 때 `InputConnection.getSelectedText(0)` 을 한 번 읽어 `SensitiveText` 로 `start(…, selection)` 에 넘긴다. 규칙은 데스크톱과 같다: 프로필의 `context.selected_text`, `context.max_chars`(넘으면 앞뒤를 남기고 가운데를 줄임 — core 가 한다), 제외 앱(아래 5), 비밀번호 칸(아래 7). Android 의 `commitText` 는 선택을 대체하므로, **선택이 있으면 선택을 지우지 않도록** 넣기 전에 커서를 선택 끝으로 옮긴다(`setSelection(end, end)`) — 데스크톱 D-62 와 같은 결과(선택 뒤에 넣기)다. 선택 표시가 풀리는 것은 「대가」에 적는다.
- **명령 방식(D-66)은 첫 판에 없다.** D-74 가 「Android 첫 판에는 명령 방식이 없을 것이다」라고 적은 그대로다. 받아쓰기 전용 키보드에 두 번째 녹음 단추(선택을 말로 고치기)를 두는 것은 쓸모가 보이면 따로 연다.

### 5. 프로필

- **대상 앱 키 `match.android_package`** 를 더한다(`macos_bundle`·`windows_exe` 옆, 패키지 이름 목록). 규칙은 데스크톱 규칙을 그대로 넓힌다:
    - 앱 조건(`macos_bundle`·`windows_exe`·`android_package`) 중 하나가 맞으면 그 프로필이다. Android 는 `android_package` 만 본다. 패키지 이름은 대소문자를 가린다(Android 패키지 이름은 대소문자를 가리는 식별자다. 데스크톱 두 키와 다르다 — 검증은 패키지 이름 꼴(점으로 나뉜 Java 식별자)만 본다).
    - **`window_title` 은 Android 에서 늘 맞지 않는다**(창 제목이 없다). 그래서 `window_title` 이 있는 프로필은 Android 에서 자동 선택되지 않는다. 데스크톱의 「지금 OS 의 앱 목록이 비어 있고 다른 OS 의 목록만 있으면 자동 선택하지 않는다」는 Android 에도 그대로다.
    - 프로필 고르는 순서: 키보드의 프로필 칩으로 고른 것(그 입력 칸에서만) → 입력 대상 패키지(`EditorInfo.packageName`) 매칭(목록 순서상 처음) → `default`. 데스크톱의 「전용 단축키」 자리를 칩이 갖는다. 프로필의 `hotkey` 는 Android 에서 읽지 않는다(D-72).
    - 입력 종류(`EditorInfo.inputType`·`imeOptions`)로 프로필을 고르지 않는다. 쓰는 곳이 비밀번호 칸 막기(아래 7)와 엔터 동작뿐이고, 「검색 칸이면 이 프로필」 같은 규칙은 쓸모가 보일 때 따로 연다.
- **동기화와 맞추기:** 프로필은 동기화되므로(D-71) 한 프로필이 `macos_bundle` 과 `android_package` 를 함께 가진다(「메신저」 = Slack·카카오톡의 데스크톱 번들 ID + Android 패키지). 키를 더하기만 하므로 옛 판 데스크톱이 받으면 D-71 의 「이 판이 모르는 값」 규칙대로 보류한다 — 작업 B 가 config 에 키를 더하는 판을 데스크톱·Android 에 함께 낸다.
- **제외 앱 `context.exclude_apps.android_package`** 도 같은 꼴로 더한다. 기본값에 비밀번호 관리자(Bitwarden `com.x8bit.bitwarden`, 1Password `com.onepassword.android`, KeePassDX `com.kunzisoft.keepass.free`·`.libre` 등, 작업 B 가 목록을 확인)를 넣는다. 기기 설정 몫이라 동기화되지 않는다.
- 이 키들은 작업 B 가 config.md 에 규칙으로 적는다. 설계 문서의 YAML 예시 블록에는 작업 B 가 코드와 함께 넣는다(예시는 시험이 지금 코드로 읽는다).
- **기본 프로필:** 데스크톱 기본 YAML 의 프로필(메신저·메일·AI 코딩 도구)에 Android 패키지를 더한다(메신저: `com.Slack`·`com.kakao.talk`·`com.discord`, 메일: `com.google.android.gm` — 작업 B 가 확인). 기본값이라 사람이 고친 프로필은 바뀌지 않는다(D-27).
- **Android 의 프로필 화면(첫 판):** 목록, 켜기·끄기, `default` 고르기, 대상 앱(설치된 앱에서 고르기·패키지 직접 넣기·빼기), 이 기기에서 받아쓸 수 없는 프로필 표시(`stt.mode: local`, D-73), 통합 처리 표시(D-74 「이 기기에 릴레이가 없어 단계별로 처리한다」). 말투·지시문·STT·LLM 칸 편집은 첫 판에 없다 — 데스크톱에서 고치고 동기화로 받는다(동기화하지 않는 사람은 기본 프로필을 쓴다). 지시문을 휴대폰 화면에서 쓰는 일이 드물고, 데스크톱 편집 화면(D-49)을 두 벌로 만들지 않는다.
- **설치된 앱 목록:** `QUERY_ALL_PACKAGES` 권한을 쓰지 않는다(Play 의 제한 권한). 매니페스트 `<queries>` 에 런처 인텐트(`ACTION_MAIN` + `CATEGORY_LAUNCHER`)를 적어 런처에 보이는 앱만 읽는다. 목록은 화면을 열 때 한 번 읽고 로그에 남기지 않는다(데스크톱 대상 앱 목록과 같다).
- **데스크톱 프로필 편집 화면**은 `android_package` 를 `windows_exe` 처럼 보이기만 한다(작업 B 몫의 작은 화면 고침).

### 6. 제공자·첫 실행·화면

Android 는 이 기기 STT 가 없으므로(D-72 사용자 결정 3, 아래 사용자 결정 5) 설정이 끝나기 전에는 받아쓰지 못한다. 그래서 첫 실행 안내가 데스크톱보다 무겁다.

**첫 실행 안내(`MainActivity`, 데스크톱 D-23 의 모바일 꼴):**

| 순서 | 단계 | 하는 일 | 건너뛰면 |
| --- | --- | --- | --- |
| 1 | 데이터가 가는 곳 | 이 휴대폰은 말소리를 나누기만 하고(VAD), 받아쓰기·정리는 사람이 고르는 서버(내 서버·릴레이·클라우드 회사)가 한다는 것을 한 화면으로. 데스크톱 1단계의 「오디오는 내 컴퓨터에서만」과 반대라 문구를 따로 쓴다 | — |
| 2 | 키보드 켜기 | 시스템 「입력기 관리」 화면을 연다(`Settings.ACTION_INPUT_METHOD_SETTINGS`). 돌아오면 켜졌는지(`InputMethodManager.enabledInputMethodList`) 본다. 「입력기 고르기」 창 단추 | 키보드를 쓸 수 없음. 홈의 준비 상태 |
| 3 | 마이크 권한 | `RECORD_AUDIO` 요청. 「다시 묻지 않음」이면 앱 정보 화면 단추 | 받아쓸 수 없음. 준비 상태 |
| 4 | 처리 방식 | (가) 「릴레이 연결(QR)」 — D-74 대로 연결하면 같은 화면의 「통합 처리로 받아쓰기」(기본 켜짐)를 사람이 확인해 `integrated`. (나) 「직접 연결」 — 음성 인식(내 서버 주소, 또는 Deepgram·ElevenLabs 키)과 정리(내 서버, Anthropic 키, 또는 「LLM 없이」). 둘 중 하나 | 받아쓸 수 없음. 준비 상태 |
| 5 | 동기화 (선택) | D-71 의 QR 로 다른 기기와 연결. 첫 동기화의 합치기·바꾸기 미리보기(D-72 겉면) | 이 기기 설정만 |
| 6 | 해 보기 | 앱 안의 입력 칸에 이 키보드로 한 번 받아쓰게 함. 성공하면 끝 | — |

- 데스크톱의 마이크 고르기·모델 받기·단축키 연습 단계는 없다. 2·3 단계는 이미 됐으면 건너뛴다.
- 화면 틀(왼쪽 단계 목록)은 휴대폰 폭에 맞지 않으므로 위의 진행 막대(「2 / 6」)와 아래 고정 줄(이전 · 건너뛰기 · 다음)이다. 단계 기록·「나중에 하기」·다시 실행 규칙은 데스크톱 D-23 과 같다.
- **홈 화면의 준비 상태:** 데스크톱 트레이 「준비 상태」의 자리. 키보드 꺼짐, 마이크 권한 없음, STT 없음, 키 읽지 못함(Keystore, D-72), 동기화 보류, 릴레이 닿지 않음(그 화면을 연 때 한 번 확인, 규칙 11) 같은 할 일을 줄로 보이고 누르면 그 화면으로 간다.

**설정 화면(첫 판):**

| 화면 | 담는 것 |
| --- | --- |
| 음성 인식 | 원격 STT 제공자 하나(종류 칸: 내 서버 `openai_compatible`·Deepgram·ElevenLabs, 주소·모델·키 줄·ElevenLabs 무보존, D-73), 연결 확인 단추(누를 때만), 전송 표시(`SttDisclosure`). STT 방식 칸은 없다(Android 는 늘 원격만, D-73). 받아쓰기 언어(아래 「언어」) |
| 정리(LLM) | 체인(내 서버·Anthropic·OpenAI 호환 키), 「LLM 없이」, 말투 기본값. 데스크톱 LLM 화면(D-48)의 칸 가운데 모델·키·시간 제한만 |
| 릴레이 | D-74 「기기 쪽 설정과 화면」의 Android 몫: QR 로 연결(또는 URI 붙여넣기), 「통합 처리로 받아쓰기」, 연결 확인, 업스트림 상태(연 때 한 번), 전송 표시(`PipelineDisclosure`), 연결 끊기 |
| 프로필 | 위 5 |
| 사전 | 용어·치환 규칙 목록 보기·더하기·지우기(D-68 사전 화면의 칸을 세로로) |
| 동기화 | D-71 의 클라이언트 화면 Android 몫: 연결(QR 읽기·URI 붙여넣기), 새 기기 연결용 QR 그리기, 상태(마지막 시각·올리지 못한 수·보류 수), 지금 동기화, 기기 목록·해제, 연결 끊기. 「Android 의 백그라운드 제한으로 다른 기기의 변경이 15분보다 늦게 올 수 있다」 문장(D-72) |
| 기록 | 최근 받아쓰기 목록(최종 글, 앱 이름, 시각), 한 발화 보기(원문·최종본·쓴 제공자), 복사, 지우기, 고치기(수정 로그, 데스크톱 `fix_last` 의 모바일 꼴). `history.enabled`·`retention_days` 칸 |
| 일반 | 화면 언어(아래), 진단 정보 내보내기, 판 정보·라이선스 |

- **키 넣기:** 키 칸은 가려진 입력 칸(`inputType=textPassword`, 붙여넣기 가능)이다. 저장하면 ffi 「API 키 넣기」로 `SecretStore` 에 쓰고 칸을 비운다. 화면은 키 상태(있음·없음·읽지 못함)만 보인다(D-72). 키 칸이 열린 동안은 화면 녹화·최근 앱 미리보기를 막는다(`FLAG_SECURE`).
- **QR 읽기 (사용자 결정 7):** CameraX + ZXing(코어 라이브러리, Google Play 서비스에 기대지 않음). 카메라 권한은 QR 화면을 열 때만 묻는다. 카메라를 쓰지 못하는 사람을 위해 같은 화면에 URI 붙여넣기 칸을 늘 둔다. 읽은 글자는 `SensitiveText` 로 넘기고 로그에 남기지 않는다(D-72). QR 그리기는 ZXing 의 인코더로 한다.
- **WorkManager:** D-72 사용자 결정 4 대로 동기화가 켜져 있으면 15분 주기 작업 하나(`SyncWorker`, 조건 「네트워크 연결됨」). 동기화를 끄거나 연결을 끊으면 작업을 지운다. IME 가 뜰 때의 동기화(D-72, 1분 간격)는 받아쓰기 시작을 기다리게 하지 않는다.
- **통계:** 첫 판의 Android 에는 통계 화면이 없다. Android 발화는 Android 의 기록 DB 에 남고, 기록 동기화(D-71, 선택)를 켜면 데스크톱 통계가 읽을 수 있다 — 데스크톱 통계가 다른 기기 발화를 셀지는 통계 쪽의 일이라 이 결정은 정하지 않는다(「다음 결정에 넘김」).

**언어:**

- **화면 언어(D-70 의 Android 꼴):** Android 문자열 자원(`values/strings.xml` 영어, `values-ko/strings.xml` 한국어)과 시스템의 앱별 언어(Android 13 이상 `LocaleManager`, 그 아래는 AndroidX AppCompat 의 앱별 언어)를 쓴다. 기기 설정 `ui.language` 는 Android 에서 읽지도 쓰지도 않는다 — 기기 설정이라 동기화되지 않으므로 부딪히지 않는다. 데스크톱처럼 「한국어 원문, 영어 번역」으로 쓰되 Android 의 기본 자원(`values/`)은 시스템 언어가 한·영 둘 다 아닐 때 보이는 것이라 영어를 둔다 — D-70 의 「시스템 언어가 한·영 둘 다 아니면 영어」와 같은 결과다. 빠진 번역은 Android lint 의 `MissingTranslation` 을 오류로 올려 CI 에서 막는다(D-70 의 `tsc` 자리). 일반 화면의 「화면 언어」 칸은 시스템 앱별 언어 화면을 연다.
- 오류 문구는 D-72 대로 Kotlin 이 `TalkloftError` 의 코드로 고른다.
- **받아쓰기 언어(D-76):** 음성 인식 화면에 주 언어(내장 팩 `ko`·`en`)와 혼용 칸을 보이고 고칠 수 있다. 이 값은 사전 몫의 문서 행이라 동기화된다 — 화면에 「다른 기기에도 적용된다」를 적는다. 팩 파일 가져오기는 Android 첫 판에 없다. 동기화로 받은 선택이 이 기기에 없는 가져온 팩을 가리키면 D-76 대로 그 몫을 보류하고 준비 상태에 보인다.

### 7. 개인정보

- **비밀번호 칸에서는 받아쓰지 않는다.** `EditorInfo.inputType` 이 `TYPE_CLASS_TEXT` + `TYPE_TEXT_VARIATION_PASSWORD`·`TYPE_TEXT_VARIATION_VISIBLE_PASSWORD`·`TYPE_TEXT_VARIATION_WEB_PASSWORD` 이거나, `TYPE_CLASS_NUMBER` + `TYPE_NUMBER_VARIATION_PASSWORD` 면 마이크 단추를 끄고 「비밀번호 칸에서는 받아쓰지 않는다」를 보인다. 그 칸에서는 선택 텍스트도 읽지 않는다. 데스크톱이 비밀번호 칸에서 선택 텍스트만 막고 받아쓰기는 막지 않는 것과 다르다 — 데스크톱은 사람이 단축키를 누르는 일이라 막을 까닭이 적지만, Android 는 이 키보드가 그 칸에 글자를 넣는 유일한 입구이고, 비밀번호를 소리 내 말하고 서버로 보내는 길을 열어 둘 까닭이 없다. 판정 함수는 Kotlin(Android 비트)이다.
- **시크릿 모드 칸(`IME_FLAG_NO_PERSONALIZED_LEARNING`):** 받아쓰기는 하되 **기록 DB 에 남기지 않는다**(수정 로그도 없음). 브라우저 시크릿 탭이 보내는 표시를 존중하는 것이다. 그래서 `DictationSession.start` 에 선택 칸 `record_history`(기본 참)를 더한다 — D-72 겉면의 보완이다. 이 발화는 통계에도 없다. 키보드 위 줄에 「기록하지 않음」 표시.
- **제외 앱:** `context.exclude_apps.android_package` 의 앱에서는 선택 텍스트를 읽지 않는다(데스크톱 규칙 그대로). 받아쓰기는 막지 않는다.
- **클립보드를 쓰지 않는다.** 입력은 `commitText` 뿐이고, 기록 화면의 「복사」만 사람이 눌렀을 때 클립보드에 쓴다. 그때 Android 13 이상에서는 `ClipDescription.EXTRA_IS_SENSITIVE` 를 붙여 클립보드 미리보기에 내용이 보이지 않게 한다.
- **네트워크 표시:** 키보드 위 줄에 이 발화가 갈 곳을 짧게 보인다 — 통합 처리면 릴레이 호스트, 단계별이면 STT 목적지(호스트 또는 회사 이름). 목적지가 내 하드웨어 밖(`cloud`)이면 구름 표시를 붙인다. 값은 `SttDisclosure`·`PipelineDisclosure`(D-73·D-74)에서 온다 — 판정을 Kotlin 이 다시 하지 않는다. 자세한 문장은 설정 화면의 전송 표시다.
- **사설 CA (사용자 결정 8):** 시스템 CA 만 믿는다(Android 의 기본 네트워크 보안 설정 그대로, 사용자 설치 CA 는 믿지 않음). 셀프 호스팅 서버는 공인 인증서(Tailscale 의 `ts.net` HTTPS, Let's Encrypt 를 붙인 리버스 프록시)나 사설망 안 `http` 로 연결하라고 동기화·릴레이·음성 인식 화면의 도움말에 적는다. 평문 `http` 를 허락하는 규칙은 데스크톱 설정 검증과 같다 — Rust reqwest 는 Android 의 `cleartextTrafficPermitted` 를 거치지 않으므로, Android 매니페스트의 평문 설정이 아니라 설정 검증(D-55·D-71·D-74 의 주소 규칙)이 정한다. 이것을 설계 문서에 적는다(사람이 매니페스트를 고쳐도 바뀌지 않는다).
- **백업:** 데이터는 이미 `noBackupFilesDir`(D-72)지만, 매니페스트에도 `android:allowBackup="false"` 와 모든 것을 빼는 `dataExtractionRules`(클라우드 백업·기기 대 기기 전송 둘 다)를 둔다. SharedPreferences(첫 실행 단계 기록 같은 화면 상태)도 백업에 가지 않는다.
- **로그:** `LogSink` → logcat, 릴리스 기본 `info`(D-72). Kotlin 쪽 로그도 같은 규칙이다 — `SensitiveText.expose()` 결과·키·QR 글자·설치된 앱 목록을 로그에 넣지 않는다. Kotlin 코드에 이를 보는 lint 규칙(아래 9)을 둔다.
- **진단 정보 내보내기:** 판·빌드 정보, 설정 사본(가림, 데스크톱 진단과 같은 가림 규칙), 데이터 폴더 상태, 메모리에 둔 최근 로그 500줄(`LogSink` 가 고리 버퍼에 함께 쌓음, 파일 로그가 없으므로 — D-72). 시스템 공유 창으로 내보낸다. 받아쓴 내용은 없다(D-24).
- **권한 목록:** `RECORD_AUDIO`, `INTERNET`, `ACCESS_NETWORK_STATE`(WorkManager 조건), `CAMERA`(QR 화면에서만 요청), `VIBRATE`. `POST_NOTIFICATIONS`·포그라운드 서비스 권한은 첫 판에 없다(위 3 의 확인 결과가 바꿀 수 있다).

### 8. 배포와 서명 (사용자 결정 6)

- **첫 판은 GitHub Releases 의 서명한 APK** 다. Play·F-Droid 는 이 결정에서 하지 않고, 낼 때 따로 정한다(「다음 결정에 넘김」).
- **서명 키:** 릴리스 키 저장소(`.jks`)는 사람이 만들고 저장소 밖에 둔다. 첫 판은 사람이 로컬에서 `./gradlew :app:assembleRelease` 에 서명 값을 환경 변수로 주어 서명한다(데스크톱 D-25 의 「지금은 사람이 서명」과 같은 단계). CI 는 디버그 APK 를 빌드해 산출물로만 올리고 릴리스 서명을 하지 않는다. 키를 잃으면 같은 패키지로 업데이트할 수 없다는 것을 배포 안내에 적는다 — Android 는 서명 키가 앱의 정체다.
- 앱 판 번호는 데스크톱과 같은 판 줄기(`versionName`)를 쓰고, `versionCode` 는 판에서 계산한다(작업 A).
- **업데이트 확인:** 첫 판에는 없다. 사람이 Releases 에서 새 APK 를 받는다. 데스크톱 D-25 의 업데이트 확인을 Android 에 옮기는 것은 Play·F-Droid 를 정할 때 함께 본다(두 저장소는 자체 업데이트를 가진다).
- 라이선스 고지: 앱의 「판 정보·라이선스」에 Rust 의존(데스크톱 `THIRD_PARTY_NOTICES.md` 와 같은 생성 방식)과 Android 의존(CameraX·ZXing·Compose·WorkManager, 모두 Apache-2.0)을 함께 보인다.

### 9. 시험과 확인

D-72 작업 E(호스트 Kotlin 시험·Android 빌드 잡)와 F(기기 위 평가 실행기) 위에 앱 몫을 얹는다. **CI 는 에뮬레이터를 돌리지 않는다**(D-72 와 같은 까닭).

| 층 | 무엇을 | 어디서 |
| --- | --- | --- |
| 판정 규칙 | 비밀번호 칸 판정(입력 종류 비트 조합 표), 시크릿 칸, 엔터 동작, 마이크 단추 hybrid 판정(시각을 주입), 키보드 상태 기계(위 3 의 그림의 모든 화살표), 「입력하지 못한 받아쓰기」의 같은 칸 판정 | JVM 단위 시험(`:app:testDebugUnitTest`), 가짜 파사드 |
| 입력 | 가짜 `InputConnection` 으로 `commitText`·선택 끝으로 옮기기·띄어쓰기·`commitText` 실패의 `report_insert` | Robolectric(JVM, 에뮬레이터 아님) |
| 화면 | 첫 실행 단계 흐름, 미리보기 띠(조각 오가기·넣기·버리기), 키 칸이 저장 뒤 비는 것, 설정 화면의 거절 코드 → 문구 | Compose UI 시험을 Robolectric 으로 |
| 파사드 ↔ ffi | 실제 파사드가 생성 바인딩을 바르게 부르는지(세션 순서, 취소, `SensitiveText`) | D-72 작업 E 의 JVM 바인딩 시험 위에 파사드 시험 몇 개(호스트 라이브러리, JNA) |
| 정적 | Android lint(오류로: `MissingTranslation`, 로그에 `expose()` 결과를 넣는 호출을 찾는 사용자 lint 규칙), `assembleDebug`, 매니페스트 권한 목록이 위 7 과 같은지 보는 시험 | CI(Linux) |
| Rust 쪽 | `match.android_package`·`exclude_apps.android_package` 검증과 매칭, 띄어쓰기 판정 함수, 세션 `record_history: false` 가 기록에 쓰지 않는지 | `cargo test --workspace` |

**사람이 기기로 확인할 것(작업 F):** 실제 기기(arm64) 한 대 이상, 가능하면 제조사가 다른 둘(예: Pixel·Samsung). 말소리가 필요하므로 음성 트랙이다(D-53) — 데스크톱 실제 앱·실제 데이터 폴더와는 부딪히지 않는다.

- 첫 실행 흐름 전부(키보드 켜기·권한·릴레이 QR·직접 연결·동기화 QR·해 보기).
- 여러 앱(카카오톡, Slack, Chrome 주소창과 본문, Gmail, 메모 앱)에서 받아쓰기·넣기, 프로필 자동 선택, 칩으로 바꾸기, `press_enter`.
- 비밀번호 칸(앱 로그인, 웹 로그인)에서 마이크가 꺼지는지, Chrome 시크릿 탭에서 기록에 남지 않는지.
- 키보드가 떠 있는 동안 포그라운드 서비스 없이 녹음이 되는지(위 3, 첫 확인), 녹음 중 화면 끄기·앱 바꾸기의 취소, 처리 중 키보드 내려감 → 다음에 「넣기」.
- 미리보기 띠, 선택 텍스트 맥락(선택 뒤에 들어가는지).
- 집 밖 휴대폰 망에서 원격·클라우드·릴레이의 꼬리 지연(D-73 「확인할 것」), 릴레이에 닿지 않을 때 단계별 폴백.
- WorkManager 15분 주기가 실제로 얼마나 밀리는지(D-72 「확인할 것」).
- D-72 작업 F 의 기기 평가(데스크톱 두 번 실행의 폭 안).
- 릴리스 APK 서명·설치·같은 키로 업데이트.

판을 올릴 때마다 위 목록을 다시 돈다(D-72 「대가」: 기기 고유의 차이는 CI 가 막지 못한다). 목록은 작업 A 가 `docs/guides/design/android.md` 「릴리스 확인」에 둔다.

## 사용자 결정 필요

여덟 자리를 사용자가 고른다. 본문은 첫째 줄(작성자 추천)로 쓰였다.

| # | 자리 | 선택지 | 작성자 추천과 까닭 |
| --- | --- | --- | --- |
| 1 | 키보드 모양 | (가) 받아쓰기 전용 키보드(마이크·지우기·띄어쓰기·엔터·키보드 바꾸기) (나) 글자 키보드(두벌식·QWERTY)까지 갖춘 키보드 | **(가).** 한국어 글자 키보드(두벌식 조합, 천지인, 자동 수정)는 그것만으로 큰 제품이고 이 앱의 핵심이 아니다. Gboard 음성 입력처럼 바꿔 들어오는 꼴이 Android 에서 익숙하다. 대가는 받아쓰기와 타이핑 사이에 키보드를 바꾸는 한 번의 손이고, 미리보기에서 글자 고치기를 못 한다(위 4) |
| 2 | 마이크 단추 동작 | (가) hybrid(짧게 탭 = 켜고 끄기, 길게 누름 = 누르는 동안) (나) 탭으로 켜고 끄기만 (다) 누르고 있는 동안만 | **(가).** 데스크톱 기본(`hybrid`)과 같은 뜻이라 두 기기에서 손이 같다. 긴 발화는 탭, 짧은 말은 누르고 있기가 편하다. 대가는 0.4초 판정을 사람이 익혀야 한다는 것 |
| 3 | 미리보기 첫 판 범위 | (가) 프로필 `output.mode` 를 따르고, 미리보기 띠에 넣기·버리기·조각별 원문 되돌리기 (나) 첫 판은 늘 바로 입력(`output.mode` 무시) (다) 데스크톱처럼 다시 정리·다시 말하기까지 | **(가).** 동기화된 프로필이 `preview` 인데 Android 가 무시하면 사람이 고른 값을 기기가 다르게 읽는다(D-73 이 `stt.mode: local` 에서 피한 것과 같은 문제). 원문 되돌리기는 키 없이 누르기만으로 되고, 정리가 말을 바꿨을 때 가장 쓸모 있는 고치기다. (다)는 화면·상태가 두 배다 |
| 4 | 선택 텍스트 | (가) 맥락 방식만(시작 때 `getSelectedText`), 명령 방식은 다음 (나) 맥락·명령 둘 다 (다) 둘 다 첫 판에 없음 | **(가).** 세션 겉면이 이미 선택을 받고(D-72), 읽기 한 번이라 값이 싸다. 명령 방식은 두 번째 녹음 입구와 D-66 의 버리기 규칙 화면이 필요하고, D-74 도 Android 첫 판에 없다고 보았다 |
| 5 | 소형 로컬 STT(phase2 로드맵 5 「선택」) | (가) 이번에도 넣지 않음. D-72 의 조건부 작업 G 그대로(서버·망 없이 쓰려는 요구가 생길 때) (나) 이번 결정에서 작업 G 를 범위에 넣음 | **(가).** D-72 사용자 결정 3 의 까닭(엔진 격리 방식부터 새로 정해야 함, 모델 받기·저장 공간·발열)이 그대로다. 대가는 서버·API 없이는 받아쓰지 못한다는 것(첫 실행 4단계를 건너뛸 수 없는 단계로 만듦). phase2 「서버에 닿지 않으면 소형 로컬 STT」는 첫 판에서 「받아쓰기 실패, 알림」이 된다 |
| 6 | 배포 경로 | (가) GitHub Releases 의 서명 APK 먼저, Play·F-Droid 는 나중에 따로 결정 (나) 첫 판부터 Google Play (다) 첫 판부터 F-Droid | **(가).** Play 는 입력기·마이크·네트워크를 함께 쓰는 앱에 데이터 보안 양식·정책 검토가 무겁고, `targetSdk` 를 해마다 올려야 한다. F-Droid 는 저장소가 소스에서 다시 빌드하므로 Rust·NDK·ONNX Runtime 빌드를 그쪽 빌드 서버에 맞춰야 한다. 둘 다 첫 판의 핵심 검증(키보드가 쓸 만한가)과 상관없다. 대가는 사람이 직접 받아 설치하고(출처를 알 수 없는 앱 허용) 업데이트도 손으로 한다는 것 |
| 7 | QR 읽기 | (가) CameraX + ZXing(Play 서비스 없음) + URI 붙여넣기 칸 (나) Google 코드 스캐너(ML Kit, 카메라 권한 없이 Play 서비스가 화면을 띄움) | **(가).** Play 서비스가 없는 기기(직접 APK 를 까는 사람에게 흔함)에서도 되고 나중의 F-Droid 를 막지 않는다. 대가는 카메라 권한을 묻고 스캔 화면을 직접 만든다는 것. (나)는 권한이 필요 없고 인식이 좋다 |
| 8 | 사설 CA 로 연 셀프 호스팅 서버 | (가) 시스템 CA 만 믿음, 도움말에 공인 인증서(Tailscale `ts.net`·Let's Encrypt)나 사설망 `http` 안내 (나) 사용자가 설치한 CA 도 믿음(네트워크 보안 설정 `<certificates src="user"/>`) (다) 서버마다 그 서버의 CA 를 앱에 가져와 그 서버에만 믿음 | **(가).** (나)는 기기에 설치된 모든 사용자 CA(회사 MDM 등)가 클라우드 API 요청까지 가로챌 수 있게 하고, 그 판단을 앱이 사람 대신 한다. (다)가 가장 정확하지만 rustls 의 서버별 신뢰 목록과 화면이 새로 필요하다. 사설 CA 를 쓰는 사람이 있으면 (다)로 다시 연다 |

## 근거

- **데스크톱과 같은 코드, 다른 입구.** 받아쓰기 흐름·프로필 결정·출력 검사·기록은 D-72 의 세션 뒤에서 데스크톱과 같다. Android 앱이 하는 것은 OS 만 가진 것(마이크, 입력 칸, 패키지 이름, Keystore, 카메라, 백그라운드 작업)을 이어 주는 일이다. 그래서 판정 규칙 가운데 플랫폼을 모르는 것(띄어쓰기, 프로필 매칭)은 Rust 에 두고, Android 비트를 읽는 것만 Kotlin 에 둔다.
- **사람이 고른 값을 기기가 다르게 읽지 않는다**(규칙 6, D-73·D-74 와 같은 줄기). 그래서 동기화된 `output.mode` 를 무시하지 않고(사용자 결정 3), `window_title` 처럼 Android 에 뜻이 없는 조건은 「맞지 않음」으로 읽어 자동 선택하지 않는다(다른 뜻으로 바꾸지 않는다).
- **이 키보드는 글자를 넣는 유일한 입구**라 데스크톱보다 한 걸음 더 막는다(비밀번호 칸, 시크릿 칸). 막는 판정이 앱이 아니라 입력 칸이 스스로 알린 값(`inputType`·`imeOptions`)이라 오판이 적다.
- **포그라운드 서비스를 두지 않는 것**은 「키보드가 떠 있을 때만 듣는다」를 구조로 지키는 길이다. 백그라운드에서 마이크를 여는 장치가 앱에 없으면, 그런 일이 생길 수 없다.
- **화면을 첫 판에 좁히는 것**(프로필 편집 칸, 통계, 명령 방식, 팩 가져오기를 데스크톱에 둠)은 동기화(D-71)가 있어 가능하다. 휴대폰은 받아쓰는 기기이고, 설정을 다듬는 일은 데스크톱이 한다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| IME 하나만(런처 화면 없이 IME 설정 화면에 모두) | 첫 실행·권한·기록·QR 이 모두 IME 설정 화면 안으로 들어가 사실상 같은 Activity 가 된다. 런처 아이콘이 없으면 사람이 앱을 찾지 못한다 |
| 화면을 Android View(XML)로 | 새 코드라 옛 방식을 쓸 까닭이 없다. Compose 의 IME 이어 붙이기가 손이 가지만 한 번이다(「확인할 것」). 화면 시험을 Robolectric 위 Compose 시험으로 쓸 수 있다 |
| Flutter·React Native 셸 | D-72 가 이미 「네이티브 셸 + UniFFI Kotlin」을 정했다. IME 는 OS 에 가장 가까운 앱이라 셸을 한 겹 더 두면 `InputConnection` 을 다리로 넘겨야 한다 |
| 녹음할 때마다 포그라운드 서비스(`microphone`) | 알림이 받아쓸 때마다 뜨고, Android 14 의 포그라운드 서비스 유형 규칙과 Play 검토가 붙는다. 키보드가 떠 있는 동안의 녹음에 필요한지부터 확인한다(위 3) |
| 입력에 `setComposingText`(밑줄 친 조합 글)로 미리 보이고 끝에 확정 | 앱마다 조합 글 처리가 달라(일부 앱은 조합 글을 보내기 전에 확정·삭제) 결과가 기기·앱마다 갈린다. 미리보기는 키보드 안의 띠가 한 곳에서 같게 보인다 |
| 조각마다 바로바로 입력(스트리밍 입력) | 정리(LLM)가 발화 전체를 보고 다시 쓰므로 먼저 넣은 조각을 지우고 다시 넣어야 한다. 데스크톱도 끝에 한 번 넣는다 |
| 프로필을 입력 종류(이메일 칸·검색 칸·URL 칸)로도 고름 | 쓸모가 분명한 경우가 아직 없고, 매칭 규칙에 축이 하나 더 생겨 데스크톱과 동기화되는 규칙이 복잡해진다 |
| `match.android_package` 대신 기존 `macos_bundle` 칸에 패키지 이름도 섞어 적음 | 한 칸의 뜻이 OS 마다 달라지고, 데스크톱 화면이 「설치된 앱 목록에 없는 번들 ID」로 패키지 이름을 보인다 |
| 프로필 편집 화면 전부를 Android 에 | 데스크톱 D-49 화면(탭 여럿, 지시문 편집)을 두 벌 만들고 시험한다. 동기화로 데스크톱에서 고친 것이 온다 |
| 화면 언어를 `ui.language` 로(데스크톱과 같은 키) | Android 는 시스템이 앱별 언어를 이미 제공하고(13 이상), 기기 설정이라 동기화되지 않으므로 같은 키를 쓸 이득이 없다. 시스템 장치를 쓰면 자원 고르기·날짜 꼴이 함께 맞는다 |
| 비밀번호 칸에서도 받아쓰기는 허용(데스크톱처럼 선택 텍스트만 막음) | 위 「근거」. 비밀번호를 말로 넣을 쓸모보다, 그것이 서버·클라우드로 가는 위험이 크다 |
| 처리 중 키보드가 내려가면 결과를 클립보드에 | Android 클립보드는 다른 앱이 읽을 수 있고(10 아래), 사람이 모르는 사이 내용이 거기 남는다. 기록에서 사람이 「복사」를 고르게 한다 |

## 대가

- **서버·API 없이는 아무것도 받아쓰지 못한다**(사용자 결정 5). 첫 실행의 처리 방식 단계가 사실상 필수다. 집 밖에서 릴레이·내 서버에 닿지 않으면 클라우드 키가 없는 사람은 받아쓰지 못한다(체인이 실패하면 그 발화는 실패).
- **글자 키보드가 아니다**(사용자 결정 1). 받아쓰기와 타이핑 사이에 키보드를 바꿔야 하고, 미리보기에서 글자를 고치지 못한다.
- **비밀번호 칸 막기는 앱이 칸을 바르게 표시할 때만 된다.** 비밀번호를 평문 칸으로 받는 앱(일부 웹 페이지, 게임)에서는 막히지 않는다 — 입력 종류를 믿는 방식의 한계다.
- **선택 텍스트의 입력 자리:** 선택 뒤로 커서를 옮겨 넣으므로 선택이 사라진다(선택 표시가 풀림). 데스크톱과 결과 글은 같지만 화면 상태는 다르다.
- 데스크톱 화면에 `android_package` 가 생기고, config 에 키가 늘고(`match.android_package`, `context.exclude_apps.android_package`), D-72 세션에 `record_history` 칸이 는다. 설정 스키마는 키를 더하기만 한다.
- 시크릿 칸의 발화는 기록·통계·수정 로그 어디에도 없어서, 그 발화로는 사전이 배우지 못하고 문제를 나중에 볼 수도 없다.
- 직접 APK 배포라 업데이트가 손으로이고, 서명 키를 사람이 지켜야 한다(잃으면 새 패키지로 다시 깔아야 하고 데이터가 따라오지 않는다 — 동기화로 설정은 되찾는다).
- 사설 CA 서버(사용자 결정 8)는 연결되지 않는다.
- 첫 판의 Android 는 통계·명령 방식·프로필 지시문 편집·팩 가져오기·다시 정리·다시 말하기가 없다.
- 기기 확인(작업 F)이 사람 몫이고 판마다 다시 돈다.

## 구현 나누기

작업 A~E 는 무음 트랙이다(CI·호스트 시험, 실제 앱·실제 데이터 폴더를 건드리지 않음). 작업 F 는 사람이 Android 기기를 연결해 말해야 하는 음성 트랙이다. 모두 D-72 의 작업(특히 B·C·E)이 먼저다.

| 작업 | 범위 | 앞선 작업 |
| --- | --- | --- |
| A | `apps/android/` Gradle 프로젝트(래퍼, `:app`·`:core-bridge`), `minSdk 26`·`targetSdk`, 패키지 `dev.talkloft.android`, D-72 생성 바인딩을 소스로, `cargo ndk` Gradle 작업과 ONNX Runtime `.so` 자리, 파사드 `Talkloft`(실제·가짜), Keystore `SecretStore`·`HostInfo`·`LogSink`(고리 버퍼 포함), 매니페스트(권한, 백업 끔, `dataExtractionRules`, `<queries>`), 문자열 자원 틀(`values`·`values-ko`), CI 잡(`assembleDebug`·`testDebugUnitTest`·lint, 디버그 APK 산출물), 설계 문서 `docs/guides/design/android.md`(릴리스 확인 목록 포함) | D-72 B·E |
| B | 키보드: IME 서비스와 Compose 입력 뷰(이어 붙이기), 키보드 모양(사용자 결정 1), 마이크 단추 hybrid(사용자 결정 2), `AudioRecord` → `feed`, 상태 표시·음량·`warming`, 취소·키보드 내려감, 비밀번호 칸·시크릿 칸 판정, `commitText`·띄어쓰기(host 함수)·`press_enter`·`report_insert`·「입력하지 못한 받아쓰기」, 프로필 칩과 패키지 매칭. Rust: config 의 `match.android_package`·`context.exclude_apps.android_package`(검증·매칭·기본 프로필·제외 기본값), ffi 세션 `record_history`, 띄어쓰기 판정 함수, 데스크톱 프로필 화면에 `android_package` 보이기(바인딩 재생성·ko/en). 시험은 위 9 의 판정·입력 층 | A, D-72 C |
| C | 미리보기 띠(사용자 결정 3: 조각 오가기·넣기·버리기·수정 로그), 선택 텍스트 맥락(사용자 결정 4: `getSelectedText`·제외 앱·선택 끝으로 옮기기) | B |
| D | 앱 화면: 첫 실행 6단계, 홈 준비 상태, 음성 인식(D-73 칸·연결 확인·`SttDisclosure`·받아쓰기 언어), 정리(LLM), 릴레이(D-74, QR), 프로필(목록·켜기·대상 앱·표시), 사전, 기록, 일반(앱별 언어·진단 내보내기·라이선스), 키 칸(`FLAG_SECURE`), 키보드 위 줄의 전송 표시. QR 읽기·그리기(사용자 결정 7) | A(화면 틀), B(키보드 쪽 표시), D-73 E, D-74 F |
| E | 동기화 화면(D-71 겉면, D-72 D): 연결·QR·첫 동기화 미리보기·상태·기기 목록·해제·끊기, `SyncWorker`(15분, 네트워크 조건), IME 가 뜰 때·설정 화면을 열 때·변경 5초 뒤의 `sync_now` | D(QR), D-72 D |
| F | (사람, 음성 트랙) 위 9 「사람이 기기로 확인할 것」 전부, D-72 작업 F 의 기기 평가, 첫 릴리스 APK 서명(사용자 결정 6)과 GitHub Releases 올리기. 결과는 판단 기록과 `eval/reports/` | B~E, D-72 F |

## 다른 문서에 넣을 문장

확정되면 다음을 넣는다. 확정된 결정 문서(D-16·D-20·D-70·D-72·D-73·D-74)는 고쳐 쓰지 않고 결정 로그 표의 상태 칸에 「D-75에서 보완」을 붙인다.

- [phase2](../guides/plan/phase2.md) 「모바일」 끝에: 「Android 앱은 받아쓰기 전용 키보드(IME)와 설정·기록 화면을 가진 본 앱이 한 APK 이고, 첫 판의 STT 는 원격·클라우드·릴레이뿐이다(소형 로컬 STT 는 D-72 의 조건부 작업). 비밀번호 칸에서는 받아쓰지 않는다([D-75](../../adr/d-75-android-ime-app.md)).」 「2단계 로드맵」 5 끝에 「([D-75](../../adr/d-75-android-ime-app.md): 첫 판은 GitHub Releases APK, 로컬 STT 는 조건부)」.
- [설정](../guides/design/config.md) 「profiles.yaml」 규칙의 앱 조건 줄: 「앱 조건(`macos_bundle`, `windows_exe`, `android_package`) 중 하나가 맞고 …」, 그 아래에 「`android_package` 는 대소문자를 가린다. Android 에서는 `window_title` 이 늘 맞지 않는다(D-75).」 `context.exclude_apps` 설명에 `android_package`. 「출력」에 「Android 는 `output.mode`·`press_enter` 만 읽는다(D-75)」. (YAML 예시 블록에는 작업 B 가 코드와 함께 넣는다.)
- [단축키와 프로필](../guides/design/hotkeys-profiles.md) 「프로필 선택」에: 「Android 에는 전용 단축키 대신 키보드의 프로필 칩이 있고, 칩으로 고른 프로필은 그 입력 칸에서만 쓴다(D-75).」
- [선택 텍스트](../guides/design/selection-context.md) 「선택 텍스트 읽기」에: 「Android 는 녹음 시작 때 `InputConnection.getSelectedText(0)` 을 한 번 읽고, 결과는 선택 끝에 넣는다. 명령 방식은 Android 에 없다(D-75).」
- [텍스트 입력](../guides/design/text-insertion.md) 끝에 「Android」 절: `commitText`, 클립보드를 쓰지 않음, 넣지 못하면 기록에 남기고 같은 칸일 때만 다음에 넣기, 비밀번호 칸 막기.
- [플로팅 UI](../guides/design/floating-ui.md) 「입력 방식」 끝에: 「Android 는 키보드 안 미리보기 띠로 `output.mode` 를 따르고, 조각별 원문 되돌리기·넣기·버리기만 있다(D-75).」
- [첫 실행 안내](../guides/design/onboarding.md) 맨 앞에: 「Android 의 첫 실행은 [D-75](../../adr/d-75-android-ime-app.md) 「제공자·첫 실행·화면」의 여섯 단계다.」
- [저장소와 크레이트 구조](../guides/design/workspace.md) 「디렉터리」에 `apps/android/`(Gradle, 2단계), 「테스트와 CI」 표에 「Android 앱」 줄(JVM·Robolectric 시험, lint, `assembleDebug`, 에뮬레이터 없음).
- [로그와 진단 정보](../guides/design/logging.md) 「구현 규칙」에: 「Android 의 진단 정보는 파일 로그 대신 `LogSink` 고리 버퍼의 최근 500줄을 싣는다. Kotlin 로그에 `expose()` 결과를 넣지 않는 것을 lint 가 본다(D-75).」
- [AGENTS.md](../../.ruler/AGENTS.md) 원본의 첫 문단(확정 뒤 구현이 시작될 때): Android 앱의 자리(`apps/android/`)와 기기 확인이 음성 트랙이라는 것.

## 다음 결정에 넘김

- **Play·F-Droid 배포:** 데이터 보안 양식, `targetSdk` 갱신 주기, Play App Signing, F-Droid 재현 빌드(Rust·NDK·ONNX Runtime), 앱 안 업데이트 확인.
- **명령 방식(D-66) Android 판**, 미리보기의 다시 정리·다시 말하기, 키보드 안 글자 고치기.
- **소형 로컬 STT:** D-72 작업 G 의 조건 그대로.
- **통계:** 데스크톱 통계가 동기화된 다른 기기의 발화를 셀지, Android 에 통계 화면을 둘지.
- **사설 CA 서버별 신뢰**(사용자 결정 8 의 (다)).
- **iOS:** D-72 대로 범위 밖. 이 결정이 Rust 에 둔 판정(띄어쓰기, 프로필 매칭 규칙)은 iOS 셸도 쓴다. 키보드 확장·본 앱 녹음 흐름은 iOS 결정이 본다.

## 확인할 것

- 키보드가 떠 있는 동안 포그라운드 서비스 없이 `AudioRecord` 가 소리를 받는지(Android 11 이상 백그라운드 마이크 제한, 제조사별). 안 되면 녹음하는 동안만 `microphone` 유형 포그라운드 서비스와 알림 권한(13 이상)을 더하는 작은 결정(작업 B 첫 일).
- Compose 를 `InputMethodService` 안에서 쓸 때 뷰 트리 소유자 이어 붙이기, 키보드 높이·창 인셋, IME 가 다시 만들어질 때(`onCreateInputView` 반복)의 상태 보존(작업 B).
- `getSelectedText` 를 돌려주지 않는 앱(일부 웹뷰·채팅 앱)의 빈도, `getTextBeforeCursor` 가 `null` 인 앱(띄어쓰기를 붙이지 못함).
- `commitText` 가 `true` 를 돌려주고도 실제로 들어가지 않는 앱이 있는지(입력 결과 보고의 정확도).
- 비밀번호 관리자 패키지 이름과 기본 프로필의 Android 패키지(Slack `com.Slack`, 카카오톡 `com.kakao.talk`, Discord `com.discord`, Gmail `com.google.android.gm`)가 맞는지(작업 B, 2026-11-26 기억으로 적음, 확인하지 않음).
- `AudioRecord` 가 16 kHz 를 주지 않는 기기의 리샘플링 비용(Rust, 저사양 기기).
- 받아쓰기 전용 키보드의 쓸모: 키보드를 바꾸는 손이 실제로 받아들일 만한지(작업 F 뒤 사용자 판단, 안 되면 사용자 결정 1 을 다시 연다).
- Chrome 시크릿 탭이 실제로 `IME_FLAG_NO_PERSONALIZED_LEARNING` 을 보내는지, 다른 브라우저는 어떤지.
- ZXing 의 인식률(작은 화면의 QR, 데스크톱 화면을 찍을 때의 모아레).
