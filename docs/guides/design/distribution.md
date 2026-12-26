# 배포: 서명, 설치 파일, 업데이트 (D-25)

- 상태: 확정. macOS(Apple Silicon)는 서명·공증한 `.dmg` 와 자동 업데이트로 GitHub Releases 에 공개 배포한다. Windows 배포는 아직 없다([D-40](../../adr/d-40-defer-windows-support.md)).
- 관련 결정: [D-25](../../adr/d-25-distribution.md), [D-32](../../adr/d-32-dev-build-silero.md), [D-21 크레이트 구조](workspace.md), [D-22 모델 관리](models.md), [D-23 첫 실행](onboarding.md)
- 참고: Handy `tauri.conf.json`, `Entitlements.plist`, `.github/workflows/release.yml` (main, 2026-10-08)

빌드는 두 가지다. 개발 빌드는 내 컴퓨터에서 만든 인증서로 서명해 macOS 권한이 빌드마다 풀리지 않게만 한다. 공개 배포는 Developer ID 서명·공증을 하고 자동 업데이트를 낸다. 출시 빌드 과정은 비밀값이 없으면 서명 단계만 건너뛴다.

| 항목 | 개발 빌드 | 공개 배포 |
| --- | --- | --- |
| macOS 서명 | 내 컴퓨터에서 만든 고정 인증서로 서명 (무료) | Developer ID 인증서 + 공증 (Apple Developer Program 연 $99) |
| Windows 서명 | 없음 | Azure Trusted Signing (Handy와 같음) 또는 코드 서명 인증서 |
| 설치 파일 | 직접 빌드한 `.app` | macOS `.dmg`, Windows NSIS 설치 프로그램 |
| 업데이트 | 직접 빌드(업데이트를 받지도 설치하지도 않는다) | GitHub Releases + Tauri 업데이터 |

## 개발 빌드: 권한이 풀리지 않게 하기

macOS는 마이크·접근성 권한을 앱의 서명 정보에 묶어 기억한다. 서명하지 않거나 임시 서명(`-`, Handy 기본값)으로 빌드하면 빌드마다 서명 정보가 바뀌어, 다시 빌드할 때마다 접근성 권한을 새로 줘야 할 수 있다. 단축키와 붙여넣기가 접근성에 달려 있어 개발이 매번 막힌다.

- 키체인 접근의 "인증서 지원"으로 코드 서명용 자체 서명 인증서(예: `talkloft local signing`)를 한 번 만들고, 개발 빌드를 항상 이 인증서로 서명한다. Apple ID나 비용이 필요 없다.
- 대안: Xcode에 Apple ID를 넣으면 무료로 받는 "Apple Development" 인증서. 둘 다 서명 정보가 빌드마다 같다.
- 빌드 스크립트는 환경 변수 `TALKLOFT_SIGNING_IDENTITY`가 있으면 그 인증서로, 없으면 임시 서명으로 빌드하고 "접근성 권한이 다시 필요할 수 있음"을 출력한다.
- 앱(`talkloft-app`)과 CLI(`talkloft`)를 같은 인증서로 서명한다. 키체인 항목 접근 허락(D-21)도 같은 서명끼리면 줄어들 가능성이 높다.
- 개발 빌드는 `scripts/macos-dev-build.sh` 로 만든다. 번들 식별자는 `dev.talkloft.desktop`, CLI 서명 식별자는 `dev.talkloft.cli` 로 고정한다. 바꾸면 이미 준 접근성 권한과 키체인 허락이 풀린다(D-32). 스크립트는 CLI 를 번들 안 `Contents/MacOS/talkloft` 에 넣는다.
- 앱 `Info.plist` 에는 마이크 사용 문구(`NSMicrophoneUsageDescription`)가 있어야 한다. 없으면 macOS 는 요청 창을 띄우지 않고 마이크를 조용히 막는다. 소스는 `apps/desktop/src-tauri/Info.plist` 이고 Tauri 번들러가 합친다. 개발 빌드 스크립트는 번들에 이 문구가 없으면 실패한다. 공개 배포 빌드도 같은 파일을 쓴다.

Windows는 개발 중 서명이 필요 없다.

## 공개 배포: macOS

- 대상: Apple Silicon만(D-01). 최소 macOS 버전은 **13.4** 다. 가장 높은 요구가 Silero VAD 를 돌리는 ONNX Runtime 정적 라이브러리(`ort` 가 받는 `libonnxruntime.a`, 오브젝트가 모두 `minos 13.4`)이고, Tauri·transcribe.cpp(ggml Metal 은 새 기능을 `@available` 로 가린다)·앱 코드는 그보다 낮다. 근거는 [판단 기록](../../superpowers/reports/2026-11-26-macos-signing.md) 「최소 macOS 버전」. 값의 원본은 출시 전용 설정 `apps/desktop/src-tauri/tauri.release.conf.json` 의 `bundle.macOS.minimumSystemVersion` 하나다. 출시 스크립트가 이 값으로 `LSMinimumSystemVersion` 을 넣고, 같은 값을 `MACOSX_DEPLOYMENT_TARGET` 으로 줘 Rust·C·C++(cmake) 코드를 모두 그 버전 대상으로 컴파일한다. 주지 않으면 transcribe.cpp 는 빌드한 컴퓨터의 macOS(예: 27.0) 대상으로 컴파일되는데 실행 파일에는 rustc 기본값 11.0 이 적혀, 낮은 macOS 에서 열린 뒤 깨질 수 있다. 의존성(ONNX Runtime 등)을 올리면 이 값을 다시 본다.
- Developer ID Application 인증서로 서명하고, hardened runtime을 켠다.
- Entitlements: `com.apple.security.device.audio-input`(마이크). hardened runtime에서는 이것이 없으면 녹음이 무음이 된다. 접근성은 entitlement가 아니라 사용자 허락이다.
- 앱 번들 안의 모든 실행 파일을 서명한다: `talkloft-app`, `talkloft`(CLI), 엔진 워커로 다시 띄우는 실행 파일(같은 파일이라 추가 없음).
- 공증: `notarytool`에 App Store Connect API 키로 제출하고, 통과하면 `stapler`로 결과를 붙인다.
- 형식: `.dmg` 안에 `.app`. CLI는 `Talkloft.app/Contents/MacOS/talkloft`에 넣고, 링크를 거는 설정 창의 "CLI 설치"(D-21)는 아직 구현하지 않았다.
- 출시 빌드는 `scripts/macos-release-build.sh` 로 만든다. 순서: CLI 릴리스 빌드 → 번들(`pnpm --dir apps/desktop/ui bundle --bundles app --config …/tauri.release.conf.json`, Tauri 번들러의 서명·공증은 끈다) → CLI 를 번들에 넣기 → CLI(`--identifier dev.talkloft.cli`) 다음 번들 서명(`--options runtime`, `--entitlements apps/desktop/src-tauri/Entitlements.plist`, `--timestamp`) → 검사(`codesign --verify --deep --strict`, 두 실행 파일의 runtime 플래그와 audio-input) → 앱 zip 공증·`stapler` → `hdiutil` 로 `.dmg`(앱과 `/Applications` 링크) → `.dmg` 서명·공증·`stapler` → `spctl` 확인 → `.sha256`. 앱에도 공증 결과를 붙이므로 `.dmg` 에서 꺼낸 앱을 네트워크 없이 처음 열어도 Gatekeeper 가 통과시킨다. Tauri 의 dmg 번들은 Finder 를 AppleScript 로 움직이므로 쓰지 않는다.
- 스크립트는 `TALKLOFT_RELEASE_STEP` 으로 두 단계로 나눠 돌 수 있다: `build` 는 서명 값을 읽지 않고 번들(CLI 포함)까지, `package` 는 그 번들의 서명부터 `.sha256` 까지. 기본 `all` 은 둘을 이어 돌아 로컬에서 한 번에 끝낸다. 출시 워크플로는 나눠 불러, 비밀값·잠금이 풀린 키체인·API 키 파일이 빌드(의존성의 `build.rs`, `tauri build`) 동안 없게 한다.
- 번들 식별자(`dev.talkloft.desktop`)와 CLI 서명 식별자(`dev.talkloft.cli`)는 개발 빌드와 같다(D-32). 인증서가 달라 개발 빌드에서 준 접근성·마이크 권한은 출시 빌드로 이어지지 않는다.
- CLI 에도 audio-input entitlement 를 준다. hardened runtime 에서는 entitlement 가 없는 실행 파일이 마이크를 열면 무음이 되는데, CLI 도 녹음을 열 수 있다.

## 공개 배포: Windows

- 대상: x64. ARM64는 수요가 생기면 추가한다.
- NSIS 설치 프로그램, 사용자별 설치(관리자 권한 불필요). CLI `talkloft.exe`를 앱 옆에 두고 사용자 PATH에 더한다.
- GPU: Vulkan 백엔드 DLL을 함께 넣는다(Handy 방식). 설치 파일 안의 모든 실행 파일과 DLL을 서명한다.
- 서명: Azure Trusted Signing(월 사용료 방식)을 우선 검토한다. 서명 전까지는 SmartScreen 경고가 뜨고, 배포 안내에 "추가 정보 → 실행"을 적는다.

## 자동 업데이트

- Tauri 업데이터 플러그인을 쓴다. 확인 주소는 GitHub Releases의 `latest/download/latest.json`.
- 업데이트 파일은 업데이터 전용 키(minisign)로 서명하고, 앱에는 공개키를 넣는다. 비밀키는 GitHub 저장소 비밀값과 오프라인 백업 두 곳에 둔다. 비밀키를 잃으면 기존 사용자에게 업데이트를 보낼 수 없다.
- 확인 정책: "앱은 사용자가 시킨 일에만 네트워크를 쓴다"(구현 안내 규칙 11)에 맞춰, 첫 실행 안내(D-23)에서 "업데이트 자동 확인"을 묻는다. 켜면 하루 한 번 `latest.json`을 받고, 새 판이 있으면 업데이트 파일까지 받아 둔다. 끄면 설정 창의 "업데이트 확인"으로만 확인한다. 안내 단계와 「정보」의 설명은 「켜면 하루 한 번 확인해 새 판을 받아 두고, 끄면 누를 때만 확인한다」 한 문장이고, 어디에 무엇을 요청하는지와 GitHub에 IP가 보인다는 것은 사용자 매뉴얼 「데이터 처리 위치」(`docs/manual/*/data-and-privacy.md`)이 말한다.
- 설치: 백그라운드로 받아 두고, 다음 재시작 때 적용한다. 녹음·처리·미리보기 중에는 재시작을 묻지 않는다.
- 모델 카탈로그는 앱 업데이트로만 바뀐다(D-22). 새 모델이 추가돼도 사용자가 고르기 전에는 받지 않는다.
- 구현:
  - 플러그인 설정은 `apps/desktop/src-tauri/tauri.conf.json` 의 `plugins.updater` 다: 공개키(`pubkey`, 비밀키는 저장소 밖 `talkloft-updater.key`), 확인 주소 `https://github.com/jang2162/talkloft/releases/latest/download/latest.json`, `requireSignedVersion: true`(서명의 신뢰 주석에 든 판이 `latest.json` 이 알린 판과 다르면 받지 않는다 — 옛 판 파일에 새 판 번호를 붙여 되돌리는 것을 막는다). 공개키가 빈 빌드는 확인을 요청하지 않고 「업데이트 확인」이 까닭을 보인다. 플러그인은 Rust 쪽 API 만 쓰고(capability 권한 없음) 기본 기능을 끈다 — 기본 기능 `rustls-tls` 는 첫 확인 때 ring 을 프로세스 기본 TLS 제공자로 깔아 앱의 다른 요청(LLM·동기화·릴레이)까지 바꾸고, `system-proxy` 도 같은 reqwest 를 쓰는 모든 요청에 퍼진다.
  - 설정 키는 기존 기기 설정 `updates.auto_check`(기본 `false`, 동기화하지 않음)다. 첫 실행 안내 9단계 「업데이트」와 설정 창 「정보」의 「업데이트 자동 확인」이 쓰기 경로(`SetAutoUpdateCheck`)로 쓴다. 켜면 `true` 를 쓰고 끄면 키를 지운다. 답하기 전과 이미 쓰던 사용자는 꺼짐이다(빠진 항목만 묻는 안내에는 이 단계가 없다).
  - 하루 한 번은 데이터 폴더의 상태 파일 `updater.json`(`last_attempt_ms`·`last_success_ms`, 설치 실패 `install_failure`)으로 센다. 설정이 아니라 앱 상태라 설정 DB에 쓰지 않는다. 1분마다 설정과 이 파일만 보고(네트워크 없음), 켜져 있고 마지막 시도에서 24시간이 지났거나 시계가 뒤로 갔을 때만 요청한다. 실패해도 하루를 기다린다.
  - 새 판이 있으면 바로 받고(자동 확인을 켰으면 자동으로), 받은 바이트의 서명을 공개키로 확인해 메모리에 들고 있다가 앱이 끝날 때(`RunEvent::Exit`: 트레이 「종료」, 「지금 다시 시작」) 설치한다(설치 직전 한 번 더 확인). 실행 중에 번들을 바꾸지 않는 까닭은 엔진 워커를 같은 실행 파일로 다시 띄우기 때문이다. 출시 프로필로 빌드해 앱 번들(`*.app/Contents/MacOS/`)에서 돈 실행만 받는다 — 개발 실행에서 설치하면 빌드 폴더를 번들로 바꿔 버리고, 개발 번들(`scripts/macos-dev-build.sh`)이 공개 판으로 바뀌면 서명이 달라져 권한이 풀린다. 디버그 빌드는 확인도 하지 않는다. 번들이 읽기 전용 자리(열어 둔 DMG, 격리된 채 연 「다운로드」)에 있으면 받기 전에 「응용 프로그램」으로 옮기라고 알린다. 끝날 때 설치에 실패하면 까닭을 `updater.json` 에 남겨 다음 실행의 「정보」가 보인다. 확인 요청에는 전체 시간 제한(120초)을, 확인과 받기에는 「진행 없음」 제한(60초 동안 한 바이트도 없으면 끊음)을 건다. 받기 전체에는 제한이 없다. 플러그인은 확인의 시간 제한을 받기에 넘기지 않아, 「진행 없음」 제한이 없으면 멈춘 받기가 확인 잠금을 쥔 채 끝나지 않는다.
  - 「정보」 화면이 지금 판·마지막 확인·상태·「업데이트 확인」·「업데이트 자동 확인」을 보이고, 받아 둔 판이 있으면 홈에 알림을, 「정보」에 「지금 다시 시작」을 보인다. 녹음·처리 중이거나 미리보기 패널·플레이그라운드 녹음이 열려 있으면 「지금 다시 시작」을 보이지 않고(명령도 거절한다) 끝나면 보인다. 재시작은 창의 닫기 확인을 거치지 않으므로 단추를 「정보」에만 둔다 — 플레이그라운드의 저장하지 않은 실험 값은 그 화면을 떠날 때 이미 묻는다. 서명이 맞지 않으면 설치하지 않고 「서명이 맞지 않아 설치하지 않았다」를 보인다. 게시된 최신 Release 에 `latest.json` 이 없으면(404) 「자동 업데이트 정보가 없다」를 보인다.

### 업데이트 채널

사람이 볼 버전은 따로 만든 시험용 앱이 아니라 쓰는 앱에서 받는다. macOS 는 마이크와 접근성 권한을 서명한 앱의 신원(팀과 식별자)에 묶으므로, 식별자가 다르거나 임시 서명한 앱은 만들 때마다 권한을 다시 줘야 한다. 규칙의 원본은 지침의 `github-release/macos/tauri` 「시험 버전과 업데이트 채널」이다.

| 채널 | 보는 주소 | 받는 것 |
| --- | --- | --- |
| 정식(`stable`, 기본) | `tauri.conf.json` 의 `releases/latest/download/latest.json`. GitHub 는 prerelease 를 건너뛴다 | 정식 버전만 |
| 시험(`preview`) | GitHub API 의 릴리스 목록에서 가장 높은 버전의 `latest.json`. 초안, 버전이 아닌 태그, `latest.json` 이 없는 릴리스는 건너뛴다 | 시험 버전과 정식 버전 가운데 높은 것. 시험 버전이 정식으로 나오면 저절로 옮겨 간다 |

- 설정은 기기 설정 `updates.channel` 이고 화면은 「정보」의 「업데이트 자동 확인」 바로 아래 한 줄이다. 동기화하지 않는다.
- 주소를 고른 뒤의 판 비교, 받기, 서명 확인, `requireSignedVersion`, 설치는 두 채널이 같다.
- 채널은 확인 직전에 읽는다. 바꾸면 앞 채널에서 찾거나 받아 둔 것을 버린다. 이 앱은 끝날 때 설치하므로, 버리지 않으면 정식으로 바꾼 뒤에 시험 버전이 설치된다. 확인하는 중에 바꾸면 그 답을 버리고 새 채널로 다시 한다. 자동 확인을 켰으면 하루를 기다리지 않고 바로 한 번 확인하고, 껐으면 아무 요청도 하지 않는다(구현 안내 규칙 11).
- 정식으로 되돌려도 판을 내리지 않는다. 낮은 판은 새 판이 바꾼 자료를 열지 못할 수 있다. 바로 돌아가야 하면 정식 버전의 `.dmg` 로 덮어 설치하고, 자료의 판이 올랐으면 아래 「버전과 호환」의 백업을 되살린다.
- 릴리스 목록은 로그인하지 않으면 IP 마다 시간당 60번이다. 넘으면 그 확인만 실패하고 까닭을 보인다(`rate_limited`).
- 0.5.0 이하는 채널을 모른다. 채널이 든 첫 버전을 시험 버전으로 내면 그 `.dmg` 를 한 번 덮어 설치하고 「정보」에서 「시험」을 고른다. 식별자와 서명이 같아 자료는 그대로고, 권한도 이어져야 한다([수동 확인 절차](../manual-check.md) 「시험 버전」에서 먼저 본다).

시험 버전을 낼 때:

1. 버전은 **다음에 낼** 정식 버전에 `-preview.N` 을 붙인다: 0.5.0 다음이면 `0.6.0-preview.1`. `N` 은 1부터 올린다. `CHANGELOG.md` 의 `Unreleased` 는 그대로 둔다.
2. 정식과 같은 길이다: 버전 커밋을 `main` 에 넣고, CI 와 릴리스 연습이 통과하면 태그 `v0.6.0-preview.1` 을 민다. 서명, 공증, 업데이터 서명을 줄이지 않는다. 워크플로가 초안을 prerelease 로 만든다.
3. 초안의 파일을 확인하고 `gh release edit v0.6.0-preview.1 --draft=false` 로 게시한다. `--latest` 를 붙이지 않는다. 게시한 뒤 `releases/latest` 가 앞의 정식 버전 그대로인지 본다.
4. 릴리스 글의 맨 앞에 자료(설정 DB, 기록 DB)의 판이 오르는지와, 직전 정식 버전이 그 자료를 여는지 적는다.

시험 버전은 주인에게 묻지 않고 내고, 정식 릴리스는 매번 묻는다. 정식은 확인한 시험 버전의 커밋 위에 버전 커밋만 더해 낸다. 그 뒤에 들어간 변경이 있으면 물을 때 무엇이 더 들어갔는지 알린다.

태그 하나가 앱과 서버를 함께 가리킨다. 시험 태그는 앱을 보려고 내는 것이고, 서버 설명서는 정식 릴리스의 태그만 쓰게 한다.

## 버전과 호환

- 버전은 SemVer, 1.0 전까지 `0.x`. 앱, CLI, 카탈로그가 같은 버전을 쓴다. 꼴은 정식 `0.x.y` 와 시험 `0.x.y-preview.N` 둘뿐이다(`scripts/release-version.sh`).
- DB 마이그레이션은 앞으로만 간다. 마이그레이션 전에 기록 DB와 설정 DB를 각각 `talkloft.db.bak-<이전 스키마 판>`, `settings.db.bak-<이전 스키마 판>`(`user_version`, 앱 버전이 아니다)으로 복사해 둔다. 같은 이름이 있으면 덮지 않고 `-2`부터 번호를 붙인다. 복사는 WAL까지 합친 `VACUUM INTO`로 한다(파일 복사는 WAL에만 있는 커밋을 빠뜨린다). 백업에 실패하면 판을 올리지 않는다(설정 DB는 「판 올리기 실패」로 읽지 못함이고, 기록 DB는 열기 오류라 앱이 시작하지 못하고 설정 창에 그 이유를 보인다). 백업 뒤 마이그레이션이 실패하면 판은 그대로이고 백업은 남는다. 같은 판의 마지막 백업이 지금 원본과 내용이 같으면(`user_version`·스키마·모든 행을 값으로 비교, 원본은 WAL까지) 새로 만들지 않고 그 백업을 쓴다. 그래서 판 올리기가 계속 실패해도 원본이 그대로면 백업은 하나이고, 그사이에 원본이 바뀌었으면(이전 버전 앱이 썼다면) 다음 번호로 하나 더 만든다. 백업을 읽지 못하면 다르다고 보고 새로 만든다([D-41](../../adr/d-41-reuse-unchanged-upgrade-backup.md)).
- 시험 버전도 쓰던 자료를 연다. 이미 나간 시험 버전의 마이그레이션은 배포한 것이라 고치지 않고 새 단계를 더한다. DB 의 판을 올리지 않으면서 옛 버전이 읽지 못하게 자료를 바꾸는 변경은 하지 않는다. 그런 변경은 판을 올려 위의 백업을 거친다.
- DB는 이전 버전으로 되돌리기를 지원하지 않는다(백업으로 복구). 이전 버전 앱은 더 새 판의 설정 DB를 읽지 못함으로 보고 받아쓰기를 시작하지 않는다([설정](config.md) 「시작할 때 설정 DB를 읽지 못하면」). 설정을 이전 버전 앱으로 옮기려면 새 앱에서 YAML로 내보내 가져온다. 이전 버전 앱은 더 새 `version`의 YAML을 경고하고 아는 키만 읽는다([설정](config.md) 「가져오기」).

## 출시 빌드 과정

출시 번들은 `pnpm --dir apps/desktop/ui bundle`(번들 전용 설정 `apps/desktop/src-tauri/tauri.bundle.conf.json`)로만 만든다. 이 설정만 Silero VAD 모델을 받아 리소스에 넣는다([모델 관리](models.md) 「카탈로그」). `pnpm tauri build`를 그대로 부르면 오류 없이 Silero 없는 번들이 나오고, 앱은 실행할 때 VAD 모델이 없다고 본다. 아래 빌드 단계도 이 명령을 쓴다.

```mermaid
flowchart LR
    tag["태그 v0.x.y<br/>v0.x.y-preview.N"] --> plan["태그·비밀값 검사"]
    dry["PR · 손으로 부름"] --> plan
    plan --> test["시험·린트<br/>(PR 은 ci.yml 이 따로)"]
    test --> build["빌드<br/>macOS arm64 · Windows x64"]
    build --> sign{서명 비밀값 있음?}
    sign -- 예 --> signed["서명 · 공증(macOS)"]
    sign -- 아니오 --> unsigned["서명 없는 빌드<br/>'unsigned' 표시"]
    signed --> pub{태그 push?}
    unsigned --> pub
    pub -- 아니오 --> stop["끝(시험 실행)"]
    pub -- 예 --> upd{서명했고 업데이터 비밀값 있음?}
    upd -- 예 --> updater["업데이터 서명<br/>.app.tar.gz · latest.json"]
    upd -- 아니오 --> sums
    updater --> sums["서명 확인 · SHA256SUMS"]
    sums --> draft[GitHub Release 초안]
    draft --> human[사람이 확인 후 게시]
```

그림의 Windows 갈래는 아직 자리만 있다([D-40](../../adr/d-40-defer-windows-support.md)).

- 태그를 밀면 빌드하고 Release 초안을 만든다. 게시는 사람이 확인한 뒤 한다.
- 서명 비밀값이 없으면 서명 단계를 건너뛰고 파일 이름에 `unsigned`를 붙인다. 비밀값이 없는 포크에서도 같은 과정이 돈다.
- 비밀값 목록: macOS 인증서(p12)와 암호, App Store Connect API 키, 업데이터 서명 비밀키와 암호, Windows 서명 자격 증명.
- `.github/workflows/release.yml` 의 잡: `plan`(태그 꼴, 앱 버전과 같음, `main` 위의 커밋, 비밀값 유무) → `ci`(`ci.yml` 을 그대로 부른다) → `macos`(arm64 빌드·서명·공증, `scripts/macos-release-build.sh`, 업데이트 산출물을 일회용 키로) → `updater`(업데이트 파일을 운영 키로 다시 서명) → `assets`(앱의 공개키로 서명 확인, `SHA256SUMS`) → `draft`(Release 초안). 태그는 `v*` 를 모두 받고 꼴은 `plan` 이 `v0.x.y` 와 `v0.x.y-preview.N` 만 통과시킨다(`scripts/release-version.sh`) — 꼴이 틀린 태그가 조용히 지나가지 않는다. 태그와 `Cargo.toml` 의 `workspace.package.version` 이 다르면 긴 빌드 전에 실패한다.
- **시험 실행(dry-run):** 출시 파일(워크플로, 출시 스크립트, Tauri 설정, `Cargo.toml`)을 바꾼 PR 과 손으로 부른 실행(`workflow_dispatch`)은 `macos` 잡까지만 돈다. Release 를 만들지 않고, 서명한 파일을 artifact 로 올리지 않는다(공개 저장소의 artifact 는 로그인한 누구나 받는다). 업데이터 운영 키도 쓰지 않는다. 포크 PR 에는 비밀값이 없어 돌지 않는다.
- 업데이터 운영 키는 저장소를 받지 않는 `updater` 잡에만 있다. 새면 바꿀 수 없는 키라, 저장소 코드와 의존성이 도는 러너에 두지 않는다.
- 쓰기 권한은 Release 초안을 만드는 잡에만 있고, 그 잡은 저장소를 받지 않고 앞 잡이 올린 파일만 쓴다. 시험 버전의 초안은 prerelease 이고, 표시가 버전과 다르면 실패한다(`scripts/tests/release-channels.sh`). 초안에 올라간 파일 목록이 만든 파일과 다르면 실패한다. 액션은 커밋 SHA 로 고정한다. 그림의 Windows x64 갈래는 아직 없고 Windows 지원 단계([D-40](../../adr/d-40-defer-windows-support.md))에서 더한다(그때 `latest.json` 의 `platforms` 에 `windows-x86_64` 를 더한다).
- 파일 이름: 서명·공증하면 `Talkloft_<버전>_aarch64.dmg`, 비밀값이 없으면 `Talkloft_<버전>_aarch64_unsigned.dmg`(임시 서명 `-`, hardened runtime·entitlement 는 같다), 로컬에서 공증만 뺐으면 `…_unnotarized.dmg`. 인증서는 있는데 공증 값이 없으면 실패한다(실수로 공증 안 된 빌드가 나가지 않게).

### 서명·공증 비밀값

사용자가 Apple Developer Program 에서 받아 넣는다. GitHub 저장소 Settings → Secrets and variables → Actions → Repository secrets 에 넣는다.

| 비밀값 | 내용과 형식 |
| --- | --- |
| `MACOS_CERTIFICATE_P12` | Developer ID Application 인증서와 개인 키를 키체인 접근에서 「내보내기」한 `.p12` 를 base64 로 바꾼 한 줄(`base64 -i cert.p12 \| pbcopy`). 인증서 이름은 따로 넣지 않는다 — 워크플로가 넣은 인증서에서 읽는다 |
| `MACOS_CERTIFICATE_PASSWORD` | 그 `.p12` 를 내보낼 때 정한 암호 |
| `MACOS_NOTARY_KEY_P8` | App Store Connect → 사용자 및 액세스 → 통합 → App Store Connect API 에서 만든 키(역할 Developer 이상)의 `AuthKey_<KEY_ID>.p8` 파일 내용 그대로(`-----BEGIN PRIVATE KEY-----` 부터) |
| `MACOS_NOTARY_KEY_ID` | 그 키의 Key ID(10자 안팎) |
| `MACOS_NOTARY_ISSUER_ID` | 같은 화면 위의 Issuer ID(UUID) |
| `TAURI_SIGNING_PRIVATE_KEY` | 업데이터 비밀키. `pnpm --dir apps/desktop/ui tauri signer generate -w <저장소 밖>/talkloft-updater.key` 로 만든 `.key` 파일 내용 그대로(base64 한 줄). 공개키(`.key.pub`)는 `tauri.conf.json` 의 `plugins.updater.pubkey` 에 넣어 커밋한다. 비밀키를 잃으면 이미 설치한 앱에 업데이트를 보낼 수 없으므로 오프라인 백업을 둔다 |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | 그 키를 만들 때 정한 암호(빈 암호의 키는 쓰지 않는다) |

macOS 서명 다섯이 모두 비어 있으면 `unsigned` 빌드가 나온다. 하나라도 있으면 다섯 다 있어야 하고, 빠진 것이 있으면 빌드 전에 실패한다(빠진 이름을 출력한다). 유무는 `plan` 잡이 값이 아니라 참·거짓으로 보고, 서명 비밀값은 그것을 쓰는 서명·공증 스텝의 env 에만 있다. 서명·공증 스텝이 빌드가 끝난 뒤 인증서를 그 스텝만 쓰는 임시 키체인에, API 키를 임시 파일에 넣고, 스텝이 끝나면(실패해도) 지운다. 같은 태그로 다시 돌리면 Release 가 아직 초안일 때만 파일을 덮어 올리고, 게시된 Release 는 건드리지 않고 실패한다.

업데이터 비밀값 두 개는 둘 다 있거나 둘 다 없어야 한다(하나만 있으면 빌드 전에 실패한다). 규칙:

| macOS 서명 | 업데이터 비밀값 | 결과 |
| --- | --- | --- |
| 있음(공증) | 둘 다 있음 | `.dmg` 와 함께 `Talkloft_<판>_aarch64.app.tar.gz`·`.sig`·`latest.json` 을 Release 초안에 올린다 |
| 있음(공증) | 둘 다 없음 | 경고하고 `latest.json` 을 올리지 않는다. 이 판으로는 자동 업데이트가 나가지 않는다 |
| 없음(unsigned) | 무엇이든 | 경고하고 업데이터 산출물을 만들지 않는다. 임시 서명 앱을 자동 업데이트로 받은 기존 사용자는 접근성·마이크 권한이 풀리기 때문이다. unsigned 빌드는 `.dmg` 를 다시 받아 바꾼다 |
| 무엇이든 | 하나만 있음 | 실패한다(빠진 것을 출력) |

업데이터 비밀값은 `updater` 잡의 서명 스텝 env 에만 있다(빌드·서명·공증을 하는 `macos` 잡은 보지 못한다).

### 자동 업데이트 산출물

`scripts/macos-release-build.sh` 의 `updater` 단계(`TALKLOFT_RELEASE_STEP=updater`, `all` 은 dmg 뒤에 이어 돈다)가 `scripts/macos-updater-artifacts.sh` 를 부른다. 서명·공증을 마친 번들만 받는다: 임시 서명 번들이면 건너뛰고, Developer ID 로 서명했는데 공증 표가 없으면 실패한다(`TALKLOFT_SKIP_NOTARIZATION=1` 로 로컬에서 볼 때만 받는다). 업데이터 비밀키가 없으면 건너뛴다.

- `Talkloft_<판>_aarch64.app.tar.gz`: 공증 표까지 붙은 `Talkloft.app` 을 묶는다(첫 경로 조각이 `Talkloft.app`, AppleDouble·확장 속성 없음). 업데이터는 그 아래를 번들 자리에 바꿔 넣는다.
- `.sig`: `tauri signer sign --app-version <판>` 의 minisign 서명(base64). 신뢰 주석에 `version:<판>` 이 든다. 스크립트는 `scripts/verify-updater-signature.mjs` 로 이 서명을 `tauri.conf.json` 의 `pubkey` 에 대고 확인한다 — `tauri signer sign` 은 비밀키가 앱의 공개키와 짝인지 보지 않고, 짝이 어긋난 채 게시하면 설치된 앱이 업데이트를 모두 거절한다.
- `latest.json`: `{ version, notes, pub_date, platforms: { "darwin-aarch64": { signature, url } } }`. 주소는 그 태그의 Release 파일(`TALKLOFT_UPDATE_BASE_URL`, 워크플로는 `<서버>/<저장소>/releases/download/<태그>`)이다.

정식 채널의 앱은 `releases/latest/download/latest.json`, 곧 게시된 최신 정식 Release 의 파일만 본다(시험 채널은 위 「업데이트 채널」). 초안인 동안은 아무도 받지 않고, 사람이 게시하는 순간 자동 확인을 켠 사용자에게 나간다.

저장소가 공개여야 자동 업데이트가 동작한다. 비공개로 바꾸면 그 주소가 로그인하지 않은 요청(앱의 요청)에 404 이고, 앱은 「업데이트 확인」에 「GitHub 에 자동 업데이트 정보가 없다」와 「GitHub Releases 에서 직접 받으라」를 보인다(`NoRelease`). 앱에 토큰을 넣어 우회하지 않는다.

업데이터 갈래는 Developer ID 로 서명한 번들만 받는다. 판정은 `codesign -dvv` 의 첫 `Authority=` 줄로 하고(`scripts/codesign-kind.sh`), `-dv` 는 Authority 줄을 내지 않으므로 쓰지 않는다. 산출물의 꼴과 비밀값 규칙은 `scripts/tests/macos-updater-artifacts.sh`(CI `ui` 잡)가 시험 키로 본다.

로컬 스크립트도 같다: 서명 인증서 없이(비었거나 `-`) 공증 값만 있으면 실패한다.

로컬에서 서명·공증까지 돌릴 때는 인증서를 로그인 키체인에 넣고(`.p12` 를 두 번 눌러 가져오기) 환경 변수로 준다. API 키는 저장소 밖에 둔다.

```bash
security find-identity -v -p codesigning           # 「Developer ID Application: …」 이름 확인
# 한 번만: API 키를 키체인 프로필로 넣는다(이후 p8 경로를 주지 않아도 된다)
xcrun notarytool store-credentials talkloft-notary --key ~/keys/AuthKey_XXXX.p8 --key-id XXXX --issuer <Issuer ID>

TALKLOFT_RELEASE_SIGNING_IDENTITY="Developer ID Application: <이름> (<팀 ID>)" \
TALKLOFT_NOTARY_PROFILE=talkloft-notary \
  scripts/macos-release-build.sh
# 키체인 프로필 대신: TALKLOFT_NOTARY_KEY_PATH=… TALKLOFT_NOTARY_KEY_ID=… TALKLOFT_NOTARY_ISSUER=…
# 서명 흐름만 볼 때(공증 제외): TALKLOFT_SKIP_NOTARIZATION=1
```

결과는 `target/release/dist/` 에 있다. 개발용 `TALKLOFT_SIGNING_IDENTITY` 는 출시 스크립트가 읽지 않는다(셸에 넣어 둔 자체 서명 인증서로 출시 빌드가 서명되지 않게).

### 업데이트를 로컬에서 끝까지 돌리기

업데이터 코드나 플러그인 판을 바꾸면 공개하기 전에 확인 → 받기 → 설치 → 다시 시작을 실제 앱으로 본다. 공개한 판의 설치 코드가 틀리면 그 설치본은 스스로 고쳐지지 않는다. 쓰는 앱과 섞이지 않게 식별자와 데이터 폴더를 나눈다.

`scripts/tests/update-end-to-end.sh` 가 정식 0.0.1 → 시험 0.0.2-preview.1 → 시험 0.0.2-preview.2 → 정식 0.0.2 를 실제로 바꿔 띄운다. 네 판을 빌드하므로 CI 에서는 돌지 않고, 업데이터 코드나 플러그인의 판을 바꾸면 손으로 돌린다.

- 식별자 `dev.talkloft.updatetest`, 임시 `HOME`, 일회용 업데이터 키, 임시 서명, 로컬 서버(`127.0.0.1`)를 쓴다. 데이터 폴더와 키체인이 `HOME` 을 따르므로 쓰는 앱의 것을 건드리지 않는다. 릴리스 목록의 주소는 빌드할 때 `TALKLOFT_UPDATE_RELEASES_API` 로만 바뀐다. 디버그 빌드는 `TALKLOFT_ALLOW_DEV_UPDATE=1` 이 있을 때만 업데이트를 받는다.
- 창을 누르지 않는다. 설정은 앱에 든 CLI 로 바꾸고, 자동 확인과 앱을 끝낼 때의 설치로 옮겨 간다. 「업데이트 확인」·「지금 다시 시작」 단추와, 읽기 전용 이미지(`hdiutil create -format UDRO`)에서 연 앱이 받지 않고 옮기라고 하는지는 사람이 따로 본다. 폴더 권한을 막아서 설치 실패를 만들지 않는다 — 플러그인이 관리자 암호 창을 띄운다.

Developer ID 서명과 권한 유지는 이 길로 보지 못한다. 실제 릴리스 두 판으로 따로 본다(「남은 일」).

## 라이선스 고지

- `THIRD_PARTY_NOTICES.md`(Handy 등 가져온 코드)와, `cargo-about`·npm 라이선스 도구로 만든 의존성 라이선스 목록을 앱에 넣고 "정보" 창에서 보여 준다.
- Silero VAD 모델(MIT)의 고지를 함께 넣는다. STT 모델 라이선스는 받기 전에 보여 준다(D-22).
- 구현:
  - 의존 목록 두 개를 커밋한다: `notices/cargo-licenses.txt`(Cargo 의존, cargo-about. 설정 `notices/about.toml`, 꼴 `notices/cargo-licenses.hbs`)와 `notices/npm-licenses.txt`(설정 창과 서버 콘솔 화면(`apps/server/ui`)의 npm 런타임 의존, `pnpm licenses` 와 각 패키지의 라이선스 파일 원문. 번들에 들어가지 않는 타입·컴파일러는 뺀다). `scripts/gen-licenses.sh` 가 만들고, CI(`ui` 잡)가 `--check` 로 잠금 파일과 맞는지 본다 — `Cargo.lock`·`pnpm-lock.yaml` 을 바꾸면 다시 만들어 함께 커밋한다. 빌드 때 만들지 않고 커밋하는 까닭은 리뷰가 바뀐 라이선스를 보고, 출시 빌드가 네트워크·도구 없이 같은 파일을 싣게 하려는 것이다. Cargo 목록은 데스크톱(Apple Silicon)과 Android 두 ABI 를 대상으로, 빌드·개발 의존과 우리 크레이트(`publish = false`)를 빼고 만든다. 허용 라이선스(`about.toml` 의 `accepted`) 밖의 의존이 들어오면 생성이 실패한다. cargo-about 판은 `mise.toml` 이 정한다.
  - 출시 번들 설정(`apps/desktop/src-tauri/tauri.bundle.conf.json`)이 다섯 파일을 `Contents/Resources/notices/` 에 싣는다: `THIRD_PARTY_NOTICES.md`, ONNX Runtime 1.24.2 의 `LICENSE`·`ThirdPartyNotices.txt`(원문은 Android 자산 `apps/android/app/src/main/assets/notices/` 하나를 함께 쓴다 — 데스크톱도 `ort` 가 받는 pyke 의 같은 판 미리 빌드본을 정적으로 링크한다), 두 의존 목록. 출시 스크립트가 번들을 만든 뒤와 서명 직전에 `scripts/check-bundle-notices.sh` 로 다섯 파일이 원본과 바이트까지 같은지, ONNX Runtime 두 파일의 sha256 이 `THIRD_PARTY_NOTICES.md` 의 값인지 본다. 빠지면 출시 빌드가 실패한다. 검사 표와 번들 설정이 맞는지는 `scripts/tests/check-bundle-notices.sh`(CI `ui` 잡)와 앱 시험(`about::tests`)이 본다.
  - 설정 창 내비 「관리」 끝의 「정보」 화면이 앱 판과 「오픈소스 라이선스」 줄 하나를 보인다. 「보기」를 누르면 다섯 고지를 한꺼번에 읽어 위 차례대로 한 칸에 펼친다 — 맨 앞에 「Talkloft(MIT 라이선스)」 한 줄, 고지마다 그 이름을 머리 줄로 붙인다(`aboutLogic.ts` 의 `loadNotices`). 하나라도 못 읽으면 일부만 보이지 않고 오류와 「다시 시도」를 보인다(명령 `about_view`·`license_notice`. 화면은 고지 ID 로만 고르고 경로를 보내지 않는다). 개발 실행은 번들 리소스가 없어 저장소 원본을 읽는다(디버그 빌드만).
  - Android 의 「판 정보·라이선스」는 아직 Cargo 목록을 싣지 않는다([Android 앱](android.md) 「릴리스 확인」). 같은 `notices/cargo-licenses.txt` 를 자산으로 싣는 일이 남았다.

## 남은 일

- [ ] 공개한 판에서 다음 판으로 자동 업데이트를 실제로 받아 적용되는지, 접근성·마이크 권한이 이어지는지 확인([수동 확인 절차](../manual-check.md) 「출시 빌드 (서명·공증)」). 확인부터 다시 시작까지의 길은 로컬에서 본다(위 「업데이트를 로컬에서 끝까지 돌리기」).
- [ ] 업데이터 비밀키와 암호가 저장소 밖 두 곳(GitHub 비밀값, 오프라인 백업)에 있는지 사람이 확인
- [ ] 릴리스 태그(`v*`)를 지키는 GitHub ruleset. 워크플로의 태그 검사는 그 커밋의 워크플로가 스스로 하는 것이라 이것과 함께 둔다
- [ ] Windows 서명 방식 결정(Azure Trusted Signing 계정 등)과 Windows 갈래([D-40](../../adr/d-40-defer-windows-support.md))
