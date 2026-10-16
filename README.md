# talkloft

단축키를 누르고 말하면, 한국어와 영어 개발 용어가 섞인 발화를 정리된 텍스트로 바꿔 지금 쓰는 앱에 바로 입력하는 로컬 음성 받아쓰기 도구.

현재는 구현 1단계 중이다.

## 빌드

Rust 버전은 `rust-toolchain.toml`, node·pnpm 버전은 `mise.toml`이 정한다.

```bash
pnpm install                                   # UI 의존성 (저장소 루트에서)
cargo build -p talkloft -p talkloft-app        # CLI, 데스크톱 앱 (개발 모드: UI는 devUrl에서 읽는다)
pnpm --dir apps/desktop/ui tauri dev           # UI 개발 서버와 함께 앱 실행
pnpm --dir apps/desktop/ui bundle              # UI를 빌드해 앱에 넣은 출시 빌드(Silero VAD 모델을 받아 리소스에 넣는다)
scripts/macos-dev-build.sh                     # macOS 개발 빌드를 고정 인증서로 서명 (TALKLOFT_SIGNING_IDENTITY)
```

앱을 띄워 받아쓰기를 직접 확인하는 방법(인증서 만들기, VAD 모델, 확인할 것)은 [수동 확인 절차](docs/guides/manual-check.md)에 있다.

확인 명령은 CI(`.github/workflows/ci.yml`)와 같다.

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings   # --all-features 는 engine 의 cuda(CUDA 툴킷)를 켜므로 쓰지 않는다
cargo test --workspace
pnpm --filter talkloft-ui typecheck
pnpm --filter talkloft-ui lint
```

## 문서

- [구현 안내](docs/guides/implementation-guide.md) — 구현을 시작하는 사람은 여기서부터
- [수동 확인 절차](docs/guides/manual-check.md) — 데스크톱 앱을 빌드해 띄우고 확인하기
- [MVP 설계](docs/guides/plan/mvp.md)
- [2단계 확장 계획](docs/guides/plan/phase2.md)
- [결정 로그](docs/adr/readme.md)
- 상세 설계
    - [저장소와 크레이트 구조](docs/guides/design/workspace.md)
    - [모델 관리](docs/guides/design/models.md)
    - [첫 실행 안내](docs/guides/design/onboarding.md)
    - [로그와 진단 정보](docs/guides/design/logging.md)
    - [배포: 서명, 설치 파일, 업데이트](docs/guides/design/distribution.md)
    - [단축키와 프로필](docs/guides/design/hotkeys-profiles.md)
    - [제공자 인터페이스](docs/guides/design/providers.md)
    - [설정 스키마와 저장](docs/guides/design/config.md)
    - [로컬 저장소 스키마](docs/guides/design/storage.md)
    - [텍스트 입력과 포커스 앱 감지](docs/guides/design/text-insertion.md)
    - [LLM 정리 프롬프트와 출력 검사](docs/guides/design/cleanup-prompt.md)
    - [평가 세트와 채점 도구](docs/guides/design/evaluation.md)
    - [플로팅 UI와 미리보기 편집 (후속)](docs/guides/design/floating-ui.md)
    - [선택 텍스트 맥락과 명령 편집 (후속)](docs/guides/design/selection-context.md)
    - [플레이그라운드 (후속)](docs/guides/design/playground.md)
    - [사용 통계 대시보드 (후속)](docs/guides/design/stats-dashboard.md)
- [평가 세트 녹음 카드](eval/README.md)

## 라이선스

[MIT](LICENSE)
