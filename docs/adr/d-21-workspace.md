# D-21 저장소와 크레이트 구조

- 상태: 확정 (2026-10-10). 「결정」의 CI 줄 가운데 Windows에서 test를 돌린다는 부분은 [D-40](d-40-defer-windows-support.md)으로 대체됨(Windows 잡은 Windows 지원 단계까지 fmt·clippy만). 설계([workspace.md](../guides/design/workspace.md) 「공통 규칙」)의 `transcribe-cpp` 고정 판은 [D-84](d-84-cohere-transcribe2.md) 3에서 보완(`=0.3.1` → `=0.6.0`)
- 설계: [docs/guides/design/workspace.md](../guides/design/workspace.md)

## 결정

- Cargo 워크스페이스 하나에 라이브러리 크레이트 10개를 둔다: `config`, `store`, `core`, `audio`, `engine`, `llm`, `platform`, `eval`, `mcp`, `runtime`.
- `talkloft-core`는 OS·UI·네트워크·엔진을 모른다. 오디오 입력, STT, LLM은 core의 trait으로만 쓰고, 구현은 `audio`·`engine`·`llm`이 넣는다. 조립은 `runtime`이 한다.
- `talkloft-platform`(단축키, 포커스 앱, 선택 텍스트, 붙여넣기, 권한)은 core에 의존하지 않고 데스크톱 앱만 쓴다.
- 실행 파일은 둘이다: 데스크톱 앱 `talkloft-app`(Tauri 2 + React·TypeScript·Vite, pnpm)과 CLI `talkloft`. 둘 다 엔진 워커로 자기 자신을 다시 띄울 수 있다.
- Handy에서 가져온 코드는 `audio`·`engine`·`platform` 안에 두고, 디렉터리마다 `UPSTREAM.md`(원본 경로·커밋·변경점), 루트에 `THIRD_PARTY_NOTICES.md`를 둔다.
- CI: macOS·Windows에서 fmt·clippy·test, Linux에서 OS 비의존 크레이트, 작은 공개 모델로 `talkloft eval` 연기 시험. 개인 평가 세트는 로컬에서만 돌린다.

## 근거

- core가 OS를 모르면 CLI·평가·2단계 모바일이 같은 파이프라인을 그대로 쓰고, 가짜 제공자로 모델·네트워크 없이 시험할 수 있다.
- Windows 릴리스 빌드의 Tauri 앱은 GUI 서브시스템이라 콘솔 출력이 없다. 에이전트가 읽을 CLI 출력을 위해 실행 파일을 나눈다(Handy `main.rs`의 `windows_subsystem = "windows"` 확인).
- 가져온 코드의 출처와 커밋을 남겨야 원본 변경을 따라가고 라이선스 고지를 지킬 수 있다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| 앱과 CLI를 한 실행 파일로 | Windows에서 CLI 출력이 안 보이고, CLI가 Tauri를 끌고 와 무거워짐 |
| core 하나에 오디오·엔진·LLM까지 모두 | 모바일·CLI가 쓰지 않는 OS 의존성까지 따라옴, 단위 시험이 모델과 네트워크에 묶임 |
| Handy를 git 서브모듈로 두고 경로 의존 | Handy 앱 내부 모듈은 크레이트가 아니어서 그대로 쓸 수 없고, Tauri 의존을 함께 끌고 옴 |

## 확인할 것

- 저장소 라이선스는 MIT로 정했다(2026-10-10). Handy(MIT)에서 가져온 코드와 맞는다.
- 앱과 CLI가 같은 키체인 항목을 허락 질문 없이 읽을 수 있는지.
