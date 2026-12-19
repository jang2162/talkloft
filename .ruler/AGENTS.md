# talkloft 작업 안내 (에이전트용)

단축키를 누르고 말하면 한국어·영어 개발 용어가 섞인 발화를 정리해 지금 쓰는 앱에 입력하는 로컬 받아쓰기 앱이다. 구현 1단계를 마쳤고(2026-11-01, [마감 기록](docs/superpowers/reports/2026-11-01-phase1-close.md)), 진행 순서는 [D-47](docs/adr/d-47-feature-first-roadmap.md)이고, 기능 작업(순서 1~6: 앱에서 LLM 정리, 앱별 프로필, 미리보기 편집, 선택 텍스트, 플레이그라운드, 통계)은 모두 병합했다. 순서 3~6은 [D-53](docs/adr/d-53-two-track-roadmap.md)의 두 트랙(음성 트랙: 실제 앱 확인에 스피커·마이크가 필요함. 사람 목소리 대신 `say -v Yuna` 를 스피커로 틀어 내장 마이크로 받아도 되며, 그동안 사람이 화면을 쓰면 키가 다른 앱으로 갈 수 있다)으로 나눠 했다. [D-68](docs/adr/d-68-desktop-ui-redesign.md) 데스크톱 UI 재설계(설정 창·녹음 알약·미리보기 패널)는 병합했다. [D-69](docs/adr/d-69-desktop-playground.md) 설정 창의 플레이그라운드 화면은 A(화면·다시 돌리기, [판단 기록](docs/superpowers/reports/2026-11-24-playground-screen-a.md))와 B(프로필로 저장, [판단 기록](docs/superpowers/reports/2026-11-24-playground-save-b.md))·C(녹음 입력, [판단 기록](docs/superpowers/reports/2026-11-26-playground-record-c.md))를 모두 병합했다. 순서 7(정확도 작업)은 보류이고, 다시 여는 때는 사용자가 정한다. 말소리 앞 가짜 첫 조각은 원인을 찾아([진단 기록](docs/superpowers/reports/2026-11-17-context-term-dump.md) 「첫 조각 원인 조사」) [D-67](docs/adr/d-67-drop-weak-chunks.md)로 막았다. STT 단계부터 다시 돌려 볼 때는 `history.keep_recent_audio` 와 `replay --from stt` 를 쓴다([판단 기록](docs/superpowers/reports/2026-11-17-recent-audio.md)). 스피커·마이크가 필요한 작업과 그렇지 않은 작업을 함께 돌릴 때는 D-53 「두 트랙이 부딪히지 않게」를 지킨다(`paste::macos` 시험은 [D-58](docs/adr/d-58-paste-macos-tests-run-with-the-rest.md)대로 빼지 않는다). Android 앱은 `apps/android/`(Gradle 프로젝트 `:app`·`:core-bridge`, [D-75](docs/adr/d-75-android-ime-app.md), 설계 [Android 앱](docs/guides/design/android.md))에 있고 Rust 쪽 경계는 `crates/ffi`([D-72](docs/adr/d-72-android-ffi-boundary.md))다. Android 빌드·JVM 시험은 무음 트랙이고, Android 기기 확인은 음성 트랙이다(사람이 기기로, D-75 작업 F). 에이전트는 에뮬레이터를 띄우지 않는다. 1단계 작업과 완료 조건은 [구현 안내](docs/guides/implementation-guide.md)에 있다.

## 시작 전에

1. [docs/guides/implementation-guide.md](docs/guides/implementation-guide.md)를 읽는다. 읽을 순서, 어기면 안 되는 규칙 16가지, 1단계 작업과 완료 조건이 있다.
2. 작업하는 영역의 설계 문서(`docs/guides/design/`)와 결정 문서(`docs/adr/`)를 읽는다. 설계 문서가 원본이다.

## 핵심 규칙 (자세한 것은 구현 안내의 규칙 표)

- `talkloft-core`는 OS·UI·네트워크·STT 엔진을 모른다. 의존은 위에서 아래로만.
- 받아쓴 내용·선택 텍스트·프롬프트는 `Sensitive<String>`으로 다루고 로그에 남기지 않는다. API 키는 보안 저장소에만(서버의 릴레이 키는 데이터 폴더의 키 파일, [D-91](docs/adr/d-91-unified-server-admin-console.md)).
- 오디오는 디스크에 쓰지 않는다(디버그·사용자 선택 예외만).
- 설정의 원본은 앱의 설정 DB다([D-27](docs/adr/d-27-settings-store.md)). 사용자가 설정 화면·첫 실행 안내·YAML 가져오기·에이전트 제안 확인·플레이그라운드 저장([D-69](docs/adr/d-69-desktop-playground.md))으로 바꾼 것과 사용자가 켠 동기화로 받은 다른 기기의 변경([D-71](docs/adr/d-71-self-hosted-sync.md))만 저장하고, 앱이 사용자 모르게 값을 바꾸지 않는다.
- 설계와 다르게 구현해야 하면 코드부터 바꾸지 말고, 새 결정 문서(다음 빈 번호, D-53 「두 트랙이 부딪히지 않게」대로 고른다)를 제안한다.

## 문서 규칙

- 설계·결정 문서는 한국어 "~한다"체, 다이어그램은 Mermaid.
- 확정된 결정은 고쳐 쓰지 않고 새 ID로 보완하거나 대체한다. 결정 로그 표(`docs/adr/readme.md`)를 함께 고친다.
- 평가 오디오(사용자 목소리)는 저장소에 넣지 않는다.
