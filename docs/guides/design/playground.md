# 플레이그라운드: 에이전트로 보정 과정 확인·조절 (D-17)

- 상태: 확정 (2026-10-10). 후속 기능이지만, 필요한 기록(트레이스)은 MVP 1단계부터 남긴다.
- 관련 결정: [D-17](../../adr/d-17-playground.md), [D-27 설정 저장](../../adr/d-27-settings-store.md), [D-10 저장소](storage.md), [D-12 정리 프롬프트](cleanup-prompt.md), [D-09 설정](config.md), [D-14 평가](evaluation.md)

LLM 정리 단계를 거치며 말투가 바뀌는 문제(예: "~거든요"가 "~입니다"로, 반말이 존댓말로)를 사용자가 자기 에이전트(Claude Code 등)와 함께 진단하고 고칠 수 있게 한다. 앱은 발화마다 "어떤 모델이 소리를 어떤 텍스트로 바꿨고, 어떤 프롬프트와 모델로 어떻게 보정됐는지"를 트레이스로 남기고, 이것을 CLI·MCP 서버·에이전트 스킬 세 가지 방법으로 연다. 에이전트는 트레이스를 읽고, 바꾼 프롬프트로 다시 돌려 보고, 사용자가 확인하면 프롬프트 지침을 고친다.

## 하는 일

| 단계 | 사용자가 에이전트에게 하는 말 (예) | 쓰는 기능 |
| --- | --- | --- |
| 찾기 | "최근에 말투가 바뀐 받아쓰기 보여 줘" | 트레이스 목록 (말투 변화 필터) |
| 확인 | "이거 어떤 모델이 어떻게 바꾼 거야?" | 트레이스 상세: STT 모델·원문, 사전 치환, LLM 모델·전체 프롬프트·원본 응답, 출력 검사, 최종 결과 |
| 실험 | "어미는 건드리지 말라고 하면 어떻게 나와?" | 다시 돌리기: 프롬프트·모델·스타일을 바꿔 같은 트레이스를 재처리 (부작용 없음) |
| 비교 | "최근 20개로 지금 설정이랑 비교해 줘" | 여러 트레이스·여러 변형을 한 번에 돌려 표로 비교 |
| 적용 | "좋아, 그걸로 바꿔" | 프롬프트 지침 수정 → 회귀 확인 → 사용자 확인 → 적용 (버전 기록) |
| 되돌리기 | "어제 바꾼 거 되돌려" | 프롬프트 버전 이력과 롤백 |

## 전체 구조

```mermaid
flowchart LR
    subgraph agent[사용자의 에이전트]
        a["Claude Code · Cursor · 기타<br/>+ talkloft 스킬"]
    end
    subgraph tl[talkloft]
        cli["talkloft CLI<br/>(JSON 출력)"]
        mcp["talkloft mcp<br/>(stdio MCP 서버)"]
        pg["playground 서비스<br/>(core 크레이트)"]
        db[("SQLite<br/>트레이스·프롬프트 버전")]
        cfg[("설정 DB<br/>프롬프트 사용자 층 · 프로필 · 사전")]
        app["데스크톱 앱<br/>(설정 DB 변경 감지 → 다음 발화부터 적용)"]
    end
    a -- 명령 실행 --> cli
    a -- MCP 도구 호출 --> mcp
    cli --> pg
    mcp --> pg
    pg --> db
    pg --> cfg
    cfg --> app
    app --> db
```

- 기능 구현은 core 크레이트의 `playground` 서비스 하나다. CLI와 MCP 서버는 같은 서비스를 다른 방식으로 노출하는 얇은 껍데기다.
- CLI와 MCP 서버는 `talkloft` CLI 실행 파일의 하위 명령이다. 데스크톱 앱(`talkloft-app`)과는 실행 파일을 나눈다(Windows GUI 앱은 콘솔 출력이 없어서, [D-21](workspace.md#실행-파일)). 평가 도구도 `talkloft eval`로 합친다.
- 앱이 꺼져 있어도 동작한다. 기록 DB와 설정 DB는 WAL 모드라 앱이 쓰는 중에도 읽을 수 있다. CLI가 설정 DB에 쓴 변경은 앱이 켜져 있으면 2초 안에 알아채 다음 발화부터 적용한다([설정](config.md) 「다른 프로세스가 쓴 변경」).
- 다시 돌리기는 앱과 같은 제공자 설정과 API 키(OS 보안 저장소)를 쓴다.

## 트레이스: 무엇을 남기나

받아쓰기 한 번의 전 과정을 재현할 수 있을 만큼 남긴다. MVP 1단계부터 기록한다(D-10 확장, 아래 "저장소 변경").

| 단계 | 남기는 것 |
| --- | --- |
| 입력 | 앱 ID, 프로필, 입력 장치, 녹음 길이, (선택) 최근 오디오 |
| STT | 제공자·모델·양자화·장치, 언어, 실제로 넘긴 용어 목록, 조각별 문맥 프롬프트와 결과·시간, 이어 붙인 원문 |
| 사전 치환 | 적용된 규칙 목록(어떤 `match`가 무엇으로 바뀌었는지), 치환 후 텍스트 |
| LLM | 시도한 제공자 순서와 각 결과(성공·타임아웃·출력 검사 실패), 모델, 요청 매개변수, 프롬프트 버전, few-shot 예시 ID, 원본 응답, 출력 검사 결과 |
| 결과 | 최종 텍스트, 입력 상태, 단계별 지연, 토큰 수, 말투 변화 표시, 이후 사용자 수정 |

### 말투 변화 감지

말투가 바뀐 발화를 찾을 수 있도록, 기록할 때 사전 치환 후 텍스트(LLM 입력)와 최종 텍스트의 문장 끝을 비교한다.

- 문장마다 종결 어미로 말투 등급을 분류한다: 합쇼체(-습니다, -습니까), 해요체(-요), 해체(반말, -어/-아/-지/-거든 등), 판단 불가.
    - 문장은 `.?!…。`와 줄바꿈으로 나눈다. 문장부호는 뒤가 공백이거나 끝일 때만 끊는다(`3.5`). 닫는 따옴표·괄호는 앞 문장에 붙인다.
    - 마지막 어절에서 끝 문장부호·기호와 자모만의 어절("ㅋㅋ")을 건너뛰고, 끝에서 이어진 한글 음절로 판단한다. 영어·숫자로 끝나면 판단 불가다.
    - 해라체(`-다`)는 해체에 넣는다. 받침 없는 ㅐ·ㅓ·ㅕ·ㅘ·ㅙ·ㅝ로 끝나면 해체로 읽으므로 같은 모양의 명사("사과", "에러")도 해체로 읽힌다.
- 입력과 결과의 등급 분포가 다르면 `tone_shift`에 변화(예: `haeyo→hapsyo`)를 남긴다. 분포는 개수가 아니라 판단 가능한 문장의 비율로 비교한다(문장이 나뉘거나 합쳐져도 말투가 같으면 변화가 아니다). 비율이 다르면 「가장 많이 줄어든 등급→가장 많이 늘어난 등급」이고, 한쪽이 전부 판단 불가면 `unknown→…` 또는 `…→unknown`이다.
- 종결 어미 자체가 바뀐 문장 수(`ending_changes`)도 함께 남긴다("~거든요" → "~요"처럼 등급은 같아도 말맛이 바뀐 경우). 양쪽 어미 묶음에서 짝이 없는 어미 수 중 작은 쪽이라, 문장이 나뉘거나 빠진 것은 세지 않고 바뀐 것만 센다.
- `tone_shift`·`ending_changes`는 LLM이 결과를 냈을 때만 채운다(`raw`로 끝나거나 LLM을 건너뛰면 NULL).
- 규칙 기반 근사치다. 에이전트가 후보를 좁히는 데 쓰고, 판단은 트레이스 원문을 보고 한다.
- 이 지표는 평가 세트(D-14)에도 추가한다: "말투 등급 유지율"과 "종결 어미 유지율". 정의는 [평가](evaluation.md) 「지표」에 있고, 분류는 이 절과 같은 core 함수(`talkloft_core::tone`)를 쓴다.

### 최근 오디오 보관 (선택)

STT 단계까지 다시 돌려 보려면 오디오가 필요하다. D-10은 오디오를 저장하지 않는 것이 원칙이므로, 다음 조건으로만 예외를 둔다.

- `history.keep_recent_audio`를 켰을 때만, 최근 N개(기본 20)를 최대 M시간(기본 24) 동안 로컬 데이터 폴더에 보관한다. 기본값은 꺼짐.
- 오래된 것부터 지우고, `talkloft traces purge-audio`로 즉시 모두 지울 수 있다.
- 오디오가 없는 트레이스도 LLM 단계 다시 돌리기는 된다(사전 치환 후 텍스트에서 시작).

## 프롬프트 구조: 사용자별 층

정리 프롬프트(D-12)를 "앱이 제공하는 기본 층 + 사용자 층"으로 나눈다. 사용자와 에이전트는 사용자 층만 고친다. 앱이 업데이트되어 기본 템플릿이 좋아져도 사용자 지침은 그대로 얹힌다.

| 층 | 위치 | 내용 | 수정 |
| --- | --- | --- | --- |
| 기본 템플릿 | 앱 내장, 버전 있음 | 공통 규칙, 한국어 규칙, 출력 요구, 답변 금지 | 읽기 전용 |
| 기본 스타일 | 앱 내장 | `minimal`, `casual`, `polished` 규칙 | 읽기 전용 (덮어쓰기는 사용자 층에서) |
| 사용자 공통 지침 | 설정 DB(`prompts/rules.md` 몫) | 내 말투 규칙 (예: "종결 어미를 바꾸지 말 것", "'~거든요'는 그대로") | 사용자·에이전트 |
| 사용자 스타일 | 설정 DB(`prompts/styles.yaml` 몫) | 기본 스타일에 규칙 추가, 또는 새 스타일 정의 | 사용자·에이전트 |
| 사용자 예시 | 설정 DB(`prompts/examples.yaml` 몫) | 스타일·프로필별 입력→출력 예시 | 사용자·에이전트 (트레이스에서 만들기 가능) |
| 프로필 지시문 | 프로필의 `llm.instructions` | 프로필별 지시 | 사용자·에이전트 |
| 사전 | 설정 DB(사전 몫) | 용어 목록, 치환 규칙 | 사용자·에이전트 |

사용자 층은 설정 DB에 있고, 사람은 YAML로 내보내 고친 뒤 가져온다([설정](config.md) 「YAML 가져오기·내보내기」). 아래 YAML은 그 가져오기·내보내기 형식이다.

조립 순서는 기본 템플릿의 `{STYLE_RULES}` 자리에 "기본 스타일 → 사용자 스타일 추가 규칙", `<RULES>` 끝에 "사용자 공통 지침", `{PROFILE_INSTRUCTIONS}`에 프로필 지시문, `{EXAMPLES}`에 "고정 예시 → 스타일 예시 → 사용자 예시"다. (7단계) 수정 로그 few-shot은 system이 아니라 user/assistant 메시지 쌍으로 간다([정리 프롬프트](cleanup-prompt.md) 「few-shot」).

- `prompts/styles.yaml`: 내장 스타일 이름에 `base`를 쓰면 오류다. 새 스타일의 `base`는 내장 스타일만 쓸 수 있고 생략할 수 있다(생략하면 `minimal`).
- `prompts/examples.yaml`: 빈 `id`와 겹치는 `id`는 오류다. `scope`의 스타일·프로필이 없으면 경고하고 그 예시는 쓰지 않는다.

```yaml
# prompts/styles.yaml
version: 1
styles:
  casual:                      # 기본 스타일에 규칙 추가
    extra_rules:
      - Keep every sentence ending exactly as spoken (e.g. ~거든요, ~잖아, ~더라고요).
  terse_ko:                    # 새 스타일
    base: minimal
    extra_rules:
      - Do not add periods to sentences shorter than 5 words.
```

```yaml
# prompts/examples.yaml
version: 1
examples:
  - id: ex-01HZX...            # 트레이스에서 만든 경우 원래 발화 ID를 source에 기록
    scope: { style: casual }   # 또는 { profile: messenger }
    input: "아 그거 내가 어제 고쳤거든 음 확인해 봐"
    output: "아 그거 내가 어제 고쳤거든. 확인해 봐."
    source: utterance/01HZX...
```

각 사용자의 지침은 자기 설정 DB에만 있다. 다른 사람과 나누려면 `talkloft prompt export`로 사용자 층 전체를 파일 하나(프롬프트 팩)로 내보내고, 받는 쪽은 `talkloft prompt import`로 미리보기 후 자기 사용자 층에 합친다. 2단계에서는 이 파일들이 기기 간 동기화 대상이 된다.

## 프롬프트 버전

- 사용자 층 파일이 바뀔 때마다 조립된 system 프롬프트 전체의 해시로 버전을 만든다(`sha256:<hex>`). 내용과 각 층의 원본을 `prompt_version` 테이블에 한 번만 저장하고, 트레이스는 버전 ID만 가리킨다.
- 버전 행은 그 버전을 쓴 발화를 기록할 때 같은 작업에서 발화보다 먼저 저장한다(`utterance.prompt_version_id`의 외래 키). 같은 ID면 다시 쓰지 않는다. 그래서 system이 같은 두 프로필은 버전 행 하나를 같이 쓰고, 그 행의 `layers_json`은 그 버전을 처음 만든 층의 원본이다.
- 에이전트를 통해 적용한 변경은 바꾸기 전 값을 설정 DB의 변경 기록에 남긴다([설정](config.md) 「되돌리기」). `talkloft prompt history`는 프롬프트 버전과 그 버전을 만든 변경 기록 ID를 함께 보이고, `talkloft prompt rollback <변경 기록 ID>`가 그 기록을 되돌린다.
- 사람이 가져오기로 고친 경우도 다음 발화에서 조립된 프롬프트가 바뀌어 버전이 생긴다. 가져오기와 에이전트 적용이 같은 이력에 남는다.
- 앱이 발화를 기록할 때 새 버전의 `source`는 사용자 층(공통 지침·스타일·예시·프로필 지시문)이 모두 비어 있으면 `app_update`, 하나라도 있으면 `user_edit`다. 앱은 프롬프트가 바뀐 이유를 모르므로, 에이전트 적용·되돌리기로 생긴 버전도 앱이 처음 쓰면 `user_edit`로 남는다.

## CLI

모든 명령은 `--json`으로 기계가 읽을 형식을 낸다. 에이전트는 이 출력을 읽는다. 명령이 실패하면 `--json`이어도 표준 출력은 비우고, 오류는 표준 오류에 쓰며 종료 코드는 0이 아니다. 읽는 쪽이 표준 출력을 먼저 닫으면(`| head`) 남은 출력을 버리고 종료 코드 0으로 끝난다.

| 명령 | 하는 일 | 부작용 |
| --- | --- | --- |
| `talkloft traces list [--since 1d] [--profile messenger] [--tone-changed] [--fallback] [--corrected] [--limit 20]` | 트레이스 목록 | 없음 |
| `talkloft traces show <id> [--prompt]` | 단계별 상세. `--prompt`면 LLM에 보낸 요청을 프롬프트 버전(system 텍스트·층), LLM 입력, 요청 매개변수, few-shot ID로 재구성해 포함(요청 원본은 저장하지 않는다. few-shot 본문은 ID만 있어 7단계에서 다시 본다, D-29) | 없음 |
| `talkloft traces diff <id>` | 원문 → 치환 → 최종 → (있으면) 수정, 단어 단위 차이와 말투 변화. 없는 단계는 빠진다. 말투를 재지 않은 발화(LLM 단계를 지나지 않음)는 바뀐 종결 어미를 「재지 않음」으로 보인다 | 없음 |
| `talkloft prompt show [--profile id] [--layers]` | 지금 적용되는 프롬프트, 층별 출처 | 없음 |
| `talkloft replay <id...> [--llm provider] [--model m] [--style s] [--rules-file f] [--instructions "..."] [--from stt\|replace\|llm]` | 바꾼 설정으로 다시 돌려 원래 결과와 비교 | 없음 (API 호출 비용만) |
| `talkloft compare --traces <query> --variant a.yaml --variant b.yaml` | 여러 변형 × 여러 트레이스 비교표 | 없음 |
| `talkloft prompt propose <patch.yaml>` | 사용자 층 변경안 검증 + 최근 트레이스로 미리보기 + 회귀 확인 | 없음. 제안 ID 반환 |
| `talkloft prompt apply <proposal-id>` | 제안 적용(설정의 쓰기 경로), 변경 기록, 버전 기록 | 설정 DB 변경 |
| `talkloft prompt history` / `rollback <변경 기록 ID>` | 이력(프롬프트 버전과 변경 기록 ID), 되돌리기. `prompt rollback`은 `talkloft settings undo`와 같은 되돌리기이고, 대상은 에이전트 적용(`agent_apply`) 기록뿐이다 | 롤백은 설정 DB 변경 |
| `talkloft examples add --from-trace <id> --output "..." [--scope ...]` | 트레이스로 예시 추가 (propose/apply 거침) | 적용 시 변경 |
| `talkloft dict add --match ... --to ...` | 사전 규칙 추가 (propose/apply 거침) | 적용 시 변경 |
| `talkloft prompt export` / `import <file>` | 프롬프트 팩 내보내기·가져오기 (가져오기는 propose 거침) | 가져오기 적용 시 변경 |
| `talkloft eval ...` | 평가 세트 실행 (D-14의 채점 도구) | 없음 |

`traces`의 규칙:

- DB를 읽기 전용으로 연다([저장소](storage.md) 「운영」). 톰스톤인 발화는 목록에서 빠지고 `show`·`diff`도 거부한다. WAL DB는 읽기만 해도 같은 폴더에 `-shm` 파일을 만들어야 해서, 쓰기 권한이 없는 폴더의 DB는 열지 못한다. 이때 SQLite의 「쓰려 했다」 오류 대신 폴더에 쓰기 권한이 없다는 것과, 쓸 수 있는 폴더로 DB를(`-wal`이 있으면 함께) 복사해 `--db`로 주라고 알린다.
- `--tone-changed`: `tone_shift`가 있거나 `ending_changes`가 0보다 크다(등급은 같아도 어미가 바뀐 경우 포함).
- `--fallback`: 셋 중 하나다. `llm_skipped_reason`이 `fallback_`으로 시작한다. `llm_attempts_json`에 `ok`도 `cancelled`도 아닌 시도가 있다(`skipped_budget` 포함). `stt_params_json.failed_attempts`에 `cancelled`가 아닌 시도가 있다. 사용자 취소는 폴백으로 세지 않는다.
- `--limit`은 거른 뒤에 자른다(기본 20).
- 시각은 UTC로 보인다(사람용 출력 머리글에 「(UTC)」).

변경안(`patch.yaml`)은 사용자 층만 대상으로 한다.

```yaml
# 예: 말투 보존 지침 추가 + 메신저 지시문 수정
rules:
  add: ["Never change sentence-final endings (종결 어미); keep the speaker's politeness level and nuance."]
profiles:
  messenger:
    instructions: |
      반말과 존댓말을 섞어 써도 그대로 둘 것.
examples:
  add:
    - from_trace: 01HZX...
      output: "아 그거 내가 어제 고쳤거든. 확인해 봐."
      scope: { profile: messenger }
```

## MCP 서버

`talkloft mcp`는 stdio로 동작하는 로컬 MCP 서버다. 네트워크 포트를 열지 않는다. 에이전트 설정 예:

```json
{ "mcpServers": { "talkloft": { "command": "talkloft", "args": ["mcp"] } } }
```

| 도구 | 대응 CLI | 종류 |
| --- | --- | --- |
| `list_traces` | `traces list` | 읽기 |
| `get_trace` | `traces show` | 읽기 |
| `diff_trace` | `traces diff` | 읽기 |
| `get_prompt` | `prompt show` | 읽기 |
| `replay` | `replay` | 실험 (부작용 없음) |
| `compare_variants` | `compare` | 실험 |
| `propose_prompt_change` | `prompt propose` | 실험 (제안만 만듦) |
| `apply_prompt_change` | `prompt apply` | 쓰기, `confirm: true` 필요 |
| `rollback_prompt` | `prompt rollback` | 쓰기, `confirm: true` 필요 |
| `list_prompt_history` | `prompt history` | 읽기 |

리소스로 `talkloft://prompt/effective/{profile}`(지금 프롬프트)와 `talkloft://trace/{id}`를 노출해, 도구 호출 없이 에이전트 문맥에 붙일 수 있게 한다.

## 에이전트 스킬

`talkloft skill install`이 에이전트용 스킬 패키지(`SKILL.md` + 예시)를 설치한다. 기본 대상은 Claude Code(`~/.claude/skills/talkloft-tuning/`)이고, `--target <dir>`로 다른 에이전트의 스킬·지침 폴더에 둘 수 있다. 스킬은 CLI를 쓰는 방법과 아래 작업 순서를 담는다. MCP 서버를 연결한 에이전트는 같은 순서를 MCP 도구로 따른다.

1. 사용자가 불만인 결과를 찾는다(`traces list --tone-changed` 또는 사용자가 지목한 발화).
2. 트레이스를 열어 어느 단계에서 바뀌었는지 확인한다. STT 오류인지, 사전 치환인지, LLM 보정인지 구분해 사용자에게 설명한다.
3. LLM 단계라면 원인이 되는 층(기본 스타일 규칙, 사용자 지침, 예시, 모델)을 짚는다.
4. 가장 작은 변경안을 만들고 `replay`로 문제 트레이스와 최근 정상 트레이스 몇 개에 돌려 본다.
5. 원래 결과와 새 결과의 차이, 회귀 확인 결과를 사용자에게 보여 준다.
6. 사용자가 확인하면 `prompt apply`. 확인 없이 적용하지 않는다.
7. 다음 며칠간 `traces list --since`로 효과를 확인하자고 안내한다.

STT 단계 문제(용어 오인식)는 프롬프트가 아니라 사전 규칙이나 STT 용어 목록으로 고치도록 스킬에 적는다. Whisper 모델은 STT 용어 목록을 받지 않으므로(D-39, 트레이스의 `vocabulary_len`이 0) 사전 치환 규칙으로 고친다.

스킬은 `talkloft settings import`·`undo`를 쓰지 않는다. 사용자 층 변경은 `prompt propose`/`apply`로만 한다. `settings import --yes`는 사람이 쓰는 가져오기라 회귀 확인과 사용자 확인(아래 「안전장치」)을 거치지 않기 때문이다.

## 안전장치

- 쓰기는 사용자 층(설정 DB의 프롬프트 몫, 프로필 지시문, 사전)만 대상으로 하고, 반드시 `propose` → 사용자 확인 → `apply` 순서를 거친다. MCP 쓰기 도구는 `confirm: true` 없이는 거부한다.
- `propose`는 자동 회귀 확인을 한다.
    - 최근 트레이스 K개(기본 20)와, 있으면 평가 세트 `dev`에서 답변 함정 범주(D-14)를 다시 돌린다.
    - 출력 검사 실패, 답변·요약으로 보이는 결과, 말투 등급 유지율, 영어 용어 정확도를 변경 전과 비교한다.
    - 답변·요약이 늘거나 용어 정확도가 떨어지면 제안에 경고를 붙이고, `apply`는 `--force` 없이는 거부한다.
- 사용자 지침이 기본 템플릿의 답변 금지 규칙을 끌 수는 없다. 사용자 층은 기본 규칙 뒤에 "추가"만 된다.
- 프라이버시: 트레이스에는 받아쓴 모든 내용이 들어 있다. 에이전트에 연결하면 에이전트가 쓰는 모델 제공자에게 그 내용이 전달된다. 연결 안내와 `talkloft mcp` 첫 실행 때 이 점을 알린다. `--redact`를 주면 트레이스 본문 대신 길이·차이 위치만 보낸다.
- 다시 돌리기의 API 비용: `replay`·`compare`·`propose`는 실행 전 예상 호출 수를 보여 주고, 한 번에 100회를 넘으면 `--yes`를 요구한다.

## 저장소 변경 (D-10 확장)

MVP 1단계부터 기록해야 나중에 플레이그라운드에서 볼 수 있으므로, 아래 열과 테이블은 1단계 스키마에 넣는다.

| 대상 | 추가 | 형식 | 설명 |
| --- | --- | --- | --- |
| `utterance` | `stt_params_json` | TEXT | `{model, revision, quant, sha256_prefix, device, language, vocabulary_len, vocabulary_hash, failed_attempts, vocabulary_echo_chunks, audio_error}`. 모델 출처([모델](models.md) 「기록과 재현」), 언어, 용어 목록은 길이와 해시(`fnv1a64:<16자리 hex>`)만. 용어 목록은 설정의 것이 아니라 모델·출처와 같이 마지막으로 성공한 조각의 제공자에게 실제로 실은 것이다(Whisper는 받지 않아 길이 0, D-39). 싣지 않았으면 `stt.use_vocabulary: false`일 때와 같은 값이다. `vocabulary_echo_chunks`는 STT가 용어 목록을 통째로 받아쓴 것을 제공자가 지운 조각 수다(D-43, 내용은 남기지 않는다). `failed_attempts`는 STT 체인에서 실패한 시도(`llm_attempts_json`과 같은 모양에 몇째 조각인지 `chunk`(0부터)를 더한다, D-55). 체인이 그 발화의 남은 조각에서 건너뛴 칸은 시도로 남지 않는다. `audio_error`는 녹음 중 오디오 입력이 끊겼을 때 `{kind: device\|stream, detail}`, 아니면 `null`이다(D-30). 남은 조각으로 입력해도 `status`는 입력 결과를 따르므로 끊긴 것은 여기에만 남는다 |
| `utterance` | `chunks_json` 확장 | TEXT | 조각별 문맥 프롬프트·제공자·모델 추가([저장소](storage.md) 「`utterance`」) |
| `utterance` | `dictionary_hits_json` | TEXT | 적용된 치환 규칙과 위치 `{match, to, start, end, from}` 배열. 위치는 STT 원문의 글자 단위이고, 살린 조사는 범위 밖이다 |
| `utterance` | `llm_attempts_json` | TEXT | 시도한 제공자별 `{provider, outcome, elapsed_ms, detail?}` 배열. `outcome`은 `ok`, `timeout`, `unavailable`, `auth`, `invalid_output`, `cancelled`, `skipped_budget`(예산이 끝나 부르지 못함). `detail`은 메타데이터(상태 코드, 출력 검사 항목·수치)만 |
| `utterance` | `prompt_version_id` | TEXT | 쓴 프롬프트 버전 |
| `utterance` | `fewshot_ids` | TEXT | 쓴 예시 ID 목록(JSON 배열) |
| `utterance` | `llm_params_json` | TEXT | 요청을 시도한 제공자마다 `{provider, params}` 배열(D-29). `params`는 그 제공자가 요청 본문에 실은 매개변수이고(내용·`model` 제외), 이름은 API 이름 그대로다(`temperature`, `max_tokens`, `stream`, `output_config`, `reasoning_effort`). 거부하는 모델이라 보내지 않은 `temperature`는 없다. 예산으로 건너뛰었거나 요청을 만들지 않은 제공자(키 없음)는 빠진다. 연결 실패·연결 전 시간 초과처럼 본문이 서버에 닿지 않은 시도도 실으려던 값이 남는다 |
| `utterance` | `llm_raw_output` | TEXT | 출력 검사 전 원본 응답. `raw`로 끝났으면 마지막으로 검사에 걸린 응답 |
| `utterance` | `guard_json` | TEXT | 출력 검사까지 간 응답마다 항목별 값과 결과([정리 프롬프트](cleanup-prompt.md) 「출력 검사」) |
| `utterance` | `tone_shift`, `ending_changes` | TEXT, INTEGER | 말투 변화 표시 |
| `utterance` | `audio_path` | TEXT | 최근 오디오 보관이 켜진 경우만 |
| 새 테이블 `prompt_version` | `id`(해시), `created_at`, `base_version`, `system_text`, `layers_json`, `source`(`app_update`, `user_edit`, `agent_apply`, `rollback`) + `device_id`, `updated_at`, `deleted_at` | TEXT(시각은 INTEGER) | 프롬프트 버전 |
| 새 테이블 `prompt_proposal` | `id`, `created_at`, `patch_json`, `preview_json`, `status`(`open`, `applied`, `discarded`) + `device_id`, `updated_at`, `deleted_at` | TEXT(시각은 INTEGER) | 제안과 미리보기 결과 |

두 새 테이블의 `device_id`·`updated_at`·`deleted_at`은 모든 행에 두는 규칙(구현 안내 규칙 14)에 맞춘 열이다. `prompt_version.id`는 그 규칙의 ULID 예외다.

`replay`·`compare` 결과는 DB에 넣지 않고 데이터 폴더의 `playground/runs/`에 JSONL로 남긴다. 기록이 실제 사용 데이터와 섞이지 않게 하기 위해서다.

## 로드맵

| 시점 | 내용 |
| --- | --- |
| MVP 1단계 | 트레이스 열과 `prompt_version` 기록, 말투 변화 표시. `talkloft` CLI에 `eval`, `traces list/show/diff` (읽기 전용) |
| MVP 3단계 (LLM 정리) | 프롬프트 층 구조(설정 DB의 사용자 층, 가져오기·내보내기는 `prompts/`), `prompt show`, `replay` — 프롬프트 튜닝에 바로 쓴다 |
| 후속 8단계 (플레이그라운드) | `compare`, `propose/apply/rollback`, 예시·사전 추가, MCP 서버, 에이전트 스킬, 프롬프트 팩, 최근 오디오 보관 |
