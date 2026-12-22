# talkloft 작업 안내 (에이전트용)

단축키를 누르고 말하면 한국어·영어 개발 용어가 섞인 발화를 정리해 지금 쓰는 앱에 입력하는 로컬 받아쓰기 앱이다. macOS 앱(`apps/desktop`)은 공개했고, Android 앱(`apps/android`)과 서버(`apps/server`)가 같은 저장소에 있다. `apps/sync-server`·`apps/relay` 는 그 서버가 쓰는 라이브러리다.

- 정확도 작업([D-47](docs/adr/d-47-feature-first-roadmap.md) 순서 7)은 보류다. 다시 여는 때는 사용자가 정한다.
- 스피커·마이크가 필요한 확인(음성 트랙)과 그렇지 않은 작업(무음 트랙)을 함께 돌릴 때는 [D-53](docs/adr/d-53-two-track-roadmap.md) 「두 트랙이 부딪히지 않게」를 지킨다. Android 빌드·JVM 시험은 무음 트랙이고, Android 기기 확인은 사람이 기기로 한다.
- 에이전트는 Android 에뮬레이터를 띄우지 않는다.
- 전체 시험에서 `paste::macos` 를 빼지 않는다([D-58](docs/adr/d-58-paste-macos-tests-run-with-the-rest.md)).

## 시작 전에

1. [docs/guides/implementation-guide.md](docs/guides/implementation-guide.md)의 「먼저 읽을 문서」·「어기면 안 되는 규칙」·「구현 중 확인할 것」을 읽는다. 1단계 작업·결정 표는 끝난 작업의 기록이라 그 이력이 필요할 때만 읽는다.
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
