# D-25 배포: 서명, 설치 파일, 업데이트

- 상태: 확정 (2026-10-10). 공개 배포는 나중, Apple Developer Program은 아직 미가입. [D-32](d-32-dev-build-silero.md)에서 보완(개발 빌드 식별자), [D-41](d-41-reuse-unchanged-upgrade-backup.md)에서 보완(내용이 그대로인 DB의 판 올리기 전 백업), [D-102](d-102-update-channels.md)에서 보완(업데이트 채널)
- 설계: [docs/guides/design/distribution.md](../guides/design/distribution.md)

## 결정

- 지금(개발·혼자 사용): macOS 개발 빌드를 내 컴퓨터에서 만든 고정 자체 서명 인증서(또는 무료 Apple Development 인증서)로 서명해, 빌드마다 접근성 권한이 풀리지 않게 한다. 앱과 CLI를 같은 인증서로 서명한다. Windows는 서명하지 않는다.
- 공개 배포: Apple Developer Program에 가입해 Developer ID 서명, hardened runtime, 마이크 entitlement, 공증을 한다. Windows는 Azure Trusted Signing을 우선 검토한다.
- 대상과 형식: macOS Apple Silicon `.dmg`, Windows x64 NSIS 사용자별 설치. CLI는 앱과 함께 넣는다.
- 자동 업데이트: Tauri 업데이터 + GitHub Releases `latest.json`, 업데이터 전용 서명 키. 자동 확인은 첫 실행 안내에서 사용자에게 묻고, 끄면 수동 확인만 한다. 녹음·처리 중에는 재시작을 묻지 않는다.
- 버전은 SemVer `0.x`, DB 마이그레이션 전 자동 백업, DB 되돌리기는 지원하지 않는다.
- 출시는 태그 → GitHub Actions 빌드 → (비밀값이 있으면) 서명 → Release 초안 → 사람이 게시. 비밀값이 없으면 `unsigned` 빌드를 만든다.

## 근거

- macOS는 권한을 서명 정보에 묶어 기억하므로, 개발 중에도 서명이 고정돼야 단축키·붙여넣기 시험이 매번 막히지 않는다. 자체 서명 인증서는 비용이 없다.
- 업데이트 확인도 네트워크 사용이라, "사용자가 시킨 일에만 네트워크를 쓴다"는 규칙에 맞게 사용자에게 먼저 묻는다.
- 공개 배포 설정과 빌드 과정을 미리 만들어 두면, 가입 후 비밀값만 넣으면 된다.

## 확인할 것

- 자체 서명 인증서로 다시 빌드해도 접근성 권한이 유지되는지 (구현 1단계 시작 때). 안 되면 무료 Apple Development 인증서로 바꾼다.
- 최소 macOS 버전 (Tauri·transcribe.cpp 요구 사항 확인 후).
