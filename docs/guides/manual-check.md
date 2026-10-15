# 데스크톱 앱 수동 확인 절차

- 대상: 데스크톱 앱(`talkloft-app`)을 직접 빌드해 띄우고 받아쓰기를 확인하는 사람
- 관련: [구현 안내](implementation-guide.md) 「수동 확인 목록 (작업 8)」, [배포](design/distribution.md) 「지금: 권한이 풀리지 않게 하기」, [첫 실행 안내](design/onboarding.md)

무엇을 확인하는지는 구현 안내 「수동 확인 목록 (작업 8)」 표가 원본이다. 이 문서는 앱을 빌드해 띄우는 방법과, 그 목록의 항목을 실제로 해 보는 방법을 적는다. 사람의 화면·클립보드·키보드를 건드리므로 사람이 돌린다. 앱 없이 붙여넣기·단축키만 먼저 보려면 구현 안내 같은 절 끝의 `talkloft-platform` 명령을 쓴다.

## 준비 (macOS)

### 1. 코드 서명 인증서 (한 번)

macOS는 접근성·마이크 권한을 서명 정보에 묶어 기억한다. 고정 인증서로 서명해야 다시 빌드해도 권한이 유지된다.

1. 키체인 접근 → 메뉴 「키체인 접근 → 인증서 지원 → 인증서 생성…」
2. 이름 `talkloft local signing`, 신원 유형 「자체 서명 루트」, 인증서 유형 「코드 서명」
3. 확인: `security find-identity -p codesigning`

인증서 없이 빌드하면 스크립트가 임시 서명(`-`)으로 빌드하고 경고만 낸다. 임시 서명은 빌드마다 서명 정보가 바뀌므로 **다시 빌드할 때마다 접근성 권한을 새로 줘야 할 수 있다.** 그때는 시스템 설정 → 개인정보 보호 및 보안 → 손쉬운 사용에서 옛 Talkloft 항목을 지우고 다시 켠다. 대안은 Xcode에 Apple ID를 넣고 받는 무료 「Apple Development」 인증서다.

### 2. 음성 구간(VAD) 모델

기본 설정(`vad.backend: silero`)은 Silero VAD 모델 파일 `silero_vad_v4.onnx`가 있어야 녹음을 연다. 이 파일은 아직 저장소와 앱 번들에 들어 있지 않다(파일 정보와 찾는 순서는 [모델 관리](design/models.md) 「카탈로그」). 둘 중 하나를 한다.

- **Earshot으로 돌린다.** 한 번 실행한 뒤 생기는 설정 파일 `~/Library/Application Support/talkloft/config.yaml`에서 `vad.backend`를 `earshot`으로 바꿔 저장한다. 앱이 2초 안에 다시 읽는다. 모델 파일이 필요 없다.
- **Silero 모델 파일을 준다.** Handy 저장소의 `src-tauri/resources/models/silero_vad_v4.onnx`(가져온 커밋은 [저장소와 크레이트 구조](design/workspace.md) 「가져온 코드 관리」)를 받아 sha256을 모델 관리 문서의 값과 맞춰 본 뒤, **터미널에서** `TALKLOFT_SILERO_MODEL=<파일 경로>`를 주고 앱 실행 파일을 직접 띄운다(아래 4). Finder나 `open`으로 연 앱은 셸 환경 변수를 받지 않는다.

둘 다 하지 않으면 트레이 맨 위에 「할 일」로 음성 구간 모델이 없다는 항목이 보이고, 녹음 단축키를 누르면 녹음 알약에 「녹음할 수 없어요: …」가 6초 보인다. 이것도 확인 항목이다.

### 3. 빌드와 서명

저장소 루트에서:

```bash
pnpm install
TALKLOFT_SIGNING_IDENTITY="talkloft local signing" scripts/macos-dev-build.sh
```

결과는 `target/debug/bundle/macos/Talkloft.app`이고, CLI는 번들 안 `Contents/MacOS/talkloft`에 들어 있다. 다시 빌드한 뒤 접근성 권한이 그대로 유지되는지도 확인한다(구현 안내 「구현 중 확인할 것」).

### 4. 실행

```bash
open target/debug/bundle/macos/Talkloft.app
# Silero 모델 파일을 줄 때
TALKLOFT_SILERO_MODEL=/경로/silero_vad_v4.onnx target/debug/bundle/macos/Talkloft.app/Contents/MacOS/talkloft-app
```

### 5. STT 모델

첫 실행 안내 4단계의 「받기」로 받는다(기본 설정은 whisper-large-v3-turbo `Q8_0`, 약 886 MB). CLI로 받아도 같은 자리에 들어간다.

```bash
target/debug/bundle/macos/Talkloft.app/Contents/MacOS/talkloft models download whisper-large-v3-turbo
```

### 자리

| 무엇 | macOS | Windows |
| --- | --- | --- |
| 설정 폴더 (`config.yaml`·`profiles.yaml`·`dictionary.yaml`) | `~/Library/Application Support/talkloft/` | `%APPDATA%\talkloft\` |
| 데이터 폴더 (모델, 기록 DB, `onboarding.json`) | `~/Library/Application Support/talkloft/data/` | `%LOCALAPPDATA%\talkloft\` |
| 앱 로그 | 데이터 폴더의 `logs/app-YYYYMMDD.log` | 같음 |

첫 실행을 처음부터 다시 보려면 앱을 끄고 데이터 폴더의 `onboarding.json`을 지운다. 설정 파일까지 지우면 다음 실행에서 기본 파일을 새로 만들고 전체 안내로 시작한다(설정 파일이 남아 있으면 빠진 항목만 묻는다, [첫 실행 안내](design/onboarding.md) 「준비 상태와 다시 실행」).

## 확인 방법

| 항목 | 해 보는 방법과 기대 |
| --- | --- |
| 첫 실행 | 설정 창이 안내 1단계로 열리고 트레이 아이콘이 생긴다. 트레이 맨 위가 「할 일 N개」이고, 누르면 첫 할 일의 안내 단계로 간다 |
| 권한 | 2단계에서 마이크 「권한 요청」 → 시스템 창. 접근성 「설정 열기」 → 켜면 1초 안에 상태가 「켜짐」이 되고, 단축키가 재시작 없이 등록돼 트레이 할 일이 줄어든다. 안 되면 「다시 시도」·「앱 다시 시작」을 눌러 보고 결과를 적는다 |
| 마이크·모델 | 3단계에서 말하면 음량 막대가 움직인다. 4단계에서 진행률이 보이고, 받는 중에도 다음 단계로 넘어갈 수 있다. 끝나면 트레이가 「준비됨」이 된다 |
| 단축키 연습 | 5단계 입력 칸에서 `right_option`을 누른 채 말하고 뗀다 → 칸에 입력되고 「키를 뗀 뒤 입력까지 N ms」가 보인다. 짧게 탭하면 핸즈프리 녹음이 시작되고 다시 탭하면 끝난다 |
| 녹음 알약 | 녹음 중 텍스트 커서 아래(못 읽으면 화면 아래 가운데)에 프로필 이름·음량·경과 시간이 보이고, 떼면 「정리 중…」, 끝나면 사라진다. **알약이 떠 있는 동안에도 TextEdit 등에 계속 타이핑되고 메뉴 막대의 앱 이름이 바뀌지 않아야 한다**(포커스를 빼앗지 않음) |
| 녹음 알약 (캐럿 위치) | 입력 칸에 커서를 두고 녹음한다. **통과:** 알약의 위 변이 커서 줄 바로 아래 약 8pt 에 붙고 가로 가운데가 커서에 맞는다(화면 왼쪽·오른쪽 끝에서는 화면 안으로 밀린다). 텍스트를 선택한 채 녹음하면 선택 범위 바로 아래다. 떼고 「정리 중…」이 되어도 알약이 그 자리에 있고, 내내 커서가 원래 앱에서 깜박이고 메뉴 막대 앱 이름이 바뀌지 않는다. 앱별로 본다 — TextEdit·메모·터미널은 커서 아래, VS Code·Slack 같은 Electron 앱은 접근성 정보를 내주지 않을 수 있어 화면 아래 가운데(대체 위치)가 나와도 통과로 적는다. **화면 아래쪽 줄:** 창을 화면 맨 아래로 내려 마지막 줄에서 녹음 → 알약이 커서 줄 **위** 약 8pt 에 뜬다. **두 번째 모니터:** 배율이 다른 모니터(Retina + 일반)의 입력 칸에서 녹음 → 그 모니터의 커서 아래에 뜨고 크기가 다른 모니터와 같아 보인다. **권한 없음:** 시스템 설정에서 접근성을 끄고 녹음 → 화면 아래 가운데. 어느 경우든 알약이 뜨기까지 눈에 띄게(0.2초 넘게) 늦으면 적는다. 두 입력 칸에서 번갈아 녹음할 때 알약이 지난 녹음 자리에서 잠깐 보였다가 옮겨지면 적는다. 캐럿을 못 읽는 앱에서, 배율이 다른 모니터로 마우스를 옮긴 채 녹음해 알약이 그 모니터 아래 가운데에 뜨는지 본다 |
| 녹음 알약 (전체 화면) | 터미널·IDE를 전체 화면으로 띄운 채 녹음한다. 알약이 그 위에 보이는지 적는다. 받아쓰기 자체는 보이지 않아도 된다 |
| 대상 앱 | 구현 안내 표의 앱마다 그 앱 입력 칸에서 받아쓴다. 알약 이름이 기대한 프로필인지(터미널 + Claude Code 창은 「AI 코딩 도구」, Slack·카카오톡·Discord는 「메신저」, 메일은 「문서」), 붙여넣은 뒤 원래 클립보드가 돌아오는지, Enter를 누르지 않는지 본다 |
| 포커스 바뀜·클립보드·취소 | 녹음 중 다른 앱으로 옮겨 가면 붙여넣지 않고 클립보드에만 남고, 알약에 다른 앱으로 옮겨 갔다는 알림이 보인다. Maccy 같은 클립보드 관리자 기록에 받아쓴 텍스트가 없다. 녹음 중·처리 중 `Esc` → 아무것도 입력되지 않고 기록에 「취소」 |
| 기록·`fix_last`·`paste_last` | 트레이 「기록」 → 목록, 누르면 편집 창, 저장하면 「고침」 표시. `config.yaml`의 `hotkeys`에 `fix_last: ctrl+alt+f`, `paste_last: ctrl+alt+v`를 넣고 저장(2초 안에 다시 읽음) → `fix_last`로 마지막 결과의 편집 창이 열리고, `paste_last`로 고친 결과가 지금 앱에 붙는다 |
| 로그 | 앱 로그에서 방금 말한 문장과 창 제목을 `grep`해 나오지 않는지 본다 |
| 설정 오류 | `config.yaml`을 일부러 틀리게 저장 → 설정 창 「다시 읽기」에 파일·줄·키 경로가 보이고, 이전 설정으로 계속 받아써진다 |

## Windows

같은 목록을 반복한다. 서명 스크립트는 없다.

```bash
pnpm install
pnpm --dir apps/desktop/ui tauri build --debug --bundles nsis   # 설치 파일
pnpm --dir apps/desktop/ui tauri dev                            # 또는 개발 서버와 함께 바로 실행
```

- 기본 녹음 단축키는 `right_alt`다. 한국어 키보드에서 오른쪽 Alt가 한/영 키로 들어올 수 있으니 구현 안내 「구현 중 확인할 것」의 해당 줄을 먼저 본다.
- Silero 모델 파일을 줄 때는 앱을 띄우는 셸에서 `$env:TALKLOFT_SILERO_MODEL = "<파일 경로>"`(PowerShell)를 준다.
- **녹음 알약 포커스:** 메모장에 타이핑하는 중 녹음 단축키를 눌러 알약이 떠도 메모장의 텍스트 커서가 그대로 깜박이고 제목 표시줄이 활성 색으로 남아야 한다. 받아쓰기 결과가 메모장에 붙고 기록 상태가 「입력함」(`inserted`)이어야 한다. 알약이 포커스를 가져가면 모든 받아쓰기가 「클립보드에만」이 된다. 처리가 끝나면 알약이 사라져야 한다(안 사라지면 숨기는 경로의 문제다, [텍스트 입력](design/text-insertion.md) 「포커스 앱 감지」).
- **녹음 알약 위치:** 메모장·워드패드에서 녹음하면 알약의 위 변이 텍스트 커서 줄 바로 아래(100% 배율에서 약 8px, 150% 에서 약 12px)에 붙고 가로 가운데가 커서에 맞아야 한다. 창을 화면 맨 아래로 내려 마지막 줄에서 녹음하면 커서 줄 위에 뜬다. 배율이 다른 보조 모니터(예: 150%)의 메모장에서도 그 모니터의 커서 아래에 뜨고 알약 크기가 주 모니터와 같아 보여야 한다. Chrome·VS Code·Windows 터미널은 시스템 캐럿을 쓰지 않을 수 있어 화면 아래 가운데(대체 위치)가 나와도 통과로 적는다. 위 「녹음 알약 포커스」도 같은 녹음에서 함께 본다.
- 관리자 권한으로 띄운 앱(터미널 등)에는 붙여넣기가 막혀 클립보드에만 남고 알림이 뜨는지 본다.
- **진단 정보의 OS 버전:** `talkloft diagnostics export --output diag.zip` 으로 만든 zip 의 `system.txt` 에 `os_version: Microsoft Windows [Version …]`(예: `[Version 10.0.26100.1234]`) 줄이 있어야 한다. `os_version: unknown` 이면 `cmd /C ver` 를 읽지 못한 것이다.

## 결과 남기기

통과하지 못한 항목은 무엇을 했고 무엇이 보였는지(알약 알림 문구, 기록 화면의 상태, 트레이 할 일)를 적어 넘긴다. 앱 로그에는 받아쓴 내용이 없으므로 함께 넘겨도 된다. 붙여넣기 영수증이 오지 않는 앱은 그 프로필의 `output.restore`를 `fixed_delay`로 바꿔 다시 본다([텍스트 입력](design/text-insertion.md) 「붙여넣기」).
