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

사람 대신 에이전트가 확인할 때:

- 말소리는 `say -v Yuna "<문장>"` 을 스피커로 틀어 내장 마이크로 받는다. 틀기 전에 출력 음소거를 풀고, 끝나면 음량·음소거를 되돌린다.
- 키를 보내기 직전마다 맨 앞 앱을 `lsappinfo front` 로 확인한다. 설정 창이 키 창을 가져가도 System Events 는 맨 앞 앱을 이전 앱으로 답할 수 있다.
- 트레이 아이콘이 메뉴 막대에서 가려져 누를 수 없으면 `hotkeys.fix_last` 를 가져오기로 잠시 넣고 그 키로 설정 창을 연다. 끝나면 되돌린다.
- 셸에 화면 기록 권한이 없으면 `screencapture` 가 검게 나오고 알약 창은 접근성 트리에 없다. 알약 문구는 사람이 보거나 앱 로그(`recording not started` 등)로만 판정한다.
- 시작 전에 `settings export` 로 설정을 내보내 두고, 끝나면 가져와 다시 내보낸 것과 `diff -r` 가 비는지 본다.
- VS Code 같은 Electron 앱의 복사 키 대체·빈 선택 확인은 그 앱을 새로 띄운 뒤 접근성 도구로 조회하지 않고 키만 보낸다. 한 번 조회하면 Chromium 접근성이 켜져 `read` 가 `Unsupported` 대신 `Nothing` 이 된다. VS Code 를 따로 띄울 때 `--user-data-dir` 경로는 103자보다 짧아야 한다(IPC 소켓 경로 제한).
- TextEdit 새 문서는 닫기 전에 iCloud `~/Library/Mobile Documents/com~apple~TextEdit/Documents/` 에 자동 저장될 수 있다. 끝나면 그 폴더를 보고 시험 문서는 휴지통으로 옮긴다. Finder 를 앞에 두고 받아쓰면 붙여넣기가 `.textClipping` 파일을 만든다.
- 합성한 수정 키 누름(CGEvent `flagsChanged`)은 녹음 키로 인식되지 않는다. 수정 키 섞임 확인은 사람이 한다.
- 클립보드에 표시값을 넣기 전에 원래 클립보드를 형식 목록까지 저장해 두고, 끝나면 되돌린다. 원래 비어 있었으면 `pbcopy` 로 빈 글자를 넣지 말고 `NSPasteboard.clearContents()` 로 비운다.
- `open -g` 로 띄워도 설정 창이 함께 뜬다. 맨 앞 앱이 Talkloft 인지 확인하고 `Cmd+W` 로 닫는다. 설정 창이 다시 필요하면 `hotkeys.fix_last` 키를 쓴다.
- 다른 에이전트의 브라우저 등 다른 앱이 확인 중에 앞으로 올 수 있다. 키마다 맨 앞 앱을 확인하고, 다르면 그 회차를 멈춘다.
- TextEdit 시험은 새 문서 대신 디스크의 `.txt` 를 열어 쓰면 iCloud 자동 저장이 생기지 않는다.
- 시험용 VS Code 프로필의 `settings.json` 에 `"chat.disableAIFeatures": true` 를 넣고 띄우면 Copilot 로그인 창이 뜨지 않는다.
- Safari 를 `open` 으로 띄우면 포커스가 주소창에 있어 `Cmd+A` 가 URL 을 고른다. 본문을 클릭한 뒤 고른다.
- VS Code 를 새 `--user-data-dir` 로 띄우면 Copilot 로그인 창이 뜨고, 창을 클릭하다 기본 브라우저에 GitHub 인증 페이지가 열릴 수 있다. 창 전환은 클릭 대신 키로 하고, 인증 탭이 열렸으면 진행하지 말고 닫는다.
- 입력 소스가 한글이면 합성 키로 하는 TextEdit 선택이 어긋난다(`Cmd+Shift+→` 가 한 글자만 고름). TextEdit 같은 접근성 앱에서는 `AXSelectedTextRange` 를 직접 설정해 고른다.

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
| 단축키 연습 | 5단계 입력 칸에서 `right_option`을 누른 채 말하고 뗀다 → 칸에 입력되고 「키를 뗀 뒤 입력까지 N ms」가 보인다. 짧게 탭하면 핸즈프리 녹음이 시작되고 다시 탭하면 끝난다. **방식:** 누른 채 말하기만 두 번 하면 첫째 과제만 ✓가 되고 둘째는 그대로다. 짧게 탭해 켜고 다시 탭해 끈 뒤에야 둘째 과제가 ✓가 된다. **다른 녹음 방식:** 설정 창에서 녹음 방식을 「누르는 동안 녹음」·「한 번 눌러 시작, 다시 눌러 끝」·「빠르게 두 번」으로 바꿔 각각 안내 5단계를 연다(설정 도우미 다시 실행) → 과제가 그 방식에 맞는 하나만 보이고(누르는 동안은 누른 채 말하기, 나머지 둘은 켜고 다시 눌러 끄기), 그 방식으로 한 번 하면 ✓가 된다. 끝나면 녹음 방식을 되돌린다 |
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
| 설정 화면 (프로필) | 설정 창 「프로필」을 연다(D-49, [config](design/config.md) 「설정 화면: 프로필」). 목록 위에 「앱 매칭은 위에서부터 처음 맞는 프로필」 줄이 있다. **목록:** 새 id `slack` 로 「빈 프로필 만들기」 → 목록 끝에 생긴다. 같은 id·빈 id 는 칸 옆에 오류가 나고 목록이 늘지 않는다. `messenger` 를 고르고 「복제」(id `messenger2`) → 내보낸 `profiles.yaml` 에서 `messenger2` 에 `name`·`hotkey` 가 없고 나머지는 같다. ↑·↓ 로 옮기면 내보낸 순서가 바뀐다. 기본 프로필(`messenger`)의 「지우기」 확인 문구에 「기본 프로필이 없어지면 맞는 프로필이 없는 앱은 기본 설정으로 받아써요」가 있고, 지우면 `default:` 줄도 없어진다. **칸:** 대상의 「설치된 앱에서 더하기」 목록에 이 기기의 앱 이름(Slack·카카오톡 등)이 보이고, 고르면 번들 ID 가 저장된다. 목록에 없는 ID 는 직접 입력으로 더한다. 그 앱에서 받아쓰면 녹음 알약에 그 프로필 이름이 보인다. 전용 단축키를 기록하면(`ctrl+alt+k` 등) 앱과 상관없이 그 프로필로 녹음되고, 글자 키 하나는 칸 옆에서 거부된다. STT 모델을 `stt.default` 와 다른 카탈로그 모델(whisper-small)로 고르면 「첫 조각이 늦어져요」와(받지 않았으면) 「받기」가 보이고, 내보낸 `config.yaml` 에 `local-whisper-small` 제공자가 생기며 프로필이 그것을 가리킨다. 다른 프로필에서 같은 모델을 골라도 제공자가 늘지 않는다. 정리 방식 「정리 안 함」 → 그 앱에서 받아쓰면 LLM 없이 입력된다(체인 줄은 남는다). 「설정 화면의 방식 따름」 → `llm.chain`·`llm.enabled` 줄이 없어진다. 추가 지시문을 비우고 저장하면 `instructions` 줄이 없어진다. 언어 「기본 따름」은 `stt.language` 줄을 지우고, 「자동 감지」는 `language: null` 을 쓴다. 붙여넣기 키 `a+b` 는 칸 옆 오류다. **통과:** 칸마다 「저장했어요.」 또는 칸 옆 오류이고, `talkloft settings history` 에 화면 변경 줄이 없다 |
| 첫 실행 안내 7단계 | 「일반」의 「설정 도우미 다시 실행」으로 7단계(프로필)까지 간다(6단계 다음, 8단계 앞). 프로필마다 이름·켜짐·「기본」 표시·전용 단축키와, 맞는 설치 앱 이름(메신저면 깔린 Slack·카카오톡 등)이 보인다. 맞는 앱이 깔려 있지 않은 프로필은 「이 기기에 맞는 앱이 없어요」다. `document` 를 끈다 → 「저장했어요」, 내보낸 `profiles.yaml` 의 `document` 에 `enabled: false` 만 더해진다. 이미 켜진 프로필을 다시 켜는 것은 「그대로 뒀어요」이고 설정이 바뀌지 않는다(앱 로그에 `settings changed` 줄이 없다). 「다음」·「건너뛰기」만 누르면 아무것도 쓰지 않는다. 데이터 폴더 `onboarding.json` 의 `steps` 에 `profiles` 가 기록된다 |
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
| 미리보기 (입력 방식) | 설정 창 「프로필」에서 `messenger` 의 「출력 → 입력 방식」을 바꿔 가며 Slack 에서 다섯 단어 넘게 받아쓴다([floating-ui](design/floating-ui.md) 「입력 방식」, D-51). **바로 입력:** 예전처럼 바로 붙는다. **항상 미리보기:** 키를 떼면 「정리 중」 알약이 사라지고 커서 아래(넘치면 위, 커서를 못 읽으면 화면 가운데)에 미리보기 패널이 뜨며 아직 아무것도 붙지 않는다. **바뀌었을 때만:** 말투를 그대로 두는 정리면 바로 붙고, API 키를 지워 정리가 실패하게 하면(원문 폴백) 패널이 뜬다. `talkloft traces show <id> --json` 의 `output_mode` 가 실제로 간 쪽(`auto`·`preview`)이다. 입력 방식을 바꾼 칸은 「저장했어요.」이고 `talkloft settings export` 의 `profiles.yaml` 에 `output.mode` 가 있다 |
| 미리보기 (`Tab`) | 입력 방식이 「바로 입력」인 프로필로 녹음하는 중에 `Tab` 을 누르고 뗀다 → 이번 발화만 패널이 뜬다. 다음 발화는 다시 바로 붙는다. 키를 뗀 뒤 「정리 중」 동안(녹음 없음) 누른 `Tab` 은 아무것도 바꾸지 않는다 — 그 발화는 바로 붙는다. 받아쓰지 않을 때(녹음·처리 중이 아닐 때) `Tab` 은 다른 앱에서 평소처럼 들어간다. 녹음 중 누른 `Tab` 이 대상 앱에 들어가면 실패다 |
| 미리보기 (조작) | 패널을 띄워 키마다 해 본다. 위쪽 줄에 프로필·붙여넣을 앱 이름·LLM 제공자가 있고, 정리된 텍스트가 문장마다 한 줄씩 보이며 고른 줄 아래 「원문: …」(사전 치환 후 텍스트)이 보인다(정리가 그 줄을 바꾸지 않았으면 원문 줄은 없다 — 「리액트」→「React」처럼 사전 치환만으로 바뀐 줄은 원문도 「React」다). 패널이 떠 있는 동안 메뉴 막대 앱 이름은 받아쓰던 앱 그대로이고, 실제 키보드 입력이 패널에 간다(앱 로그 `preview panel converted` 에 `prevents_activation=Some(true)`). 말투·어미를 바꾼 줄에 「⚠ 말투 바뀜」 같은 표시가 붙는다. `↑` `↓` 로 줄을 옮긴다. `E`(한글 입력 소스에서도) 또는 줄 클릭 → 그 줄이 편집 칸이 되고, 한글을 조합하는 중의 Enter·화살표는 조합만 끝내고 편집을 끝내지 않는다. Enter 로 끝내면 줄에 「고침」. `R` → 원문으로(「원문」). `Delete` → 줄이 그어지고(「지움」) `R` 로 되살아난다. `⌘E` → 전체 편집 칸, `⌘Enter` 로 끝낸다. `I` 또는 `ⓘ` → STT 모델·사전 치환·프롬프트 버전 요약. 키 안내 줄에 `Space 길게 다시 말하기`·`1~9 다른 프로필` 이 있다. `Enter` → 패널이 닫히고 고친 텍스트가 붙는다(Enter 는 프로필대로). `⌘Enter` → 붙인 뒤 Enter 를 누른다. `Esc` → 아무것도 붙지 않고 기록에 「취소」, 이어서 `paste_last` 를 누르면 패널에 있던 결과(고쳤으면 고친 것)가 붙는다(D-52) |
| 미리보기 (포커스) | TextEdit 에서 받아써 패널을 띄운다. **통과:** 패널이 떠 있는 동안 메뉴 막대의 앱 이름이 TextEdit 그대로이고 Dock·Cmd+Tab 에 Talkloft 가 없으며, 패널에 친 키가 패널로 간다(E·R 등이 TextEdit 에 들어가지 않는다). `Enter` 뒤 텍스트가 TextEdit 에 들어간다(패널로 붙지 않는다). 앱 로그의 `preview panel converted` 줄에 `style_mask` 의 `0x80` 비트가 켜져 있고 `window_level` 이 `1000` 이다. 다른 앱을 전체 화면으로 띄운 Space 에서도 패널이 그 위에 뜬다. **창 클래스 바꾸기의 가정:** ① tao ivar — 패널을 열고 닫기를 열 번 넘게 되풀이하고, 연 채로 다른 앱을 오가고 화면 해상도·모니터를 바꿔도 앱이 죽지 않는다(`TaoWindow` 가 ivar `focusable` 하나뿐이라는 가정, tao 를 올리면 다시 본다) ② 첫 응답자 — 패널을 연 뒤 클릭하지 않고 바로 `↓`·`E` 를 누르고 편집 칸에 한글을 쳐 패널에 들어간다. 패널을 닫았다가 다시 띄워도 클릭 없이 `↓` 가 먹는다(다시 그려진 화면의 포커스)(콘텐츠 뷰의 첫 하위 뷰가 웹뷰라는 wry 구조 가정, wry 를 올리면 다시 본다) |
| 미리보기 (다른 앱으로 갔을 때) | 패널을 띄운 채 메일로 옮겨 간 뒤 패널을 클릭해 `Enter` → 패널이 닫히지 않고 「…이(가) 더 이상 앞에 없어요」와 「원래 앱에 넣기」·「지금 앱에 넣기」가 보인다. 안내의 앱 이름은 위쪽 줄과 같은 이름이다(설치된 앱 목록에 없는 시스템 앱은 번들 ID). 클릭 없이 키만으로 고른다: 처음엔 「원래 앱에 넣기」가 테두리로 골라져 있고, `←` `→`·`Tab` 으로 옮기고 `Enter`·`Space` 로 누른다. `Esc` 는 돌아가기다(뒤 발화가 처리 중이면 전역 취소가 먼저 받아 패널이 취소된다 — D-52 로 결과가 남는다). 「지금 앱에 넣기」 → 메일에 붙는다. 「원래 앱에 넣기」 → 원래 앱이 앞으로 오고 거기에 붙는다(macOS 가 활성화를 거절하면 클립보드에만 남고 알약 알림 — 어느 쪽이었는지 적는다). 프로필 「포커스가 바뀌었을 때」가 「그대로 붙여넣기」면 묻지 않고 지금 앱에 붙는다. **패널 중 다른 입력:** 받아쓰기 하나를 `Tab` 으로 미리보기로 보내고 그 「정리 중」 동안 바로 입력 발화 하나를 더 녹음한다 → 패널에 「뒤에 기다리는 받아쓰기 1개」 줄이 보이고, 뒤 발화는 패널이 열린 동안 붙지 않고, 패널을 닫으면(입력·`Esc`) 그 뒤에 원래 앱에 붙는다(다른 앱으로 갔으면 클립보드에만). 뒤 발화가 아직 「정리 중」이거나 기다리는 동안 패널에서 `Esc` → 패널만 닫히고(기록에 「취소」, D-52) 뒤 발화는 그대로 붙는다. 패널이 열린 동안 `paste_last`·`retry_last` → 아무것도 하지 않고 알약에 「미리보기를 먼저 끝내 주세요」(녹음 단축키는 다시 말하기다 — 「미리보기 (다시 말하기)」). 어느 것도 패널 편집 칸에 들어가면 실패다. **패널을 연 채 다른 앱에서 한글:** 패널을 띄운 채 다른 앱(메일·TextEdit)을 클릭해 한글을 친다 → 그 앱에서 조합이 정상이다. 패널로 돌아와 클릭한 뒤 `E` 로 편집 칸을 열어 한글을 친다 → 첫 글자부터 조합된다. 패널이 열린 채 트레이 「종료」 → 다시 켜 「기록」에 그 발화가 「취소」로 있고 `paste_last` 가 패널의 결과를 붙인다 |
| 미리보기 (기록) | 위 조작 뒤 `talkloft traces show <id> --json` 을 본다. **통과:** `result.output_mode` 가 `preview`, `latency_ms` 는 키를 뗀 뒤 패널이 뜰 때까지(편집 시간과 상관없이 몇 초 안), `preview_ms` 는 패널을 연 뒤 입력·취소까지, `preview_edit_count` 는 바꾼 줄 수다. `final_text` 는 패널에 띄운 정리 결과이고, 고쳤으면 설정 창 「기록」에 「고침」이 붙고 같은 JSON 의 `correction.source` 가 `preview_edit`, `correction.edit_ops` 가 줄마다 조작(`edit`·`revert`·`delete`, 전체 편집은 `edit_all`)이다. 앱 로그에서 받아쓴 문장·고친 문장을 `grep` 해 나오지 않는다 |
| 미리보기 (전역 `cancel` 로 닫기) | [D-59](../adr/d-59-global-cancel-closes-the-preview-panel.md). TextEdit 에서 받아써 패널을 띄운 뒤(다른 받아쓰기는 없이) 메일 같은 다른 앱을 클릭해 패널이 키를 잃게 한다. 그 앱에서 `Tab` 을 한 번 쳐 본다 → 그 앱에 평소처럼 들어간다(가로채지 않는다). 그대로 `Esc`(전역 `cancel`) → **통과:** 패널이 클릭 없이 닫히고 아무것도 붙지 않는다. `talkloft traces show <id> --json` 의 상태가 「취소」(`cancelled`)이고 `final_text` 가 패널의 결과다. `paste_last` 를 누르면 그 결과가 지금 앱에 붙는다. 패널이 닫힌 뒤 다른 앱의 `Esc` 는 다시 그 앱으로 간다. 패널에 키가 있을 때 `Esc` 를 한 번 누르면 패널이 한 번만 닫히고, 패널 뒤에서 기다리던 다음 받아쓰기가 있으면 그것은 취소되지 않고 다음 패널로 뜬다. **키를 가진 패널의 `Esc`:** 다른 받아쓰기 없이 패널을 띄워(다른 앱을 다녀왔으면 패널을 클릭해 키를 돌려준 뒤) `E` 로 편집 칸을 열고 `Esc` → 편집만 취소되고 패널은 그대로다. `⌘E` 전체 편집에서 `Esc` 도 같다. 편집 칸에서 한글을 조합하는 중 `Esc` → 조합만 끝나고 편집 칸·패널은 그대로다. 대상 묻기에서 `Esc` → 돌아가기(패널은 그대로). 어느 것이든 패널이 닫히면 실패다 |
| 미리보기 (다시 정리) | [D-61](../adr/d-61-preview-reclean-and-respeak.md). Slack 에서 받아써 패널을 띄운다. **통과:** 위쪽 줄에 `[1 이름][2 이름]…` 이 설정 「프로필」 순서의 켜진 프로필로 보이고 지금 프로필(메신저)이 강조돼 있다. 줄 하나를 `E` 로 고친 뒤 `3`(문서) → 패널에 「정리 중 · 문서」(모델이 내려가 있으면 「모델을 올리는 중 · 문서」)가 잠깐 보이고, 그동안 `Enter`·`E` 가 먹지 않는다. 끝나면 줄들이 높임말 정리로 바뀌고 「고친 것 1개를 버리고 다시 정리했어요」, 위쪽 줄의 프로필이 문서·강조도 문서로 옮겨 간다. 고른 줄이 새 줄 수보다 뒤였으면 마지막 줄이 골라진다. `Enter` → 그 결과가 Slack 에 붙고 Enter 는 메신저 프로필대로다. `talkloft traces show <id> --json` 의 `profile_id` 는 `messenger`, `final_text` 와 LLM 칸은 마지막 정리의 것, 수정(`correction`)은 없다. 다시 정리 중에 `Esc` → 정리만 멈추고 앞 결과·패널이 그대로다. 정리 체인이 모두 실패하는 프로필 번호 → 앞 결과 그대로에 「다시 정리하지 못했어요」. 앱 로그 `preview recleaned` 에 받아쓴 문장이 없다. **프로필 9개일 때 위쪽 줄:** 프로필을 9개로 늘려 패널을 띄운다 → `[번호 이름]` 칸들이 패널 폭 안에 들어가고(이름이 줄임표로 줄고, 가장 좁으면 번호만), 앞의 「프로필 · 앱 · 제공자」 글과 `ⓘ` 가 밀려 사라지지 않는다 |
| 미리보기 (다시 말하기) | D-61. 패널을 띄워 `↓` 로 2번 줄을 고른다. `Space` 를 짧게 톡 → 아무것도 하지 않는다. `Space` 를 누르고 있으면(0.3초 넘게) 녹음 알약이 뜨고 2번 줄에 「다시 말하는 중」 → 말하고 뗀다 → 「정리 중」 뒤 2번 줄만 새로 말한 내용으로 바뀌고 「다시 말함」 표시. `R` → 처음 원문으로 돌아간다. 녹음 단축키(누르고 있기·두 번 탭 모두)도 같다 — 패널이 열린 동안 거절하지 않는다. 다른 앱(메일)을 클릭해 패널이 키를 잃은 채 녹음 단축키 → 역시 고른 줄의 다시 말하기이고, 그 뒤 패널을 클릭해 `Enter` 하면 「다른 앱으로 갔을 때」 묻기가 그대로 나온다. 다시 말하는 중(녹음·정리 중) `Esc` → 그것만 멈추고 줄·패널은 그대로, 한 번 더 `Esc` 가 패널을 닫는다. 아무 말 없이 다시 말하기 → 「들리지 않았어요」, 줄은 그대로. 편집 칸(`E`·`⌘E`)에서 `Space` 를 길게 누르면 공백이 들어갈 뿐 다시 말하기가 아니다. 입력 뒤 `talkloft traces show <id> --json` 의 `correction.edit_ops` 에 `respeak`, `preview_edit_count` 에 그 줄이 들고, 기록 화면에 발화 행이 하나만 있다. 패널을 닫은 뒤 `retry_last` 는 원래 발화를 다시 처리한다. 앱 로그 `respeak started`·`preview respeak finished` 에 받아쓴 문장이 없다 |
| 미리보기 (STT 되풀이) | D-61 결함 2. 「리액트 훅을 정리하고, 테스트 코드를 추가해 줘」를 말하고 말이 끝난 뒤 `Tab` 을 누른 다음 뗀다(정리를 끈 프로필에서도 한 번). **통과:** 원문·패널에 문장이 한 번만 있다. `talkloft traces show <id> --json` 의 `stt.chunks` 에 짧은 끝 조각이 있으면 그 텍스트가 비어 있고, `stt_params_json.context_echo_chunks` 가 1이다(없으면 0). 같은 문장을 실제로 두 번 또박또박 말하면 두 번 다 남는다 |
| 선택 텍스트 (맥락: 읽기와 입력 위치) | [D-20](../adr/d-20-selection-context.md), [selection-context](design/selection-context.md). TextEdit 에 문단을 쓰고 한 문장을 선택한 채 `record` 로 다섯 단어 넘게 받아쓴다. **통과:** 녹음 알약에 「선택 N자」 표시(마우스를 올리면 「선택 텍스트 N자 포함 — Backspace 로 이번 발화에서 빼요」)가 녹음 시작과 함께 뜬다. 결과는 선택한 문장 **뒤에** 붙고 선택한 문장은 그대로 남는다(덮어쓰면 실패, 규칙 8). 선택한 문장이 마침표로 끝나면 결과는 공백 하나 뒤에 붙는다(「설명합니다. 이 문장을」, [D-62](../adr/d-62-selection-copy-fallback-fixes.md)). 선택이 줄바꿈까지 들어 있으면 공백 없이 다음 줄에 붙는다. 앱 로그 `selection read at recording start` 의 `read` 가 `Read { chars: N, editable: Some(true) }`, `selection kept before the chord` 의 `collapse` 가 `Accessibility` 다. **편집할 수 없는 곳:** Safari 웹 페이지 본문(또는 Slack 의 지난 메시지)을 선택하고 받아쓴다 → 프로필이 「바로 입력」이어도 미리보기 패널이 뜬다. 입력 칸을 클릭한 뒤 `Enter` → 그 칸에 붙는다. **읽지 않는 곳:** 1Password(제외 앱)·로그인 창의 비밀번호 칸·Secure Input 이 켜진 터미널에서 선택한 채 받아쓴다 → 알약에 「선택」 표시가 없고 결과가 평소처럼 들어간다(로그 `read` 가 `Refused(..)` 이거나 줄이 없다). 선택 없이 받아쓰면 예전과 똑같다(표시 없음, 미리보기 강제 없음) |
| 선택 텍스트 (맥락: 복사 키 대체) | 접근성 정보를 주지 않는 앱(VS Code·Discord 같은 Electron 앱)에서 텍스트를 선택한 채 받아쓴다. **통과:** 녹음이 바로 시작되고(알약이 먼저 뜬다) 잠시 뒤 같은 알약에 「선택 N자」가 붙는다. 로그 `selection read by the copy fallback` 의 `applied=true`, `copy fallback read the selection` 의 `restored=true`. 받아쓰기 전에 복사해 둔 것이 그대로 클립보드에 있다(`pbpaste`). 결과는 미리보기로 뜬다(복사 키로 읽었으면 편집 가능 여부를 모른다). **미리보기에서 바로 `Enter`**([D-62](../adr/d-62-selection-copy-fallback-fixes.md)): VS Code 에서 한 줄 안의 낱말 몇 개를 선택해 받아쓰고, 패널이 뜨면 아무 데도 클릭하지 않고 `Enter` → 선택한 글자가 그대로 남고 결과는 그 바로 뒤에 붙는다(선택이 결과로 바뀌면 실패). 로그 `selection kept before the chord` 의 `collapse` 가 `ArrowKey`. **패널이 내려간 뒤에 키**([D-63](../adr/d-63-keys-after-the-preview-panel-leaves-the-screen.md)): 같은 것을 열 번 이상 되풀이한다 → 매번 결과가 들어가고, 로그 `preview panel off screen before the keys` 가 `selection kept before the chord` 보다 먼저 남는다(`waited_ms` 를 적어 둔다). `keys held: the preview panel did not leave the screen in time` 줄이 나온 회차는 키가 나가지 않고 「붙여넣지 못해 클립보드에만 남겼어요」 알림, 기록 `clipboard_only` 여야 한다(`inserted` 면 실패). 이 경로에서는 선택 뒤에 공백을 넣지 않는다(결과가 선택에 붙어도 통과). **다른 앱:** 패널을 띄운 채 다른 앱의 입력 칸을 클릭해 넣으면 화살표를 보내지 않는다(`selection kept before the chord` 줄이 없다). **늦은 복사:** 부하가 큰 상태에서 로그 `watching for a late copy` 가 보이면, 그 뒤 `a late copy landed` 의 `restored=true` 와 `pbpaste` 가 원래 클립보드인지 본다. **볼 것:** ① 녹음 키를 누른 채(`right_option` 같은 수정 키) 보낸 Cmd+C 가 Cmd+Option+C 로 가 앱이 다른 일을 하지 않는지 ② **VS Code 빈 선택**(D-62): **선택 없이** VS Code(Cursor 도 있으면 함께)에서 받아쓴다 → 알약에 「선택」 표시가 없고 미리보기가 강제되지 않는다. 로그 `copy fallback read the selection` 의 `empty_selection=true`·`restored=true`, `selection read by the copy fallback` 에 `chars` 가 없다. `pbpaste` 는 받아쓰기 전의 클립보드다. 줄을 선택했을 때는 `empty_selection=false` 로 지금처럼 맥락이 된다 ③ Finder 에서 파일을 고른 채 받아쓰면 「선택」 표시가 없어야 한다(글자가 아닌 요소). 프로필 `context.selection_fallback_copy: false` 면 복사 키를 보내지 않는다 |
| 선택 텍스트 (맥락: `Backspace` 와 알림) | 선택한 채 녹음하는 중에 `Backspace` → 알약의 「선택」 표시가 사라지고 결과가 맥락 없이 정리된다(입력 위치도 보통 받아쓰기: 선택이 남아 있으면 바꾼다). 대상 앱에 `Backspace` 가 들어가면(글자가 지워지면) 실패다. 녹음이 끝난 뒤(「정리 중」)·받아쓰지 않을 때·미리보기 패널을 띄운 채(패널의 `Delete`·`Backspace` 는 줄 지우기)에는 `Backspace` 를 가로채지 않는다. 선택 없이 녹음하는 중의 `Backspace` 도 가로채지 않는다. **처음 알림:** 기록을 비운 데이터 폴더에서 체인 맨 앞이 API 제공자인 프로필(메신저: `anthropic-fast`)로 처음 선택한 채 녹음 → 녹음 줄이 「듣고 있어요」 대신 「선택 텍스트를 정리할 때 anthropic-fast에 보내요 · Backspace 로 빼기」로 보이다가 받아쓴 글자로 바뀐다. 다음 녹음부터는 이 알림이 없다. 로컬 제공자만 쓰는 프로필은 알림이 없다 |
| 선택 텍스트 (맥락: 기록) | 위 받아쓰기 뒤 `talkloft traces show <id>` 에 「선택 텍스트 (accessibility, 편집 가능 true, N자): …」 줄, `--json` 의 `mode` 가 `dictate_with_context`, `selection.source`·`len`·`hash`·`editable`, `stt.params.context_terms` 가 선택 텍스트의 영어 단어·이름 수다. 선택 텍스트를 베껴 걸린 응답이면 `llm.guard` 의 그 칸에 `failure: copied_selection` 과 `copied_chars` 가 있다(선택 구절이 결과에 있으면 먼저 걸린 항목이 다른 것이어도 `copied_chars` 를 싣고, 구절이 없는 칸에는 `copied_chars` 가 없다). `history.store_context: false` 로 바꾼 뒤 받아쓰면 `selection.text` 가 `null` 이고 `len`·`hash` 만 있다. `talkloft replay <id>` → 저장된 발화는 결과 줄에 「선택 텍스트 맥락 포함」, 저장하지 않은 발화는 「선택 텍스트를 저장하지 않아 맥락 없이」. `Backspace` 로 뺀 발화는 `mode` 가 `dictate` 다. 앱 로그에서 선택한 문장을 `grep` 해 나오지 않는다 |
| LLM 준비 운전 | [D-54](../adr/d-54-llm-warm-up-at-recording-start.md)·[D-60](../adr/d-60-cleanup-waits-for-the-warm-up.md). 체인 맨 앞이 `local`(LM Studio)인 프로필로 확인한다. 앱을 `TALKLOFT_LOG=talkloft_runtime=debug,info` 로 띄우고 `lms unload --all` 로 모델을 내린 뒤 TextEdit 에서 3초쯤 짧게 말하고 뗀다. **통과:** 알약이 「정리 중」 대신 「모델을 올리는 중」과 `local` 을 보이다가, 모델이 올라간 뒤 「정리 중」으로 바뀌고 정리된 텍스트가 입력된다(원문이 아니다). `talkloft traces show <id> --json` 의 정리 칸이 `local`(`llm_attempts_json` 이 `local:ok` 하나)이다. 앱 로그에 `llm warm-up finished`(걸린 시간)와 `llm waited for warm-up`(`waited_ms`)이 있고, 그 두 줄과 `llm waits for warm-up` 에 받아쓴 문장이 없다. 모델이 올라간 채로 한 번 더 받아쓰면 그 발화에는 `llm waits for warm-up`·`llm waited for warm-up` 이 없다(실제로 기다린 발화에만 찍힌다). **취소:** 다시 모델을 내리고 받아쓴 뒤 「모델을 올리는 중」일 때 `Esc` → 아무것도 입력되지 않고 기록에 「취소」, 로그에 `llm warm-up aborted by cancel` 이 있다. 체인 맨 앞이 `anthropic-fast` 인 프로필은 「모델을 올리는 중」이 뜨지 않는다 |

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
