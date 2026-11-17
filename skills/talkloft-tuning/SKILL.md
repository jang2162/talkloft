---
name: talkloft-tuning
description: talkloft 받아쓰기 결과(말투가 바뀜, 용어 오인식, 답변처럼 바뀜)를 트레이스로 진단하고, 다시 돌려 보고, 사용자가 확인한 변경만 정리 프롬프트·사전에 적용한다. 사용자가 talkloft 받아쓰기 결과가 이상하다고 하거나, 말투·어미·용어가 바뀌었다고 하거나, talkloft 프롬프트를 고쳐 달라고 할 때 쓴다.
---

# talkloft 받아쓰기 보정

talkloft 는 발화마다 「STT 원문 → 사전 치환 → LLM 정리 → 최종 결과」를 트레이스로 남긴다. 이 스킬은 트레이스를 읽어 어느 단계에서 바뀌었는지 가리고, 가장 작은 변경을 다시 돌려 보고, **사용자가 확인한 것만** 적용한다.

## 먼저 알릴 것 (프라이버시)

트레이스에는 사용자가 받아쓴 모든 내용이 들어 있다. 트레이스를 읽으면 그 내용이 지금 쓰는 에이전트의 모델 제공자에게 전달된다. **트레이스를 처음 읽기 전에 사용자에게 이 점을 알린다.** 본문을 보내고 싶지 않다면 MCP 서버를 `talkloft mcp --redact` 로 연결하면 본문 대신 길이·차이 위치만 간다.

## 쓰는 방법

CLI 와 MCP 서버 둘 중 하나로 한다. 결과는 같은 값이다.

| 하는 일 | CLI (`--json` 으로 읽는다) | MCP 도구 |
| --- | --- | --- |
| 트레이스 찾기 | `talkloft traces list --tone-changed --since 3d --json` | `list_traces` |
| 상세 | `talkloft traces show <id> --prompt --json` | `get_trace` |
| 단계별 차이 | `talkloft traces diff <id> --json` | `diff_trace` |
| 지금 프롬프트 | `talkloft prompt show --layers --json` | `get_prompt` |
| 다시 돌리기 | `talkloft replay <id...> --rules-file rules.md --from replace --json` | `replay` |
| 변형 비교 | `talkloft compare --traces since=1d,limit=10 --variant a.yaml --variant b.yaml --json` | `compare_variants` |
| 변경 제안(회귀 확인) | `talkloft prompt propose patch.yaml --json` | `propose_prompt_change` |
| 적용 | `talkloft prompt apply <제안 ID> --json` | `apply_prompt_change` (`confirm: true`) |
| 이력·되돌리기 | `talkloft prompt history --json`, `talkloft prompt rollback <변경 기록 ID> --yes` | `list_prompt_history`, `rollback_prompt` (`confirm: true`) |

- `--json` 의 표준 출력은 JSON 값 하나다. 예상 호출 수 같은 안내는 표준 오류로 나온다. 실패하면 표준 출력은 비고 종료 코드가 0이 아니다.
- 데이터 폴더가 기본 위치가 아니면 `--data-dir <폴더>` 를 준다(`traces` 는 `--db <파일>`).
- 다시 돌리기·비교·제안은 LLM API 를 부른다(비용). 예상 호출 수가 100회를 넘으면 거부된다 — **사용자에게 비용을 확인받은 뒤에만** CLI `--yes`, MCP `confirm_calls: true` 를 준다.

## 작업 순서

1. **불만인 결과를 찾는다.** `traces list --tone-changed`(말투 등급이나 종결 어미가 바뀐 발화) 또는 사용자가 지목한 발화.
2. **어느 단계에서 바뀌었는지 확인한다.** `traces show`·`traces diff` 로 STT 원문 → 치환 후 → 최종을 본다. STT 오류인지, 사전 치환인지, LLM 보정인지 구분해 사용자에게 설명한다.
3. **LLM 단계라면 원인 층을 짚는다.** `prompt show --layers` 로 기본 스타일 규칙, 사용자 공통 지침, 예시, 프로필 지시문, 모델 중 무엇이 그렇게 만들었는지 본다.
4. **가장 작은 변경안을 만들어 다시 돌려 본다.** `replay`·`compare` 로 문제 트레이스와 최근 정상 트레이스 몇 개에 돌린다(변형 파일은 `compare --variant` 의 입력이다: `examples/variant-keep-endings.yaml`).
5. **차이를 보여 준다.** 원래 결과와 새 결과의 차이, 그리고 `prompt propose` 의 회귀 확인 결과(답변·요약 의심, 말투 등급 유지율, 영어 용어 정확도, 경고)를 사용자에게 보인다(`examples/patch-keep-endings.yaml`).
6. **사용자가 확인하면 `prompt apply`.** 확인 없이 적용하지 않는다. 회귀 확인 경고가 있으면 `--force`(MCP `force: true`)가 필요하다 — 사용자가 경고를 보고 결정했을 때만 준다.
7. **효과를 확인하자고 안내한다.** 다음 며칠간 `traces list --since 3d --tone-changed` 로 다시 보자고 한다. 문제가 생기면 `prompt history` 에서 변경 기록 ID 를 찾아 `prompt rollback` 한다(이것도 사용자 확인 뒤).

`examples/session.md` 에 한 번의 흐름 예시가 있다.

## 단계별로 고치는 곳

- **STT 단계 문제(용어 오인식, 예: 「쿠버네티스」가 그대로 남음)는 프롬프트가 아니라 사전으로 고친다.** 치환 규칙(`talkloft dict add --match 쿠버네티스 --to Kubernetes`, 또는 변경안의 `dictionary.replacements`)이나 STT 용어 목록(`dictionary.vocabulary`). Whisper 모델은 STT 용어 목록을 받지 않는다(트레이스 `stt.params.vocabulary_len` 이 0) — Whisper 면 사전 치환 규칙으로 고친다.
    - STT 부터 다시 받아써 보려면 `talkloft replay <id> --from stt`(MCP `replay` 의 `from: "stt"`). 사용자가 `history.keep_recent_audio` 를 켠 뒤의 최근 발화만 오디오가 있고, 없으면 `skipped`(`no_audio`)다. 이 기능을 켜라고 권하지 않는다 — 오디오를 디스크에 남기는 것은 사용자가 정한다.
- **사전 치환 문제(잘못 바꿈)**: 그 치환 규칙을 고치는 변경안(같은 `match` 면 바뀐다).
- **LLM 단계 문제(말투·어미가 바뀜, 답변처럼 바뀜)**: 사용자 공통 지침(`rules.add`), 스타일 추가 규칙(`styles`), 프로필 지시문(`profiles.<id>.instructions`), 예시(`examples.add`, 트레이스에서 `talkloft examples add --from-trace <id> --output "..."`).
- 바꿀 수 있는 것은 사용자 층(공통 지침·스타일·예시·프로필 지시문·사전)뿐이다. 기본 템플릿·답변 금지 규칙·출력 검사·체인·모델 설정은 변경안으로 바꿀 수 없다(모르는 키는 오류).

## 하지 않는 것

- `talkloft settings import`·`talkloft settings undo` 를 쓰지 않는다. 사용자 층 변경은 `prompt propose` → 사용자 확인 → `prompt apply` 로만 한다. `settings import --yes` 는 사람이 쓰는 가져오기라 회귀 확인과 사용자 확인을 거치지 않는다.
- 사용자 확인 없이 `prompt apply`·`prompt rollback --yes`(MCP `confirm: true`)를 부르지 않는다.
- 비용 확인 없이 `--yes`(MCP `confirm_calls: true`)를 붙이지 않는다.
- 데이터 폴더의 DB 파일을 직접 고치지 않는다.
