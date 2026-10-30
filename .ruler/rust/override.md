# 포맷과 린트 (이 프로젝트)

## clippy·test 는 `--all-features` 없이 돌린다

바꾸는 절: `rust/00-fmt-lint.md` 「## 코드를 쓴 뒤 `cargo fmt` 와 `cargo clippy` 를 돌린다 — 스타일을 손으로 맞추지 않는다」

이 저장소는 `cargo clippy --workspace --all-targets -- -D warnings` 로 돌린다. `--all-features` 를 붙이지 않는다 — `talkloft-engine` 의 `cuda` 기능이 Windows 에서 CUDA 툴킷을 요구한다. 다른 크레이트에는 기능 플래그가 없어 기본 기능이 `cuda` 를 뺀 전부다(`docs/guides/design/workspace.md` 「테스트와 CI」, `.github/workflows/ci.yml`).
