# D-40 Windows 지원을 MVP 로드맵 뒤로 미룬다

- 상태: 확정 (2026-10-25). [D-01](d-01-mvp-platform.md)의 「macOS와 Windows를 처음부터 함께 지원」을 일부 대체한다(Windows는 대상 플랫폼으로 남고 지원 시점만 옮긴다). [D-21](d-21-workspace.md) 「결정」의 CI 줄 가운데 Windows에서 test를 돌린다는 부분을 대체한다.
- 설계: [docs/guides/plan/mvp.md](../guides/plan/mvp.md) 「범위」·「단계별 로드맵」, [docs/guides/plan/phase2.md](../guides/plan/phase2.md) 「2단계 로드맵」, [docs/guides/design/workspace.md](../guides/design/workspace.md) 「테스트와 CI」, [docs/guides/implementation-guide.md](../guides/implementation-guide.md) 「1단계 작업과 완료 조건」·「구현 중 확인할 것」·「수동 확인 목록 (작업 8)」, [docs/guides/manual-check.md](../guides/manual-check.md) 「Windows」

## 결정

- MVP 로드맵 1~9단계는 macOS(Apple Silicon)만 대상으로 한다. 각 단계의 완료 조건·수동 확인·평가에 Windows를 넣지 않는다.
- Windows 지원은 9단계 뒤, [2단계 확장 계획](../guides/plan/phase2.md)의 모바일 앱(Android IME, iOS 키보드)과 함께 한다.
- 이미 있는 Windows 코드(`cfg(windows)` 분기, `WS_EX_NOACTIVATE` 녹음 알약, [D-31](d-31-hotkeys-paste-behavior.md)의 기본 녹음 키 등)와 설계 문서의 Windows 동작 설계는 지우지 않는다. 확인·완료 조건에서만 뺀다. 이 항목은 사용자 결정이 아니라 작업을 나눈 코디네이터의 판단이다.
- CI의 Windows 잡은 링크하지 않는 검사만 한다: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`. `cargo test`와 링크는 Windows 지원 단계에서 다시 켠다. Vulkan SDK 설치 단계는 남긴다(빌드 스크립트가 쓴다). 이 항목은 사용자 결정이 아니라 작업을 나눈 코디네이터의 판단이다.
- 그러므로 1~9단계에서 만드는 코드도 Windows에서 컴파일은 되어야 한다. macOS 전용 구현은 `cfg(target_os = "macos")`로 가르고, Windows 쪽을 구현하지 않더라도 컴파일되는 형태로 둔다. 이 항목도 위 CI 항목에서 나온 코디네이터의 판단이다.

## 근거

- 사용자 결정: 「Windows 기기는 마지막 단계로 이동. 9단계 이후 모바일 앱이랑 같이 Windows 지원 할거야.」
- Windows 실기에서 확인한 항목이 없다. 수동 확인 목록의 Windows 줄, 구현 안내 「구현 중 확인할 것」의 Windows 줄, D-31 「확인할 것」이 모두 열려 있다. D-01은 두 OS를 처음부터 함께 검증한다고 정했지만, 그 검증이 macOS 쪽 진행을 따라가지 못하고 있다.
- CI의 Windows 잡은 `cargo test --workspace`의 링크에서 `LINK : fatal error LNK1181: cannot open input file 'vulkan-1.lib'`로 실패한다. 같은 잡의 Vulkan SDK 설치, `cargo fmt`, `cargo clippy`는 통과한다.
    - transcribe-cpp-sys가 `vulkan-1`을 링크할 라이브러리로 내보내지만, 링커 명령의 `/LIBPATH`에 Vulkan SDK의 `Lib` 폴더가 없다. SDK는 깔려 있고(`VULKAN_SDK`도 설정됨) 링크 검색 경로만 빠져 있다.
    - `cargo clippy`는 `cargo check`처럼 빌드 스크립트(transcribe-cpp-sys의 cmake 빌드 포함)와 proc-macro는 빌드하지만 크레이트의 실행 파일·시험 실행 파일을 링크하지 않는다. 그래서 이 실패를 만나지 않고, `cfg(windows)` 코드의 타입 검사와 린트는 한다. clippy가 `cargo check`의 일을 포함하므로 `cargo check`를 따로 돌리지 않는다.
    - 다시 보는 법: `gh run list --workflow ci.yml`에서 Windows 잡이 시험을 돌리던 실행을 골라 `gh run view <실행 ID> --log-failed`에서 `LNK1181`과 링커 명령의 `/LIBPATH` 목록을 본다. 실패한 단계는 `Run cargo test --workspace`다.
- Windows 잡이 늘 실패하면 모든 push·PR의 CI가 실패로 보여 macOS·Linux·UI 잡의 새 실패가 묻힌다.
- 컴파일 검사를 남기는 이유: Windows 분기를 지우지 않고 두므로, 검사가 없으면 공용 타입·trait 시그니처를 바꾸는 macOS 쪽 변경에 Windows 분기가 깨진 채 쌓이고 Windows 지원 단계에서 한꺼번에 고쳐야 한다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| 지금 링크를 고쳐 Windows 시험을 계속 돌린다(SDK의 `Lib`를 링크 검색 경로에 더하는 등) | 링크 뒤의 Windows 시험이 러너에서 통과하는지 확인된 적이 없어 CI를 여러 번 돌려야 할 수 있다. 시험이 통과해도 Windows 실기 확인은 9단계 뒤라 지금 얻는 것이 적다. Windows 지원 단계의 첫 일로 남긴다 |
| Windows 잡을 통째로 지운다 | Windows 분기의 컴파일 깨짐이 쌓인다(근거 마지막 항목) |
| Windows 잡에 `continue-on-error`를 단다 | 잡이 실패해도 통과로 보여 컴파일이 깨져도 알 수 없다. 링크와 시험 실행 시간도 그대로 든다 |

## 대가

- Windows 코드는 컴파일과 린트만 확인된다. `cfg(windows)` 단위 시험도 돌지 않는다. 링크, DLL, Win32 호출 결과처럼 실행해야 드러나는 문제는 Windows 지원 단계까지 모른다.
- Windows 전용 확인 항목이 그 단계까지 열려 있다(아래 「확인할 것」).
- 1~9단계에서 평가로 정하는 결정(D-05 STT 모델, D-06 로컬 LLM, D-13 조각 나누기 기준 등)은 macOS 평가로만 정한다. D-01 「영향」의 「평가 세트는 두 환경에서 같은 결과가 나오는지 확인한다」도 Windows 지원 단계로 간다.
- 공개 배포([D-25](d-25-distribution.md))의 Windows 설치 파일·서명은 Windows 지원 단계 전에는 낼 수 없다.

## 확인할 것

Windows 지원 단계에서 다시 켤 것이다.

- CI: Windows 잡에 `cargo test --workspace`를 되돌린다. 먼저 `vulkan-1.lib` 링크 실패를 고친다. [저장소와 크레이트 구조](../guides/design/workspace.md) 「테스트와 CI」의 엔진 연기 시험도 Windows에서 돌린다. 시험이 돌면 Vulkan 런타임(`install_runtime`)이 쓰인다.
- 수동 확인: [수동 확인 절차](../guides/manual-check.md) 「Windows」와 구현 안내 「수동 확인 목록 (작업 8)」의 Windows 줄을 포함해 목록 전체를 Windows에서 반복한다.
- Vulkan: Windows GPU 백엔드를 Vulkan 기본으로 두고 CUDA와 꼬리 지연을 비교한다([D-04](d-04-handy-reuse.md)).
- 단축키: 한국어 키보드의 `right_alt`, `ctrl+alt+space` `hybrid`의 뗌(D-31 「확인할 것」).
- 평가: 고른 모델 조합을 Windows에서 같은 평가 세트로 돌려 macOS와 결과·지연을 비교하고, [D-03](d-03-hardware.md)의 Windows 사양을 확정한다.
