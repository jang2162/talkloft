# D-53 기능 작업을 음성 트랙과 무음 트랙으로 나눈다

- 상태: 확정 (2026-11-02). 사용자 결정. [D-47](d-47-feature-first-roadmap.md)의 진행 순서를 보완한다(순서 표의 작업과 범위, 기능 작업 뒤 `dev` 평가 규칙은 그대로다). 원격 STT 연결을 [2단계 확장 계획](../guides/plan/phase2.md)에서 앞당긴다. 「두 트랙이 부딪히지 않게」 둘째 항목(`paste::macos`를 빼고 돈다)은 [D-58](d-58-paste-macos-tests-run-with-the-rest.md)로 대체됨(전체 시험은 제외 없이 돈다. 그 시험은 개인 페이스트보드를 쓴다). [D-68](d-68-desktop-ui-redesign.md)에서 보완(정확도 작업 앞에 데스크톱 UI 재설계, 「두 트랙이 부딪히지 않게」 파일 몫을 그 묶음에 씀).
- 설계: [docs/guides/plan/mvp.md](../guides/plan/mvp.md) 「단계별 로드맵」, [docs/guides/plan/phase2.md](../guides/plan/phase2.md) 「서버 역할과 배치」·「2단계 로드맵」

## 결정

- 남은 기능 작업을 두 트랙으로 나눠 따로 진행한다. 트랙을 가르는 기준은 실제 앱 확인에 사용자 음성(스피커·마이크)이 필요한가다.

| 트랙 | 순서 | 작업 | 범위 |
| --- | --- | --- | --- |
| 음성 | 1 | 5단계 미리보기 편집 A의 실제 앱 확인과 병합 | [D-51](d-51-preview-editing-scope.md)의 A |
| 음성 | 2 | 5단계 미리보기 편집 B | D-51의 B(`1`~`9` 다시 정리, 다시 말하기) |
| 음성 | 3 | 6단계 선택 텍스트 | [selection-context](../guides/design/selection-context.md) |
| 무음 | 1 | 이 결정 | 문서만 |
| 무음 | 2 | 이월 정리 | 앞 판단 기록이 남긴 작은 고칠 것([프로필 편집 판단 기록](../superpowers/reports/2026-11-01-profile-editor.md) 「남은 것」·「병합 판정」·「D-47 dev 평가」) |
| 무음 | 3 | 원격 연결 | OpenAI 전사 API 형식(`/v1/audio/transcriptions`, `language`·`prompt`) STT 제공자와 STT 체인(폴백). 원격 LLM은 `openai_compatible`의 `base_url`로 되는지 확인하고 원격 주소에서 막히는 곳만 고친다 |
| 무음 | 4 | 8단계 플레이그라운드 | [playground](../guides/design/playground.md) |
| 무음 | 5 | 9단계 통계 대시보드 | [stats-dashboard](../guides/design/stats-dashboard.md) |

- 무음 트랙은 구현과 검증이 시험·CLI·평가 오디오 파일(저장소 밖)로 끝나는 작업이다. 무음 트랙 기능도 실제 앱 확인이 필요하면 소리 없이 되는 부분만 하고, 음성이 필요한 부분은 그 작업의 판단 기록에 「음성 확인 묶음」 절로 남겨 음성 트랙에 넘긴다. 음성 확인 묶음이 남았다고 무음 트랙의 다음 작업을 멈추지 않는다.
- D-47 순서 7(정확도 작업)은 두 트랙이 모두 끝난 뒤에 한다.
- 원격 연결은 [2단계 확장 계획](../guides/plan/phase2.md) 「서버 역할과 배치」의 배치 2(추론 서버 직접 연결, 단계별 원격)에서 기기 쪽만 앞당긴다: 원격 STT 제공자, STT 체인, 원격 LLM 주소. 동기화 서버·모델 릴레이·통합 처리 모드는 2단계에 그대로 둔다.
- D-47의 기능 작업 뒤 `dev` 평가 규칙은 무음 트랙에도 그대로다. 기본 설정(내장 기본값과 기본 YAML)을 바꾸지 않는 작업은 정리 결과가 바뀌지 않으므로 `dev` 평가를 하지 않을 수 있고, 그 근거를 판단 기록에 적는다.

### 두 트랙이 부딪히지 않게

- 무음 트랙은 실제 앱을 띄우거나 끄지 않고, 실제 데이터 폴더(`~/Library/Application Support/talkloft/data`)에 `talkloft settings import`·`undo`를 하지 않고, 단축키·클립보드·화면을 건드리는 확인(`registers_real_hotkeys`, `paste_probe`)을 하지 않는다. 앱 화면 확인이 필요하면 음성 트랙이 쉬는 때인지 사용자에게 먼저 묻는다.
- 음성 트랙이 실제 앱을 확인하는 동안 무음 트랙의 전체 시험은 `cargo test --workspace --no-fail-fast -- --skip paste::macos`로 돌린다. `paste::macos` 시험은 시스템 공유 페이스트보드를 쓴다.
- 파일 몫: `apps/desktop/src-tauri/src/dictation/`, `crates/core/src/preview.rs`, `apps/desktop/ui/src/preview/`, `docs/guides/design/floating-ui.md`, `docs/guides/design/selection-context.md`는 음성 트랙 몫이다. 무음 트랙이 고쳐야 하면 멈추고 사용자에게 알린다.
- 두 트랙 모두 main에 병합한다. 병합·push 전에 `git fetch`로 main을 다시 본다. 결정 로그 표(`docs/adr/readme.md`)에서 충돌이 나면 두 쪽 줄을 모두 살린다. 새 결정 번호는 쓰기 직전에 main과 열린 브랜치의 `docs/adr/`를 모두 보고 비어 있는 다음 번호를 고른다.
- Orca 오케스트레이션 run은 트랙마다 따로 만든다. 같은 run을 두 코디네이터가 확인하면 메시지를 서로 가져간다.

## 근거

- 사용자 결정(2026-11-02): 음성 확인 때문에 관련 없는 작업이 늦어지고 있어 두 트랙으로 나눈다.
- 미리보기 편집과 선택 텍스트는 받아쓰기 흐름 안에서 도는 기능이라 실제 앱 확인에 말소리가 필요하다. 원격 STT·플레이그라운드·통계는 가짜 HTTP 서버 시험, CLI, 평가 오디오로 확인할 수 있다.
- 원격 STT는 사용자가 쓰는 OpenAI 호환 전사 서버에 붙이는 제공자 하나와 체인이라 동기화 서버와 독립적이다. 집 GPU 서버로 큰 STT 모델을 쓰면 16GB 기기([D-46](d-46-hardware-spec.md))의 메모리 부담이 줄어든다.

## 대가

- 두 트랙이 같은 main에 병합하므로 결정 로그 표·구현 안내 머리말처럼 함께 고치는 문서에서 충돌을 풀어야 한다.
- 음성 확인 묶음이 음성 트랙에 쌓인다. 무음 트랙 기능의 실제 앱 동작은 음성 트랙이 확인할 때까지 시험으로만 확인된 상태다.

## 확인할 것

- 원격 STT를 넣으면서 STT 체인의 설계([providers](../guides/design/providers.md) 「체인과 폴백」·「2단계에서 바뀌는 것」)를 고친다. 설계와 다르게 해야 하면 새 결정으로 남긴다.
