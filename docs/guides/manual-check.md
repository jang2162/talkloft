# 데스크톱 앱 수동 확인 절차

- 대상: 데스크톱 앱(`talkloft-app`)을 직접 빌드해 띄우고 받아쓰기를 확인하는 사람
- 관련: [구현 안내](implementation-guide.md) 「수동 확인 목록 (작업 8)」, [배포](design/distribution.md) 「지금: 권한이 풀리지 않게 하기」, [첫 실행 안내](design/onboarding.md)

무엇을 확인하는지는 구현 안내 「수동 확인 목록 (작업 8)」 표가 원본이다. 이 문서는 앱을 빌드해 띄우는 방법과, 그 목록의 항목을 실제로 해 보는 방법을 적는다. 사람의 화면·클립보드·키보드를 건드리므로 사람이 돌린다. 앱 없이 붙여넣기·단축키만 먼저 보려면 구현 안내 같은 절 끝의 `talkloft-platform` 명령을 쓴다.

## 준비 (macOS)

### 1. 코드 서명 인증서 (한 번)

macOS는 접근성·마이크 권한을 서명 정보에 묶어 기억한다. 고정 인증서로 서명해야 다시 빌드해도 권한이 유지된다.

이미 쓰는 코드 서명 인증서(Developer ID·Apple Development 등)가 있으면 새로 만들지 않고 그것을 쓴다. 인증서를 바꾸면 접근성·마이크 권한을 다시 줘야 한다.

1. 키체인 접근 → 메뉴 「키체인 접근 → 인증서 지원 → 인증서 생성…」
2. 이름 `talkloft local signing`, 신원 유형 「자체 서명 루트」, 인증서 유형 「코드 서명」
3. 확인: `security find-identity -p codesigning`

인증서 없이 빌드하면 스크립트가 임시 서명(`-`)으로 빌드하고 경고만 낸다. 임시 서명은 빌드마다 서명 정보가 바뀌므로 **다시 빌드할 때마다 접근성 권한을 새로 줘야 할 수 있다.** 그때는 시스템 설정 → 개인정보 보호 및 보안 → 손쉬운 사용에서 옛 Talkloft 항목을 지우고 다시 켠다. 대안은 Xcode에 Apple ID를 넣고 받는 무료 「Apple Development」 인증서다.

### 2. 음성 구간(VAD) 모델

기본 설정(`vad.backend: silero`)은 Silero VAD 모델 파일 `silero_vad_v4.onnx`가 있어야 녹음을 연다. 아래 「3. 빌드와 서명」의 스크립트가 번들 빌드로 `scripts/fetch-silero-vad.sh`를 불러 이 파일을 고정 주소에서 받고 sha256을 확인한 뒤 앱 번들 `Contents/Resources/`에 넣는다(D-32. 파일 정보와 찾는 순서는 [모델 관리](design/models.md) 「카탈로그」). 그래서 따로 할 일이 없다. 빌드할 때 네트워크가 필요하고, 이미 받은 파일의 sha256이 맞으면 다시 받지 않는다.

- 확인: 빌드 뒤 `ls target/debug/bundle/macos/Talkloft.app/Contents/Resources/silero_vad_v4.onnx`.
- 번들 없이 띄울 때(`cargo run -p talkloft-app` 등)는 `scripts/fetch-silero-vad.sh`가 끝에 출력하는 `TALKLOFT_SILERO_MODEL=…` 줄을 주고 **터미널에서** 띄운다. Finder나 `open`으로 연 앱은 셸 환경 변수를 받지 않는다.
- 모델 파일 없이 보려면 아래 「6. 설정 바꾸기」로 `config.yaml`의 `vad.backend`를 `earshot`으로 바꾼다. 앱이 켜져 있으면 2초 안에 반영한다.

모델 파일을 찾지 못하면 트레이 맨 위에 「할 일」로 음성 구간 모델이 없다는 항목이 보이고, 녹음 단축키를 누르면 녹음 알약에 「녹음할 수 없어요: …」가 6초 보인다. 이것도 확인 항목이다(번들의 파일을 잠시 옮겨 두고 띄워 본다).

### 3. 빌드와 서명

저장소 루트에서:

```bash
pnpm install
TALKLOFT_SIGNING_IDENTITY="talkloft local signing" scripts/macos-dev-build.sh
```

`TALKLOFT_SIGNING_IDENTITY` 는 `security find-identity -p codesigning` 에 나오는 이름을 쓴다. 이미 띄워 쓰던 앱과 같은 인증서로 서명해야 접근성·마이크 권한이 이어진다(`codesign -dvv <앱> 2>&1 | grep Authority` 로 확인).

`pnpm tauri build`(또는 `cargo tauri build`)를 손으로 부르지 않는다. 오류 없이 Silero VAD 모델이 빠진 번들이 나와 녹음을 열지 못한다. 위 스크립트가 쓰는 `pnpm --dir apps/desktop/ui bundle`만 번들 전용 설정(`tauri.bundle.conf.json`)으로 모델을 받아 넣는다([배포](design/distribution.md)).

결과는 `target/debug/bundle/macos/Talkloft.app`이고, CLI는 번들 안 `Contents/MacOS/talkloft`에 들어 있다. 다시 빌드한 뒤 접근성 권한이 그대로 유지되는지도 확인한다(구현 안내 「구현 중 확인할 것」).

### 4. 실행

```bash
open target/debug/bundle/macos/Talkloft.app
# 로그를 터미널에서 보며 띄울 때
target/debug/bundle/macos/Talkloft.app/Contents/MacOS/talkloft-app
```

### 5. STT 모델

첫 실행 안내 4단계의 「받기」로 받는다(기본 설정은 whisper-large-v3-turbo `Q8_0`, 약 886 MB). CLI로 받아도 같은 자리에 들어간다.

```bash
target/debug/bundle/macos/Talkloft.app/Contents/MacOS/talkloft models download whisper-large-v3-turbo
```

### 6. 설정 바꾸기

설정의 원본은 데이터 폴더의 설정 DB(`settings.db`)다. 설정 화면이 아직 없는 설정은 YAML로 내보내 고친 뒤 가져온다([설정](design/config.md) 「YAML 가져오기·내보내기」). CLI는 번들 안의 것을 쓴다.

```bash
TALKLOFT=target/debug/bundle/macos/Talkloft.app/Contents/MacOS/talkloft
$TALKLOFT settings export --output ~/talkloft-settings      # 같은 이름 파일이 있으면 아무것도 쓰지 않는다
# ~/talkloft-settings/config.yaml 등을 고친다. 저장하지 않은 기본값은 주석 줄(`# pause_ms: 400  # 기본값`)이라 `#`을 풀고 값을 바꾼다
$TALKLOFT settings import ~/talkloft-settings/config.yaml           # 미리보기만(바뀌는 키 경로)
$TALKLOFT settings import ~/talkloft-settings/config.yaml --yes     # 쓴다. 앱이 켜져 있으면 2초 안에 반영한다
$TALKLOFT settings history                                          # 가져오기 기록
$TALKLOFT settings undo <기록 ID> --yes                             # 되돌리기
```

아래 표에서 「설정 바꾸기로 …를 넣는다」는 이 절차다. 고친 몫 파일만 골라 가져온다(폴더를 주면 그 안의 몫 파일을 모두 바꾼다).

### 자리

| 무엇 | macOS | Windows |
| --- | --- | --- |
| 데이터 폴더 (설정 DB `settings.db`, 기록 DB, 모델, `onboarding.json`) | `~/Library/Application Support/talkloft/data/` | `%LOCALAPPDATA%\talkloft\` |
| 앱 로그 | 데이터 폴더의 `logs/app-YYYYMMDD.log` | 같음 |

첫 실행을 처음부터 다시 보려면 앱을 끄고 데이터 폴더의 `onboarding.json`을 지운다. 설정 DB까지 처음부터 하려면 `settings.db`(와 `settings.db-wal`·`settings.db-shm`)도 다른 이름으로 옮긴다. 다음 실행에서 설정 DB를 처음 값으로 새로 만들고 전체 안내로 시작한다(설정 DB가 남아 있으면 빠진 항목만 묻는다, [첫 실행 안내](design/onboarding.md) 「준비 상태와 다시 실행」).

## 확인 방법

| 항목 | 해 보는 방법과 기대 |
| --- | --- |
| 첫 실행 | 설정 창이 안내 1단계로 열리고 트레이 아이콘이 생긴다. 트레이 맨 위가 「할 일 N개」이고, 누르면 첫 할 일의 안내 단계로 간다 |
| 권한 | 2단계에서 마이크 「권한 요청」 → 시스템 창. 접근성 「설정 열기」 → 켜면 1초 안에 상태가 「켜짐」이 되고, 단축키가 재시작 없이 등록돼 트레이 할 일이 줄어든다. 안 되면 「다시 시도」·「앱 다시 시작」을 눌러 보고 결과를 적는다. **겹침:** 시스템 설정에서 접근성을 켜고 이 창으로 돌아오자마자 「다음」을 두 번 눌러 4단계(모델)로 간다 → 몇 초 기다려도 3단계(음량 확인)로 되돌아가지 않는다 |
| 권한 (실행 중에 켜기) | 앱을 끄고 `tccutil reset Accessibility dev.talkloft.desktop` 으로 접근성 기록을 지운다(목록에 꺼진 채 남아 있으면 요청 창이 뜨지 않아 아래 요청 창 확인이 거짓으로 통과한다). 앱을 띄워 2단계에 1분쯤 머문다 → 이 동안 시스템 요청 창이 하나도 뜨지 않는다. 접근성 「설정 열기」를 누르고, 그 순간이나 그 뒤에 접근성 요청 창(「…이(가) 손쉬운 사용 기능을 사용하여 이 컴퓨터를 제어하려고 합니다」)이 떴는지 적는다(떠도 실패가 아니다. 입력 모니터링 창은 뜨지 않아야 한다). 시스템 설정에서 Talkloft 를 켠 뒤 이 창으로 돌아온다. **통과:** 셋 중 하나다 — ① 1초 안에 「켜짐」이 되고 단축키 감시가 켜져 3초 안에 다음 단계로 간다(시험 탭 판정이 잡았고 handy-keys 도 등록했다) ② 「켜짐」이 되지만 다음 단계로 가지 않고, 3초 안에 그 자리에 「권한은 켜졌지만 앱을 다시 시작해야 단축키가 켜져요」와 「다시 시도」·「앱 다시 시작」이 보인다(handy-keys 가 `AXIsProcessTrusted()` 로 다시 거른 것). 그 사이 버튼이 떴다 사라지지 않는다 ③ 「꺼짐」 그대로이고 「켰는데도 그대로면 앱을 다시 시작해야 반영돼요」와 「앱 다시 시작」이 보인다. 어느 쪽이었는지 적는다. 확인 전에 터미널에서 `cargo test -p talkloft-platform -- --ignored --nocapture reads_real_event_tap_probe` 를 돌려 두 값(`AXIsProcessTrusted`·`event_tap_allowed`)도 적는다 — 터미널 앱의 권한을 보므로 참고용이다. 「설정 열기」를 누르기 전이나 시스템 설정을 보는 동안에는 ③의 줄이 보이지 않는다 |
| 권한 (다시 시작해 이어 가기) | 위 ②·③에서 「앱 다시 시작」 → **통과:** 앱이 꺼졌다 켜지고 설정 창이 1단계가 아니라 2단계(권한)로 열리며 접근성이 「켜짐」이다. 앱 로그에 `단축키 감시 시작` 이 있다. 데이터 폴더 `onboarding.json` 의 `steps` 에 1단계(`intro`)만 있다 |
| 권한 (마이크 요청) | 앱을 끄고 `tccutil reset Microphone dev.talkloft.desktop` 으로 마이크 기록을 지운다. 앱을 띄워 2단계에서 마이크가 「아직 묻지 않음」인지 본다. 「권한 요청」을 **한 번** 누른다 → 버튼이 「요청 창에서 골라 주세요」로 바뀌어 눌리지 않고, 시스템 마이크 요청 창이 하나 뜬다(그동안 버튼을 더 눌러도 창이 더 뜨지 않는다). 「허용」을 누른다. **통과:** 1초 안에 마이크가 「켜짐」이 된다. 접근성이 이미 켜져 있고 단축키 감시가 돌면 3초 안에 다음 단계로 간다(D-37 의 넘김). 앱 로그에 `microphone request answered` 줄(`state=Granted`)이 하나 있고(3단계로 넘어간 뒤에도 하나다 — 이미 정해졌으면 묻지 않고 이 줄도 남기지 않는다), 3단계로 가기 전에는 `audio capture opened` 줄이 생기지 않는다(마이크를 열어 묻지 않는다). 60초 안에 고르지 않으면 `microphone request timed out` 이 남고 버튼이 다시 눌린다. **거부:** 다시 기록을 지우고 요청 창에서 「허용 안 함」 → 1초 안에 「꺼짐」과 「설정 열기」가 보인다. **건너뛰고 오기:** 다시 기록을 지우고 2단계를 「건너뛰기」로 넘겨 3단계로 간다 → 요청 창이 먼저 뜨고, 허용하면 음량 막대가 움직인다. 창 앞에서 고르는 동안 「소리가 전혀 들어오지 않아요」가 뜨지 않는다. **창이 뜬 채 넘기기:** 다시 기록을 지우고 2단계 「권한 요청」으로 창을 띄운 채 「다음」을 누른다 → 요청 창이 하나만 남고, 허용하면 3단계 음량 막대가 움직이며 `microphone request answered` 줄은 하나다. 터미널에서 `cargo test -p talkloft-platform -- --ignored --nocapture requests_real_microphone` 는 시험 실행 파일에 사용 문구가 없어 창을 띄우지 않고 지금 상태만 출력한다 |
| 마이크·모델 | 3단계에서 말하면 음량 막대가 움직인다. 4단계에서 진행률이 보이고, 받는 중에도 다음 단계로 넘어갈 수 있다. 끝나면 트레이가 「준비됨」이 된다 |
| 입력 장치 고르기 | 3단계 장치 목록에서 다른 장치의 「이 장치 쓰기」를 누른다 → 「저장했어요」, 그 줄에 「쓰는 중」, 음량 막대가 새 장치 소리를 따라간다. 「시스템 기본 장치」를 누르면 기본으로 돌아온다. `talkloft settings export` 로 내보낸 `config.yaml` 의 `audio.input_device` 가 고른 이름(또는 `default`)이다 |
| 저사양 모델 | 권장 사양 미만 기기(Intel Mac 또는 RAM 16GB 미만 Apple Silicon, NVIDIA VRAM 8GB 미만 Windows)에서 4단계 「Whisper Small 쓰기」를 누른다 → 「저장했어요」 뒤 whisper-small 받기가 시작되고, 내보낸 `config.yaml` 의 `stt.providers.local.model` 이 `whisper-small`(양자화 등 다른 필드는 그대로)이다. 받은 뒤 트레이가 「준비됨」이 된다. 권장 사양 이상이면 이 단추가 보이지 않는다 |
| 단축키 연습 | 5단계 입력 칸에서 `right_option`을 누른 채 말하고 뗀다 → 칸에 입력되고 「키를 뗀 뒤 입력까지 N ms」가 보인다. 짧게 탭하면 핸즈프리 녹음이 시작되고 다시 탭하면 끝난다. **방식:** 누른 채 말하기만 두 번 하면 첫째 과제만 ✓가 되고 둘째는 그대로다. 짧게 탭해 켜고 다시 탭해 끈 뒤에야 둘째 과제가 ✓가 된다 |
| 단축키 바꾸기 | 5단계 「단축키 바꾸기」를 누르고 `ctrl+shift+space` 를 누른다 → 「저장했어요」, 표시된 키가 바뀌고 다음 연습부터 새 키로 녹음된다. 기록하는 동안 지금 녹음 키(`right_option`)를 눌러도 받아쓰기가 시작되지 않는다. 오른쪽 Option 하나만 눌렀다 떼면 `right_option`(좌우를 살림)으로 기록된다. `Esc` 만 누르면 「바꾸지 않았어요」, 10초 동안 누르지 않으면 「10초 동안 누른 키가 없어 그만뒀어요」. 기록 중 「그만두기」를 눌러 멈추고, 그 클릭이 단축키로 기록되지 않는다. **떠나기:** 「단축키 바꾸기」를 누른 채 「다음」으로 단계를 옮기고 다른 앱에서 `h` 를 친다 → 녹음 키가 바뀌지 않고 `h` 도 그대로 입력된다. **일반 키:** `a`·`space` 를 누르면 「저장하지 않았어요」(수정 키와 함께 쓰라는 이유. 녹음 칸과 `paste_last` 칸이 같은 문구다), `f13`·마우스 가운데 단추는 저장된다. **줄임 꼴:** `talkloft settings import` 로 `hotkeys: { record: f13 }` 을 넣은 뒤에도 바꿀 수 있고, `mode: toggle` 이 있으면 바꾼 뒤에도 `toggle` 이다. **처리 중:** 연습에서 말한 직후(정리 중) 「단축키 바꾸기」를 누르면 「받아쓰기가 끝난 뒤 다시 누른다」. **겹침:** `talkloft settings import` 로 `hotkeys.paste_last: ctrl+shift+v` 를 넣어 두고 5단계에서 `ctrl+shift+v` 를 누른다 → 「저장하지 않았어요」와 `hotkeys.` 로 시작하는 키 경로가 보이고 녹음 키는 그대로다 |
| 설정 도우미 다시 실행 | 위 셋을 바꾼 뒤 「일반」의 「설정 도우미 다시 실행」으로 안내를 다시 돈다. 3단계에서 장치만 다른 것으로 고르고 4·5단계는 「다음」으로 넘긴다 → 내보낸 `config.yaml` 에서 `audio.input_device` 만 바뀌고 모델·녹음 키는 앞서 고른 값 그대로다. 「다음」·「건너뛰기」만 누르면 설정 DB의 `settings` 값이 하나도 바뀌지 않는다(앱 로그에 `settings changed` 줄이 생기지 않는다) |
| 녹음 알약 | 녹음 중 텍스트 커서 아래(못 읽으면 화면 아래 가운데)에 프로필 이름·음량·경과 시간이 보이고, 떼면 「정리 중…」, 끝나면 사라진다. **알약이 떠 있는 동안에도 TextEdit 등에 계속 타이핑되고 메뉴 막대의 앱 이름이 바뀌지 않아야 한다**(포커스를 빼앗지 않음) |
| 녹음 알약 (캐럿 위치) | 입력 칸에 커서를 두고 녹음한다. **통과:** 알약의 위 변이 커서 줄 바로 아래 약 8pt 에 붙고 가로 가운데가 커서에 맞는다(화면 왼쪽·오른쪽 끝에서는 화면 안으로 밀린다). 텍스트를 선택한 채 녹음하면 선택 범위 바로 아래다. 떼고 「정리 중…」이 되어도 알약이 그 자리에 있고, 내내 커서가 원래 앱에서 깜박이고 메뉴 막대 앱 이름이 바뀌지 않는다. 앱별로 본다 — TextEdit·메모·터미널은 커서 아래, VS Code·Slack 같은 Electron 앱은 접근성 정보를 내주지 않을 수 있어 화면 아래 가운데(대체 위치)가 나와도 통과로 적는다. **화면 아래쪽 줄:** 창을 화면 맨 아래로 내려 마지막 줄에서 녹음 → 알약이 커서 줄 **위** 약 8pt 에 뜬다. **두 번째 모니터:** 배율이 다른 모니터(Retina + 일반)의 입력 칸에서 녹음 → 그 모니터의 커서 아래에 뜨고 크기가 다른 모니터와 같아 보인다. **권한 없음:** 시스템 설정에서 접근성을 끄고 녹음 → 화면 아래 가운데. 어느 경우든 알약이 뜨기까지 눈에 띄게(0.2초 넘게) 늦으면 적는다. 두 입력 칸에서 번갈아 녹음할 때 알약이 지난 녹음 자리에서 잠깐 보였다가 옮겨지면 적는다. 캐럿을 못 읽는 앱에서, 배율이 다른 모니터로 마우스를 옮긴 채 녹음해 알약이 그 모니터 아래 가운데에 뜨는지 본다 |
| 녹음 알약 (전체 화면 Space) | 터미널·Safari 같은 다른 앱을 초록 버튼으로 전체 화면(별도 Space)으로 띄우고, 그 앱 입력 칸에 커서를 둔 채 녹음한다. **통과:** 알약이 전체 화면 앱 위에 보이고, 화면이 다른 Space 로 넘어가지 않으며, 떼면 받아쓴 텍스트가 그 앱에 입력된다(포커스를 빼앗지 않음). 앱 로그의 `pill collection behavior` 줄에서 `collection_behavior` 에 `0x1`·`0x100` 비트가 켜져 있고(예: `0x101`) `window_level` 이 `1000` 인지 본다. 일반 데스크톱에서도 예전처럼 보이는지 함께 본다. 알약이 메뉴 막대·Dock·시스템 대화 상자를 가리면 무엇을 가렸는지 적는다(창 레벨을 1000 으로 올린 대가다) |
| Dock 아이콘 없음 | 앱을 띄우고 설정 창을 연다. **통과:** 시작할 때도(잠깐이라도) Dock 에 Talkloft 아이콘이 보이지 않고, 설정 창이 열려 있어도 Cmd+Tab 목록과 메뉴 막대에 Talkloft 가 없다. 트레이 아이콘은 그대로 있다. 앱 로그의 `app activation policy` 줄에서 `activation_policy` 가 `accessory` 다. 「앱 다시 시작」 뒤에도 같다 |
| 트레이로 연 창이 앞으로 옴 | 설정 창을 닫고 Safari 같은 다른 앱을 앞에 둔 채 트레이 「설정 열기」를 누른다. 「기록」, 설정 창을 연 채 다른 앱으로 옮겨 간 뒤의 「설정 열기」, `fix_last` 단축키로 연 편집 창도 같은 식으로 본다. **통과:** 매번 Talkloft 창이 다른 앱 창 위에 뜨고, 곧바로 치는 키가 그 창에 들어간다. 앱을 띄울 때 열리는 첫 실행 안내도 다른 앱 뒤에 숨지 않는다. 뒤에 뜨거나 키가 원래 앱으로 가면 어느 경로였는지 적는다 |
| 설정 창 복사·붙여넣기 | 설정 창 입력 칸(「사전」의 용어 칸 등)에서 Cmd+A·Cmd+C·Cmd+X·Cmd+V·Cmd+Z 를 눌러 본다. **통과:** 다섯 다 동작한다. 메뉴 막대가 없어도(Accessory 정책) 보이지 않는 기본 메뉴의 Edit 항목이 이 단축키를 받는다. 안 되는 키가 있으면 적는다 |
| 대상 앱 | 구현 안내 표의 앱마다 그 앱 입력 칸에서 받아쓴다. 알약 이름이 기대한 프로필인지(터미널 + Claude Code 창은 「AI 코딩 도구」, Slack·카카오톡·Discord는 「메신저」, 메일은 「문서」), 붙여넣은 뒤 원래 클립보드가 돌아오는지, Enter를 누르지 않는지 본다 |
| 포커스 바뀜·클립보드·취소 | 녹음 중 다른 앱으로 옮겨 가면 붙여넣지 않고 클립보드에만 남고, 알약에 다른 앱으로 옮겨 갔다는 알림이 보인다. Maccy 같은 클립보드 관리자 기록에 받아쓴 텍스트가 없다. 녹음 중·처리 중 `Esc` → 아무것도 입력되지 않고 기록에 「취소」 |
| 녹음 중 마이크 뽑기 | USB 마이크나 블루투스 헤드셋을 입력 장치로 고르고, TextEdit 에서 `right_option` 을 누른 채 3초쯤 말한 뒤 누른 채로 마이크를 뽑거나(헤드셋은 끈다) 키를 뗀다. **통과:** 키를 뗀 뒤 알약이 2초씩 멈춰 있지 않고 곧바로 「정리 중…」으로 넘어가며, 뽑기 전에 말한 부분이 입력된다(조각이 하나도 나오기 전에 뽑았으면 입력하지 않는다, D-30). 앱 로그에 `input stream lost during recording` 줄이 하나 있고, `talkloft traces show <id> --json` 의 `stt_params_json.audio_error` 가 `null` 이 아니다. 마이크를 다시 꽂거나 다른 장치로 바꾸면 다음 받아쓰기가 그대로 된다. 그 로그 줄이 없거나 키를 뗀 뒤 2초쯤 멈췄다면 장치 끊김이 녹음기에 알려지지 않은 것이다 — 장치 종류와 함께 적는다 |
| 기록·`fix_last`·`paste_last` | 트레이 「기록」 → 목록, 누르면 편집 창, 저장하면 「고침」 표시. 설정 바꾸기로 `config.yaml`의 `hotkeys`에 `fix_last: ctrl+alt+f`, `paste_last: ctrl+alt+v`를 넣는다(2초 안에 반영) → `fix_last`로 마지막 결과의 편집 창이 열리고, `paste_last`로 고친 결과가 지금 앱에 붙는다 |
| 로그 | 앱 로그에서 방금 말한 문장과 창 제목을 `grep`해 나오지 않는지 본다 |
| 로그 (ONNX 런타임) | 앱을 띄워 1분 둔다(받아쓰기 한 번 포함). **통과:** 그날의 `app-*.log` 에 `INFO ort::` 줄이 없다(`grep -c "INFO ort::"` 가 0). `TALKLOFT_LOG=debug` 로 띄워도 `ort` 는 `WARN` 이상만 있고, `TALKLOFT_LOG=error`·`off` 로 띄우면 `WARN ort::` 줄도 없으며, `TALKLOFT_LOG=info,ort=info` 로 띄우면 `INFO ort::` 줄이 다시 생긴다 |
| `retry_last` | 설정 바꾸기로 `config.yaml`의 `hotkeys`에 `retry_last: ctrl+alt+r`을 넣는다. TextEdit에서 받아쓴 뒤 설정 바꾸기로 `dictionary.yaml`에 방금 말한 단어의 치환을 넣는다(2초 안에 반영) → `retry_last`. **통과:** 새 치환이 들어간 결과가 지금 앞에 있는 앱에 붙고, 기록에 발화가 둘이다(처음 것은 그대로). 앱을 다시 켠 뒤, 그리고 녹음 중 `Esc`로 취소한 뒤 누르면 알약에 「다시 처리할 녹음이 없어요」가 뜬다 |
| STT 모델 되돌리기 | 설정 바꾸기로 `config.yaml`에 `stt.idle_unload_s: 10`을 넣고, `stt.providers`에 기본과 다른 모델을 하나 더 두고, `profiles.yaml`에 그 모델을 쓰는 프로필을 만든다(두 파일을 함께 가져온다). 그 프로필로 받아쓴 뒤 10초 기다린다. **통과:** 앱 로그에 `stt idle; reverting to the default model` 줄(`from`·`to` 는 제공자 ID)이 남고, 트레이 맨 위가 잠깐 「할 일 1개」(「STT 모델을 올리는 중」)가 됐다가 「준비됨」으로 돌아온다. 다음 기본 프로필 받아쓰기의 첫 조각이 모델 올리기만큼 늦지 않다. 10초가 지나기 전에 그 프로필로 다시 받아쓰면 그때부터 다시 10초를 잰다 |
| 설정 오류 | 내보낸 `config.yaml`을 일부러 틀리게 고쳐(`stt.default: ghost`) `talkloft settings import … --yes` → 파일·줄·키 경로가 보이고 아무것도 쓰지 않는다. 앱은 이전 설정으로 계속 받아쓴다 |
| 연달아 붙여넣기 | 클립보드에 문장 하나를 복사해 둔다. TextEdit에서 짧은 말을 두 번 바로 이어 받아쓴다(첫 결과가 들어가자마자 다시 누름). **통과:** 두 결과가 차례로 들어가고, 끝난 뒤 `Cmd+V`로 붙여넣으면 처음 복사한 문장이 나온다(받아쓴 텍스트가 아니다) |
| 키 직전 포커스 재확인 | 붙여넣기를 읽지 않는 앱(활성 상태 보기의 프로세스 목록을 클릭해 둔다)에서 받아쓴다 — 영수증이 오지 않아 이 붙여넣기는 8초 동안 정산을 기다린다. 첫 키를 뗀 뒤 8초 안에 같은 곳에서 한 번 더 받아쓰고, 둘째 키를 뗀 뒤 바로 TextEdit으로 옮긴다. Finder 바탕화면은 쓰지 않는다 — Finder를 대신하는 파일 관리자(QSpace 등)가 바탕화면을 맡으면 붙여넣기를 읽어 정산 대기가 생기지 않고, 결과는 통과처럼 보여도 대기 없는 평소 확인만 본 것이 된다. **통과:** TextEdit에는 아무것도 입력되지 않고(둘째 붙여넣기가 앞 정산을 기다린 뒤 키 직전에 앱이 바뀐 것을 본다), 둘째 텍스트는 클립보드에 남으며 알약에 다른 앱으로 옮겨 갔다는 알림이 보인다. 대기 중에 잡혔는지는 앱 로그에서 앞 붙여넣기의 `settling: no read within timeout` 줄 바로 뒤에 `target changed before the chord; leaving the text` 줄이 오는 것으로 본다 |
| 정산 뒤 다음 받아쓰기 | 클립보드에 문장 하나를 복사해 둔다. 첫 실행 안내의 연습 칸(talkloft 자기 창)에서 받아쓰고, 결과가 들어가면 곧바로 한 번 더 받아쓴다. TextEdit 에서도 같은 것을 한다. **통과:** 두 번째 받아쓰기도 평소처럼 끝나 입력되고 알약이 닫힌다. 앱 로그에 붙여넣기마다 `settling:` 줄 뒤에 `restored previous clipboard`(그 사이 복사했으면 `clipboard changed externally`) 줄이 있고, `no settlement within` 줄은 없다. 끝난 뒤 `Cmd+V` 로 처음 복사한 문장이 나온다 |
| 녹음 중 설정 바꾸기 | ① `right_option`을 누른 채 말하는 동안 다른 터미널에서 `talkloft settings import`로 무언가 바꾼 `config.yaml`을 `--yes`로 넣는다(예: `vad.pause_ms`) → **통과:** 키를 떼면 녹음이 끝나고 입력된다. ② 같은 방법으로 녹음 중에 `hotkeys.record`를 다른 키로 바꿔 넣는다 → **통과:** 지금 녹음은 원래 키를 떼서 끝나고, 그 뒤부터 새 키로만 녹음된다 |
| 다른 프로세스가 쓴 설정 (D-27 「확인할 것」) | 앱을 켠 채 설정 바꾸기로 `hotkeys.paste_last: ctrl+alt+v`를 넣고 `--yes`를 누른 순간부터 잰다. **통과:** 2초 안에 `ctrl+alt+v`가 마지막 결과를 붙이고, 앱 로그에 `settings changed` 줄(`applied=true`)이 하나 생긴다. 설정 창 「일반」을 열어 두었으면 「바뀐 설정을 적용했어요」가 보인다. 이어서 `talkloft settings undo <기록 ID> --yes` → 2초 안에 `ctrl+alt+v`가 더는 동작하지 않는다. 몇 분 동안 아무것도 바꾸지 않으면 `settings changed` 줄이 더 생기지 않는다(앱 자신은 다시 읽지 않는다) |
| 설정을 읽지 못함 | 앱을 끄고 데이터 폴더에서 `settings.db`를 `settings.db.keep`으로 복사해 둔 뒤 셋 중 하나로 망가뜨린다: ⓐ 깨짐 `printf garbage > settings.db; rm -f settings.db-wal settings.db-shm` ⓑ 더 새 판 `sqlite3 settings.db 'PRAGMA user_version=99'` ⓒ 내용 오류 `sqlite3 settings.db "UPDATE settings_document SET body='{\"stt\":{\"default\":\"ghost\"}}' WHERE name='config'"`. 앱을 띄운다. **통과:** 단축키를 눌러도 녹음되지 않는다. 트레이 맨 위가 「할 일 1개」이고 누르면 설정 창이 열린다. 설정 창이 「설정을 읽지 못해 받아쓰기를 시작하지 않았어요」와 사유(깨짐·더 새 판·내용 오류)를 보이고, ⓒ는 `config: error: stt.default: …` 줄도 보인다(값 `ghost`가 옮겨지지 않는지 본다). ① 「진단 정보 내보내기」 → zip에 `config/settings.withheld.txt`(사유의 종류만)가 있고 `config/config.yaml`은 없으며, `system.txt`에 `settings: 읽을 수 없음(<사유>)` 줄이 있다. ② 「YAML 가져오기 → 파일 고르기」로 `default: ghost`가 든 `profiles.yaml`을 고르면 그 파일·줄이 오류로 보이고 데이터 폴더에 아무것도 생기지 않는다. 맞는 `dictionary.yaml`을 고르면 데이터 폴더에 `settings.db.unreadable-YYYYMMDD-HHMMSS`(와 `-wal`)가 생기고 앱이 다시 시작해 받아쓰기가 되며, 사전에 그 파일의 용어가 있다. ③ 다시 망가뜨리고 「기본값으로 초기화」 → 같은 백업 파일이 하나 더 생기고 앱이 처음 값으로 다시 시작한다. ⓒ에서는 초기화 전에 `talkloft settings export --output x`가 저장된 값을 그대로 꺼내고 `stt.default` 오류를 함께 보인다. 끝나면 앱을 끄고 `settings.db.keep`을 되돌린다 |
| 종료 때 로그 | 받아쓰기를 한 번 한 뒤 트레이 「종료」 → **통과:** 그날의 앱 로그 마지막 줄이 `app exiting`이다(그 앞에 받아쓰기 기록 줄이 빠짐없이 있다) |
| 내용 디버그 모드 | 설정 바꾸기로 `config.yaml` 의 `logging.content_debug_until` 에 2~3분 뒤 시각(예: `"2026-10-15T15:03:00+09:00"`)을 넣는다 → **통과:** 2초 안에 트레이 아이콘 오른쪽 위에 빨간 점이 붙고(Windows 알림 영역도 같다), 트레이 메뉴 맨 위에 「내용 디버그 모드 켜짐 (… 까지)」가 생기고, macOS 메뉴 막대 아이콘 옆에 「내용 기록」이 붙고, 설정 창 「문제 해결」이 「켜져 있어요」로 바뀐다. 받아쓰면 데이터 폴더 `logs/content-YYYYMMDD.log` 에만 문장이 있고 `app-*.log` 에는 없다. 그 시각이 지나면 1초 안에 모두 사라진다(설정 값은 지워지지 않는다 — `talkloft settings export`로 보면 그 시각이 그대로다). 값을 틀리게(`abc`) 넣으면 설정 창 「일반」에 `content_debug_until` 경고가 보이고 꺼진다 |
| 내용 디버그 버튼 | 설정 창 「문제 해결」 → 「1시간 켜기」. **통과:** 누른 뒤 1초 안에 트레이 빨간 점·메뉴 맨 위 「내용 디버그 모드 켜짐 (… 까지)」·macOS 「내용 기록」이 생기고, 화면이 「켜져 있어요. <지금+1시간>까지 …」로 바뀐다. 「24시간 켜기」 → 끝 시각이 지금부터 24시간 뒤로 바뀐다. 「끄기」 → 1초 안에 모두 사라진다. `talkloft settings export --output x` 의 `config.yaml` 에 `content_debug_until` 이 끈 시각(지운 값·`null` 이 아니다)으로 남아 있다. `talkloft settings history` 에 이 버튼 줄은 없다 |
| 설정 화면 (칸마다 저장) | 설정 창 「기본 설정」에서 언어를 「자동 감지」로 바꾼다 → 「저장했어요.」 다음 받아쓰기부터 영어 문장이 영어로 나온다. `talkloft settings export` 의 `config.yaml` 에 `stt.language: null` 이 있다. 「기본값으로」 → 그 줄이 기본값 주석 줄로 돌아가고 칸 옆에 「기본값」 표시가 붙는다. 입력 장치를 다른 장치로 고르면 다음 녹음이 그 장치로 되고(음량 확인), 「시스템 기본 장치」를 고르면 `audio.input_device: default` 가 저장된다. STT 모델을 다른 카탈로그 모델로 고르면 트레이가 「할 일」(모델 받기)로 바뀌고, 「GGUF 파일 직접 고르기」로 고른 파일은 절대 경로 `model_path` 로 저장되고 `model` 줄은 없어진다. **녹음 중**에 다른 칸(언어)을 바꿔도 지금 녹음은 그대로 끝나고 입력된다 |
| 설정 화면 (단축키) | 키 기록은 첫 실행 안내와 같은 기록기(`HotkeyRecorder`, `record_hotkey`)를 쓴다. 「기본 설정 → 단축키 → 마지막 결과 다시 붙여넣기 → 바꾸기」를 누르고 `ctrl+option+v` 를 눌렀다 뗀다. **통과:** 칸이 「⌃ Control + ⌥ Option + V」가 되고 「저장했어요.」, 2초 기다리지 않아도 바로 그 키로 마지막 결과가 붙는다. 녹음 키를 오른쪽 Command 로 기록하면 `right_cmd` 로 저장되고 다음 녹음부터 그 키로만 녹음된다(녹음 방식은 그대로). 「녹음·처리 취소」에 녹음 키와 같은 키를 기록하면 칸 옆에 `hotkeys` 키 경로가 든 빨간 오류가 보이고 저장되지 않는다(`talkloft settings export` 로 확인). 「없음」 → `null`, 「기본값으로」 → 그 키가 사라짐을 export 로 본다. 녹음 키와 `paste_last`·`retry_last`·`fix_last` 에 글자 키(`a`)·Space 나 Shift 만 붙인 키를 기록하면 칸 옆에 그 키 경로의 거부 이유가 보이고 저장되지 않는다(첫 실행 안내와 같은 규칙. 등록한 키는 모든 앱에서 가로채므로). `cancel` 은 `end` 처럼 단독 키도 저장된다(녹음·처리 중에만 등록된다). 기록하는 동안 지금 녹음 키를 눌러도 녹음이 시작되지 않는다 |
| 설정 화면 (기록 중 설정 바뀜) | 「기본 설정 → 단축키 → 녹음 → 바꾸기」를 누른 채(기록 중) 터미널에서 `talkloft settings import` 로 다른 칸(`audio.input_device` 등)을 바꾸고 3초 기다린다(앱은 2초마다 읽는다). 그다음 지금 녹음 키(`right_option`)를 눌렀다 뗀다. **통과:** 받아쓰기가 시작되지 않고(녹음 알약이 뜨지 않는다) 그 키가 기록기에 온다. 첫 실행 안내 5단계 「단축키 바꾸기」 중에 설정 화면에서 다른 칸을 저장해도 같다. 기록이 끝난 뒤(저장·「그만두기」·10초 시간 초과 모두)에는 그때 설정의 녹음 키로 받아쓰기가 된다 |
| 설정 화면 (사전) | 「사전」에서 용어 `Tauri` 를 더하고, 치환 `타우리 → Tauri` 를 더한 뒤 「타우리를 써요」라고 받아쓴다. **통과:** 「Tauri를 써요」로 입력된다. 지우기 단추로 지운 뒤 다시 받아쓰면 바뀌지 않는다. 같은 「찾을 말」로 다시 더하면 줄이 늘지 않고 그 규칙이 바뀐다. `talkloft settings history` 에 화면 변경 줄은 없다 |
| API 키 | 「API 키」에서 `keychain:anthropic` 에 키를 붙여 넣고 「저장」. **통과:** 상태가 「넣어 둠」이 되고 입력 칸이 비며, 키가 다시 보이지 않는다. macOS 「키체인 접근」에 서비스 `talkloft`, 계정 `anthropic` 항목이 생긴다. 체인에 그 제공자가 있으면 다음 받아쓰기부터 LLM 정리가 된다(앱을 다시 켜지 않는다). 「지우기」 → 「아직 없음」. 앱 로그에서 넣은 키를 `grep` 해 나오지 않는다 |
| API 키 (읽지 못함) | `keychain:anthropic` 에 키를 넣어 둔 뒤 터미널에서 `security lock-keychain ~/Library/Keychains/login.keychain-db` 로 로그인 키체인을 잠근다. **화면 값:** 「일반」·「기본 설정」·「사전」 사이를 옮겨 다니는 동안에는 키체인 암호 창이 뜨지 않는다(화면 값은 보안 저장소를 읽지 않는다). 칸을 저장하면 runtime 이 구성을 다시 만들며 `llm.chain` 이 참조하는 키를 읽으므로, 기본 설정(`anthropic-fast` 가 `keychain:anthropic` 을 쓴다)에서는 저장 때 창이 뜰 수 있다 — 이 줄의 실패가 아니다. **읽지 못함:** 「API 키」를 열고 암호 창이 뜨면 「취소」한다 → 그 키가 「아직 없음」이 아니라 빨간 「읽지 못함」이고 아래에 「이유: 보안 저장소의 `keychain:anthropic` 를 다루지 못했다: …」 줄이 보인다. 키 값이나 그 일부는 화면·로그 어디에도 없다. `security unlock-keychain` 뒤 다른 절로 갔다가 「API 키」를 다시 열면 「넣어 둠」이다 |
| 가져오기·내보내기·되돌리기 | 「가져오기·내보내기 → 폴더 골라 내보내기」로 빈 폴더를 고른다 → 몫 파일들이 생긴다. 같은 폴더로 다시 내보내면 덮어쓸 파일 목록과 「덮어쓰기」를 묻고, 「취소」하면 아무것도 바뀌지 않는다. 내보낸 `dictionary.yaml` 의 `vocabulary` 순서를 바꾸고 용어 하나를 더해 「파일 고르기」로 가져온다. **통과:** 미리보기에 「사전 (dictionary.yaml) 더함 1 · … · 순서 바뀜」과 그 용어가 보이고, 「가져오기」를 누르기 전에는 사전 화면이 그대로다. 「가져오기」 → 「저장했어요.」, 변경 기록 맨 위에 「가져오기 · 사전」 줄이 생긴다. 그 줄의 「되돌리기」 → 미리보기(그 용어 지움·순서 바뀜) → 「되돌리기」 → 사전이 원래대로 돌아오고 기록에 「되돌리기」 줄이 생긴다. 틀린 `config.yaml`(`stt.default: ghost`)을 고르면 파일·키 경로 오류가 보이고 아무것도 바뀌지 않는다. 「합치기」로 `config.yaml` 을 고르면 「합치기는 프로필과 사전만」 오류가 보인다 |
| 진단 정보 내보내기 | 설정 창 「문제 해결 → 포함할 파일 보기」 → **통과:** 목록에 `logs/`·`config/`(설정 DB를 가려 내보낸 YAML, `settings.db` 파일은 없다)·`system.txt` 가 있고, 내용 로그는 「내용 디버그 로그도 넣기」를 체크했을 때만 생긴다. 「저장할 곳 골라 만들기」 → 저장 대화 상자가 뜨고, 고른 곳에 zip 이 생기며 Finder(Windows 는 탐색기)에서 그 파일이 선택돼 보인다. Windows 는 공백이 든 폴더(예: `OneDrive - 회사`)에 저장해도 그 파일이 선택돼 보인다. 취소하면 아무것도 생기지 않는다. 이미 있는 파일 이름을 골라 대화 상자의 바꾸기를 승인해도 덮어쓰지 않고 「이미 같은 이름의 파일이 있어 덮어쓰지 않았어요」가 보이며 원래 파일은 그대로다. zip 의 `system.txt` 에 `ram`·`gpu_device`·`permission.*`·`hotkeys` 줄이 있고 사용자 이름이 든 경로가 없다. `config/config.yaml` 의 `model_path` 는 `<redacted>` 다 |
| Secure Input 대체 단축키 | 설정 바꾸기로 `config.yaml` `hotkeys`에 `paste_last: ctrl+alt+v`, `fix_last: fn+f`를 넣는다. 터미널을 앞에 두고 메뉴 「Terminal → 보안 키보드 입력」을 켠다. **통과:** ① 켜고 3초가 지나기 전에는 트레이에 경고 줄이 없고, 3초가 지나면 준비 상태 바로 아래에 「Secure Input 켜짐 (Terminal): fix_last 동작 안 함」이 생긴다(준비 상태 「할 일」 수는 그대로다). ② 터미널에서 `right_option`으로 녹음하는 중에 `Esc` → 취소된다. `ctrl+alt+v` → 마지막 결과가 붙는다. ③ 「보안 키보드 입력」을 끄면 1~2초 안에 경고 줄이 사라지고, 터미널 밖에서 `Esc`가 평소처럼 다른 앱에 간다. ④ 앱 로그에 `SecureInput ENABLED (held by pid N)`이 있고 `Terminal`이라는 이름은 없다 |
| Secure Input 중 누른 채 끄기 | 설정 바꾸기로 `config.yaml`의 `hotkeys.record`를 `ctrl+alt+space`(맥 키보드로 Control + Option + Space, push_to_talk 또는 hybrid)로 바꾼다. 맥 기본 터미널(Terminal.app)을 맨 앞에 두고 메뉴 막대 「터미널」(영어 화면은 Terminal) 메뉴의 「보안 키보드 입력」(Secure Keyboard Entry)을 켜고 3초 기다린다 — 다른 터미널 앱이 앞에 있으면 이 메뉴가 보이지 않는다. `ctrl+alt+space`를 누른 채 말하면서 마우스로 같은 메뉴를 꺼 「보안 키보드 입력」을 해제하고, 2초 뒤 키를 뗀다. 메뉴 대신 브라우저 로그인 화면의 비밀번호 칸을 써도 된다 — 칸을 클릭해 3초 기다린 뒤(보안 입력이 켜진다), 키를 누른 채 칸 바깥을 클릭해 끈다. **통과:** 키를 떼는 순간 녹음이 끝나고 입력된다(녹음이 계속되면 실패). 이어서 같은 키로 한 번 더 녹음해 평소처럼 동작하는지 본다. 녹음이 계속되면 handy-keys 이벤트 탭이 Carbon 보다 먼저 뗌을 막은 것이다(대체 등록 남기기 방식이 듣지 않는다). |
| Secure Input 쥔 앱 바뀜 | 「Secure Input 대체 단축키」와 같이 `fix_last: fn+f` 를 넣는다. 터미널에서 「보안 키보드 입력」을 켜고 3초 기다려 경고 줄에 「(Terminal)」이 보이면, 다른 터미널 앱(iTerm2 등)에서도 보안 키보드 입력을 켠 뒤 Terminal 쪽을 끈다. **통과:** Secure Input 이 켜진 채로 1~2초 안에 경고 줄의 괄호 안 이름이 새 앱으로 바뀐다(이름은 추정이라 부모 프로세스 이름이 나올 수 있다). 앱 로그에는 `SecureInput holder changed (pid N)`만 있고 앱 이름은 없다. 영어 `(process no longer running)`은 어디에도 보이지 않는다. 경고 줄이 잠깐 사라졌다가 3초 뒤 새 이름으로 다시 뜨고 로그에 `SecureInput ENABLED (held by pid N)` 이 남으면 Secure Input 이 한 번 꺼졌다 켜진 것이다 — 실패로 적지 않고 다시 해 본다. 어느 쪽이든 로그에 앱 이름은 없어야 한다 |
| 녹음 알약 (모양) | 녹음·「정리 중」·알림을 각각 띄워 본다(알림은 녹음 중 다른 앱으로 옮겨 가면 뜬다). 밝은 모양과 어두운 모양(시스템 설정 → 화면 모드)에서 한 번씩 본다. **통과:** 알약이 320×60 창을 가득 채운 둥근 모양이고, 글자가 잘리거나 겹치지 않으며, 알림 문구가 두 줄 안에 들어간다. 둥근 모서리 바깥에 흰색·회색 사각 바탕이 비치면 **실패로 적지 않고 「모서리 바탕 보임」으로 따로 적는다** — 알약 창을 투명하게 만들지 않은 것이 원인이고(전에도 같았다), 고치는 것은 사용자 결정 18(알약 창 종류)과 함께 정한다. 녹음 표시·포커스를 지키는 것(위 「녹음 알약」 행)이 깨지면 실패다 |
| 녹음 알약 (조각 텍스트) | TextEdit 에서 `right_option` 을 누른 채 10초쯤 쉬엄쉬엄 길게 말한다. **통과:** 말하는 동안 알약 둘째 줄에 받아쓴 말이 흐리게 붙어 가고(쉴 때마다 조각 하나씩, 사전 치환 전 STT 원문), 한 줄을 넘으면 앞이 잘리고 끝이 보인다. 키를 떼면 그 줄이 사라지고 「정리 중」이 된다. 곧바로 다시 녹음하면 둘째 줄이 앞 녹음의 말 없이 「듣고 있어요」부터 시작한다. 앱 로그에서 방금 말한 문장을 `grep` 해 나오지 않는다 |
| 녹음 중에 끝난 앞 발화 알림 | Slack 입력 칸에서 길게 말하고 떼자마자 TextEdit 으로 옮겨 가 곧바로 다시 녹음을 시작한다(앞 발화는 다른 앱으로 옮겨 가서 클립보드에만 남는다). 앞 발화가 끝나는 동안 알약은 녹음 표시를 지킨다. 다음 녹음을 끝낸다. **통과:** 다음 발화가 TextEdit 에 들어간 뒤 알약에 「앞 받아쓰기: 다른 앱으로 옮겨 가서 클립보드에만 남겼어요」가 뜨고, `Cmd+V` 로 앞 발화 텍스트가 나온다. 다음 녹음을 `Esc` 로 취소해도 같은 알림이 뜬다. 다음 녹음에서 아무 말도 하지 않고 떼면 「들린 말이 없어요」가 먼저 뜨고, 그것이 닫힌 뒤 「앞 받아쓰기: …」가 이어 뜬다. 설정 창 「기록」에서 앞 발화 줄에 「클립보드에만」 표시와 안내 문장이 보인다 |

## Windows

Windows 지원 단계([D-40](../adr/d-40-defer-windows-support.md))에서 한다. MVP 로드맵 1~9단계에서는 이 절을 돌리지 않는다. 그때 위 목록을 같은 방식으로 반복한다. 서명 스크립트는 없다.

```bash
pnpm install
pnpm --dir apps/desktop/ui bundle --debug --bundles nsis        # 설치 파일
pnpm --dir apps/desktop/ui tauri dev                            # 또는 개발 서버와 함께 바로 실행
```

- 번들 빌드는 Silero 받기에 `bash`를 쓴다. PATH에서 Git Bash의 `bash.exe`가 `C:\Windows\System32\bash.exe`(WSL)보다 앞에 있어야 한다.
- 기본 녹음 단축키는 `ctrl+alt+space`, `hybrid`다. 한국어 키보드(AltGr 배열이 아님)에서 Ctrl+Alt+Space를 누른 채 말하고 떼면 녹음이 멈추고 입력되는지, 짧게 눌러 핸즈프리로 시작·종료되는지 본다. 오른쪽 Alt가 한/영 키로 들어오는지는 구현 안내 「구현 중 확인할 것」의 해당 줄로 따로 본다.
- Silero 모델 파일을 줄 때는 앱을 띄우는 셸에서 `$env:TALKLOFT_SILERO_MODEL = "<파일 경로>"`(PowerShell)를 준다.
- **녹음 알약 포커스:** 메모장에 타이핑하는 중 녹음 단축키를 눌러 알약이 떠도 메모장의 텍스트 커서가 그대로 깜박이고 제목 표시줄이 활성 색으로 남아야 한다. 받아쓰기 결과가 메모장에 붙고 기록 상태가 「입력함」(`inserted`)이어야 한다. 알약이 포커스를 가져가면 모든 받아쓰기가 「클립보드에만」이 된다. 처리가 끝나면 알약이 사라져야 한다(안 사라지면 숨기는 경로의 문제다, [텍스트 입력](design/text-insertion.md) 「포커스 앱 감지」).
- **녹음 알약 위치:** 메모장·워드패드에서 녹음하면 알약의 위 변이 텍스트 커서 줄 바로 아래(100% 배율에서 약 8px, 150% 에서 약 12px)에 붙고 가로 가운데가 커서에 맞아야 한다. 창을 화면 맨 아래로 내려 마지막 줄에서 녹음하면 커서 줄 위에 뜬다. 배율이 다른 보조 모니터(예: 150%)의 메모장에서도 그 모니터의 커서 아래에 뜨고 알약 크기가 주 모니터와 같아 보여야 한다. Chrome·VS Code·Windows 터미널은 시스템 캐럿을 쓰지 않을 수 있어 화면 아래 가운데(대체 위치)가 나와도 통과로 적는다. 위 「녹음 알약 포커스」도 같은 녹음에서 함께 본다.
- 관리자 권한으로 띄운 앱(터미널 등)에는 붙여넣기가 막혀 클립보드에만 남고 알림이 뜨는지 본다.
- **진단 정보의 OS 버전:** `talkloft diagnostics export --output diag.zip` 으로 만든 zip 의 `system.txt` 에 `os_version: Microsoft Windows [Version …]`(예: `[Version 10.0.26100.1234]`) 줄이 있어야 한다. `os_version: unknown` 이면 `cmd /C ver` 를 읽지 못한 것이다.

## 결과 남기기

통과하지 못한 항목은 무엇을 했고 무엇이 보였는지(알약 알림 문구, 기록 화면의 상태, 트레이 할 일)를 적어 넘긴다. 앱 로그에는 받아쓴 내용이 없으므로 함께 넘겨도 된다. 붙여넣기 영수증이 오지 않는 앱은 그 프로필의 `output.restore`를 `fixed_delay`로 바꿔 다시 본다([텍스트 입력](design/text-insertion.md) 「붙여넣기」).
