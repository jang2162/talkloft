# D-26 문서 배치

- 상태: 확정 (2026-10-13). [D-02](d-02-doc-structure.md)의 경로 표를 보완한다.

## 결정

`docs/` 바로 아래에는 문서를 두지 않고, 문서의 수명으로 갈래를 골라 그 안에 둔다. 팀 공용 지침(`base` 스택 「문서를 어디에 두는가」, 사본은 `docs/guideline/base/11-docs-layout.md`)을 따른다.

| 경로 | 내용 | 옛 경로 |
| --- | --- | --- |
| `docs/guides/implementation-guide.md` | 구현 안내 | `docs/implementation-guide.md` |
| `docs/guides/plan/` | MVP 설계, 2단계 확장 계획 | `docs/plan/` |
| `docs/guides/design/` | 영역별 상세 설계 | `docs/design/` |
| `docs/adr/` | 결정 로그(`readme.md`)와 결정별 근거 | `docs/decisions/` |
| `docs/guideline/` | 지침 서버에서 받은 공용 지침 사본. 직접 쓰지 않는다 | (새로 생김) |

- 파일 이름은 영문 소문자 kebab-case로 쓴다. 결정 문서는 `d-NN-<주제>.md`이고, 본문과 결정 로그에서 부르는 ID는 그대로 `D-NN`이다.
- 설계·계획 문서는 지금도 원본으로 인용되므로 이력 갈래(`docs/superpowers/`)가 아니라 `docs/guides/`에 둔다.
- README의 결정 로그 링크는 `docs/adr/`를 가리킨다. 공용 지침은 README가 `guides/`·`manual/`만 링크하라고 하지만, `adr/`도 지우지 않는 갈래라 죽은 링크가 될 걱정이 없어 예외로 둔다.

## 근거

- 팀 공용 지침을 받아 쓰기로 했고(지침 서버 `guideline.develma.com`, ruler), 그 `base` 스택이 문서 배치를 정한다. 저장소마다 배치가 다르면 에이전트가 지침과 실제 구조 사이에서 매번 판단해야 한다.
- macOS 기본 파일 시스템은 대소문자를 구분하지 않아 대문자 파일 이름은 부딪칠 수 있다.
- 아직 코드가 없는 설계 단계라 문서 사이 링크만 고치면 된다.
