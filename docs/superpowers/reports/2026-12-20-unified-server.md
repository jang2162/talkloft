# 통합 서버 판단 기록

동기화 서버와 모델 릴레이를 `talkloft-server` 하나로 합치고 관리자 콘솔과 앱의 한 번에 연결을 더하며 확인한 것, 확인하지 못한 것, 미룬 것을 남긴다. 결정은 [D-91](../../adr/d-91-unified-server-admin-console.md)·[D-93](../../adr/d-93-bind-relay-token-to-server.md)·[D-94](../../adr/d-94-reserved-secret-names.md), 사람이 볼 것은 [수동 확인 절차](../../guides/manual-check.md) 「통합 서버: 판을 내기 전에 볼 것」이다.

## 확인한 것

### 자동 검사 (커밋 f8fb078a, macOS)

| 검사 | 결과 |
| --- | --- |
| `cargo test --workspace` | 2,864 통과, 0 실패, 72 ignored |
| `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, `scripts/check-forbidden-deps.sh` | 통과 |
| Kotlin·TypeScript 바인딩 다시 만들기 | 차이 없음 |
| 데스크톱 화면 typecheck·lint·test·build | 통과, 시험 487 |
| 콘솔 화면 typecheck·lint·test·build | 통과, 시험 120 |
| Gradle `testDebugUnitTest`(호스트 ffi 사용)·`:lint-rules:test`·`lintDebug` | app 173, core-bridge 37(건너뜀 1: ffi 라이브러리가 없을 때만 도는 시험), lint-rules 15 |

### 서버 이미지 (서버 코드는 5e49be37 과 같다)

- 리눅스 컨테이너에서 `talkloft-sync-server`·`talkloft-server` 시험 224 통과, 1 ignored. `cli` 시험은 이미지에 `kill`(procps)이 있어야 한다.
- 콘솔 로그인, 초대, 앱 쪽 연결, 콘솔에서 추론 서버 넣기, 릴레이 발화, 모델 바꾸기가 다음 발화에 반영, 기기 해제 뒤 동기화·릴레이 401.
- v0.2.0 으로 빌드한 옛 서버 둘에서 옮기기: 옛 토큰 둘이 다시 연결 없이 통하고 원본 볼륨은 그대로다. 도는 옛 서버와 두 번째 옮기기는 거절한다.
- 안내서의 명령: 콘솔 켜기·끄기, override 로 키 넘기기, 옮기기 실패에서 되찾기, `relay` 폴더 되찾기, 다른 기계로 옮기기.
- 누출: 컨테이너 로그, 볼륨, 이미지 레이어에서 받아쓴 글·키·토큰·초대 코드·암호문구를 찾지 못했다. 콘솔에 넣은 API 키는 `relay/keys/` 에만 있다.

옮기기 거절 문구는 이 이미지 확인 뒤에 안내서에 맞췄다(남은 `.migrate-*` 만 지우게 한다). 문구는 시험으로만 확인했다.

## 확인하지 못한 것

- 앱 화면, 실제 키체인·Keystore, 실제 기기. 앱 쪽 흐름은 메모리 저장소를 쓰는 임시 도구가 `Host`·`SyncDriver` 를 불러 대신했다.
- `talkloft eval --pipeline`. 릴레이 토큰은 `keychain:` 참조만 받아, 사용자의 키체인을 쓰지 않으려고 같은 함수(`integrated_pipeline_via`)를 임시 도구에서 불렀다.
- 콘솔 키 파일이 든 백업을 되찾을 때의 권한 0600. 확인한 백업에는 키 파일이 없었다.
- Tailscale, HTTPS 리버스 프록시, SSH 터널, Caddy 예시.
- GitHub CI.
- 끊기가 실패한 뒤의 화면 문구(`onFailed`).
- Windows 보안 저장소가 이름의 대소문자를 접는 방식.

## 미룬 것과 까닭

| 미룬 것 | 까닭 |
| --- | --- |
| 계정 단위 세션 상한, 인증 연결 분리 | 계정별 사용량과 한도는 2단계다. 한계는 [server.md](../../guides/design/server.md) 에 적었다 |
| 설정 쓰기와 토큰 되돌리기가 둘 다 실패하면 키를 잃는 제공자 이름이 빠진다 | 두 겹 실패에서만 난다. 화면에는 키체인 오류가 보인다 |
| 동기화 클라이언트가 리디렉션을 따라가며 초대·연결 코드가 든 본문을 다시 보낸다(`Authorization` 은 빠진다) | 0.2.0 에도 있던 동작이고 이 작업의 범위 밖이다 |
| `server.db` 는 0644, `/data` 와 `compose cp` 로 만든 백업 폴더는 0755 라 그 기계의 다른 사용자가 읽는다(`relay/` 는 0700) | DB 의 내용은 해시와 암호문이고 전부터 같다 |
| Windows 보안 저장소가 유니코드까지 대소문자를 접으면 긴 s(U+017F)로 예약 이름을 비켜 갈 수 있다 | 지금 내는 macOS·Android 에는 생기지 않는다고 본다. Windows 판을 낼 때 본다 |
| Android 의 「릴레이」 끊기는 게이트웨이 제공자를 미리 알리지 않는다 | Android 에는 그 상태를 만드는 길이 없다 |
| Android 에서 릴레이를 잇는 중에 화면을 떠나면 알림이 나중에 뜬다, 쓰지 않는 문자열 `sync_recovery_skipped` | 해가 작다. 문자열은 0.2.0 에도 있다 |
| 데스크톱 「릴레이」 화면이 값이 바뀔 때 키체인 묻기가 앞 묻기와 겹칠 수 있다 | 허용 창이 뜨는 때에만 드러난다. 손 확인의 첫 항목으로 본다 |
| `talkloft-server --help` 가 한국어다 | 영어 안내에 그렇다고 적었다 |
