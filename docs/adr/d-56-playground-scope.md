# D-56 플레이그라운드(8단계)의 이번 범위

- 상태: 확정 (2026-11-02). 사용자 결정(설계 전부를 만든다). 작업 나누기와 최근 오디오 보관·STT부터 다시 돌리기를 넘기는 것은 코디네이터 판단. [D-17](d-17-playground.md)을 보완한다. [D-53](d-53-two-track-roadmap.md) 무음 트랙 순서 4다.
- 설계: [docs/guides/design/playground.md](../guides/design/playground.md)

## 결정

- 플레이그라운드 설계([playground](../guides/design/playground.md))의 CLI·MCP·스킬을 모두 만든다. 설계 「로드맵」이 3단계 몫으로 둔 `prompt show`·`replay`도 함께 만든다(아직 없다).
- 작업은 셋으로 나눠 차례로 병합한다. 뒤 작업은 앞 작업이 병합된 main에서 시작한다.

| 작업 | 범위 |
| --- | --- |
| A: 읽기·실험 | core의 `playground` 서비스 뼈대, `prompt show`, `replay`(`--from replace`·`--from llm`), `compare`, 다시 돌리기 결과의 `playground/runs/` 기록, 예상 호출 수와 100회 넘으면 `--yes` |
| B: 쓰기·안전장치 | `prompt propose`(회귀 확인 포함)·`apply`·`history`·`rollback`, `examples add`, `dict add`, 프롬프트 팩 `prompt export`·`import`, `prompt_proposal`·`prompt_version` 기록 |
| C: MCP·스킬 | `talkloft mcp`(도구·리소스, 쓰기 도구의 `confirm: true`, 첫 실행 안내, `--redact`), `talkloft skill install` |

- 최근 오디오 보관(설계 「최근 오디오 보관 (선택)」)과 그 오디오로 STT부터 다시 돌리기(`replay --from stt`)는 이번 범위에서 빼고 음성 트랙에 넘긴다. 보관은 녹음 흐름(`apps/desktop/src-tauri/src/dictation/`, 음성 트랙 몫)에서 오디오를 넘겨받아야 하기 때문이다. 그때까지 `replay --from stt`는 보관된 오디오가 없다는 오류로 끝난다.

## 근거

- 사용자 결정(2026-11-02): 설계 전부.
- 쓰기 경로(B)는 다시 돌리기(A)로 회귀 확인을 하고, MCP(C)는 A·B의 서비스를 그대로 노출한다. 차례로 나누면 같은 서비스 파일을 두 워커가 동시에 고치지 않는다.

## 대가

- STT 단계의 실험(다른 STT 모델로 다시 받아쓰기)은 음성 트랙이 오디오 보관을 넣을 때까지 평가 세트(`talkloft eval`)로만 할 수 있다.
