# talkloft 작업 안내 (에이전트용)

단축키를 누르고 말하면 한국어·영어 개발 용어가 섞인 발화를 정리해 지금 쓰는 앱에 입력하는 로컬 받아쓰기 앱이다. 구현 1단계를 마쳤고(2026-11-01, [마감 기록](docs/superpowers/reports/2026-11-01-phase1-close.md)), 다음은 [D-47](docs/adr/d-47-feature-first-roadmap.md)의 진행 순서대로 기능 작업이다. 순서 1(앱에서 LLM 정리)과 순서 2(앱별 프로필, [D-49](docs/adr/d-49-profile-editor.md))는 병합했다. 남은 기능 작업은 [D-53](docs/adr/d-53-two-track-roadmap.md)의 두 트랙으로 따로 진행한다: 음성 트랙(실제 앱 확인에 스피커·마이크가 필요함. 사람 목소리 대신 `say -v Yuna` 를 스피커로 틀어 내장 마이크로 받아도 되며, 그동안 사람이 화면을 쓰면 키가 다른 앱으로 갈 수 있다)은 미리보기 편집([D-51](docs/adr/d-51-preview-editing-scope.md)) → 선택 텍스트 순서이고, 미리보기 편집 A와 B(다시 정리·다시 말하기, [D-61](docs/adr/d-61-preview-reclean-and-respeak.md), [판단 기록](docs/superpowers/reports/2026-11-12-preview-b.md))는 병합했고 다음은 선택 텍스트다. 무음 트랙(시험·CLI·평가 오디오로 확인이 끝남)의 이월 정리 → 원격 연결([D-55](docs/adr/d-55-remote-stt-and-stt-chain.md)) → 플레이그라운드([D-56](docs/adr/d-56-playground-scope.md)) → 통계([D-57](docs/adr/d-57-stats-computation.md))는 병합했고, 남은 것은 각 판단 기록의 「앱 화면 확인」(음성 트랙이 쉴 때)과 「음성 확인 묶음」(음성 트랙에 넘김)이다. 작업을 시작하기 전에 자기 트랙을 확인하고 D-53 「두 트랙이 부딪히지 않게」를 지킨다(`paste::macos` 시험은 [D-58](docs/adr/d-58-paste-macos-tests-run-with-the-rest.md)대로 빼지 않는다). 1단계 작업과 완료 조건은 [구현 안내](docs/guides/implementation-guide.md)에 있다.

## 시작 전에

1. [docs/guides/implementation-guide.md](docs/guides/implementation-guide.md)를 읽는다. 읽을 순서, 어기면 안 되는 규칙 16가지, 1단계 작업과 완료 조건이 있다.
2. 작업하는 영역의 설계 문서(`docs/guides/design/`)와 결정 문서(`docs/adr/`)를 읽는다. 설계 문서가 원본이다.

## 핵심 규칙 (자세한 것은 구현 안내의 규칙 표)

- `talkloft-core`는 OS·UI·네트워크·STT 엔진을 모른다. 의존은 위에서 아래로만.
- 받아쓴 내용·선택 텍스트·프롬프트는 `Sensitive<String>`으로 다루고 로그에 남기지 않는다. API 키는 보안 저장소에만.
- 오디오는 디스크에 쓰지 않는다(디버그·사용자 선택 예외만).
- 설정의 원본은 앱의 설정 DB다([D-27](docs/adr/d-27-settings-store.md)). 사용자가 설정 화면·첫 실행 안내·YAML 가져오기·에이전트 제안 확인으로 바꾼 것만 저장하고, 앱이 사용자 모르게 값을 바꾸지 않는다.
- 설계와 다르게 구현해야 하면 코드부터 바꾸지 말고, 새 결정 문서(다음 빈 번호, D-53 「두 트랙이 부딪히지 않게」대로 고른다)를 제안한다.

## 문서 규칙

- 설계·결정 문서는 한국어 "~한다"체, 다이어그램은 Mermaid.
- 확정된 결정은 고쳐 쓰지 않고 새 ID로 보완하거나 대체한다. 결정 로그 표(`docs/adr/readme.md`)를 함께 고친다.
- 평가 오디오(사용자 목소리)는 저장소에 넣지 않는다.
