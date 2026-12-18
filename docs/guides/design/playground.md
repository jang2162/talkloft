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
- 서비스는 네트워크와 파일을 모른다(규칙 1). 트레이스 고르기, 실험 변형을 설정에 얹기, 지금 프롬프트 보기, 다시 돌리기의 계획(시작 텍스트·프로필·정리기)과 예상 호출 수, 실행, 결과 모양이 서비스 몫이다. LLM 체인은 서비스가 받는 trait(`LlmChains`)으로 runtime이 앱과 같은 `Assembly`로 만들어 넣고, 결과를 남길 자리도 trait(`RunSink`)으로 runtime이 `playground/runs/` 파일로 넣는다. 실행은 결과 자리를 반드시 받아 남기지 않고 끝나는 길이 없다.
- 서비스는 기록 DB를 읽기 전용 연결(`ReadOnlyStore`)로만 받고 설정은 값으로 받는다. 다시 돌리기가 기록 DB·설정 DB에 쓸 길이 타입에 없다. 설정 DB에 쓰는 것(`prompt apply`·`rollback`)은 runtime의 설정 쓰기 경로를 지난다(runtime `playground::apply_proposal`·`rollback`). 제안(`prompt propose`)은 서비스가 만든 값을 껍데기가 기록 DB의 `prompt_proposal`에 넣는다 — 그 연결(store `PlaygroundStore`)은 파일을 만들지 않고 판을 올리지 않으며, 쓰기 메서드가 제안과 프롬프트 버전뿐이다.
- MCP 서버(`talkloft-mcp`)는 core만 의존한다. 설정 DB 쓰기(runtime)·평가 채점(eval)·실행 재료(키를 읽는 체인, `playground/runs/`)를 직접 부를 수 없으므로 도구 실행은 trait(`Backend`)으로 받고, CLI가 CLI 명령과 같은 함수로 구현한다. 그래서 도구 결과는 그 명령의 `--json`과 같은 값이다. 트레이스 보기의 JSON(`traces list·show·diff`)은 core `playground::trace_view`가 만든다.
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
- 무엇을: VAD 를 거치지 않은 녹음 전체(16 kHz 모노). 다시 돌릴 때 지금 VAD 설정으로 다시 자른다(`retry_last`와 같다). VAD 가 자른 조각만 두면 VAD 앞에서 생긴 문제(말소리 앞의 짧은 소리 조각 등)를 다시 볼 수 없다.
- 자리와 형식: 데이터 폴더의 `audio/recent/<발화 ULID>.wav`, 32비트 float WAV(엔진에 넣는 값 그대로). `utterance.audio_path`는 데이터 폴더 기준 상대 경로(`audio/recent/<ULID>.wav`)다. 이 꼴이 아닌 `audio_path`는 읽지 않는다. 디버그용 `keep_audio`(`audio/`)와 폴더를 나눠, 정리·`purge-audio`가 그쪽을 건드리지 않는다. 암호화하지 않는다(로컬 DB처럼 OS 디스크 암호화에 맡긴다, D-10). unix 에서 폴더 0700, 파일 0600이다. 오디오를 디스크에 쓰는 코드는 runtime `recent_audio` 하나다.
- 무엇을 남기나: 녹음 중에 취소하지 않은 발화(받아쓰기·맥락·명령 방식, STT 실패·무음 포함). 녹음을 시작할 때의 설정과 기록 직전의 지금 설정이 둘 다 켜져 있을 때만 쓴다(녹음 중이나 미리보기 패널이 열린 동안 끄면 쓰지 않는다). 기록 직전에 쓰고, 쓰기에 성공해야 `audio_path`를 채운다(실패는 로그에 발화 ID와 오류만). `retry_last`의 새 행은 같은 녹음을 제 ID로 한 번 더 남긴다. 다시 말하기(D-61)는 새 행이 아니라 남기지 않는다.
- 지우는 규칙: 꺼져 있으면 남은 것을 모두 지운다. 켜져 있으면 ① 기록을 지운(톰스톤) 발화의 것 ② 녹음을 시작한 때(파일 이름의 ULID)부터 M시간이 지난 것 ③ 새것부터 N개 밖의 것을 지운다. 행이 없는 파일(보존 기간 정리로 행을 실제로 지움)은 쓴 지 5분이 지났을 때 지운다(파일을 쓴 뒤 행을 기록하기 전에 끼어든 정리가 방금 쓴 파일을 지우지 않게. 쓴 시각이 지금보다 뒤면 방금 쓴 것으로 본다). 지우려던 파일이 이미 없으면(두 정리가 겹침) 지운 것으로 센다. 앱이 시작할 때·1분마다·보관한 뒤 정리한다. 앱이 꺼져 있는 동안은 지우지 않는다(다음 시작이나 `purge-audio`).
- `purge-audio`는 기록 DB를 열지 않고 파일만 지운다. 기록의 `audio_path`는 남고, 다시 돌리기는 파일이 없는 트레이스를 `no_audio`로 건너뛴다.
- 설정 화면에는 칸이 없다(「기록」 묶음은 화면 없는 설정, [설정](config.md) 「1단계 설정 화면」). 내보내 고친 뒤 가져온다.

## 프롬프트 구조: 사용자별 층

정리 프롬프트(D-12)를 "앱이 제공하는 기본 층 + 사용자 층"으로 나눈다. 사용자와 에이전트는 사용자 층만 고친다. 앱이 업데이트되어 기본 템플릿이 좋아져도 사용자 지침은 그대로 얹힌다.

| 층 | 위치 | 내용 | 수정 |
| --- | --- | --- | --- |
| 기본 템플릿 | 앱 내장, 버전 있음 | 공통 규칙, 출력 요구, 답변 금지 | 읽기 전용 |
| 언어 층 | 주 언어 팩(앱 내장 또는 가져온 팩, [D-76](../../adr/d-76-language-packs.md)) | 언어 규칙(지금의 한국어 규칙), 언어별 스타일 줄, 고정·스타일 예시 | 읽기 전용 (팩을 고쳐 기여하거나 파일로 가져옴) |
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

각 사용자의 지침은 자기 설정 DB에만 있다. 다른 사람과 나누려면 `talkloft prompt export`로 사용자 층 전체를 파일 하나(프롬프트 팩)로 내보내고, 받는 쪽은 `talkloft prompt import`로 미리보기 후 자기 사용자 층에 합친다. 2단계에서는 이 파일들이 기기 간 동기화 대상이 된다. 프롬프트 팩은 받아쓰기 언어의 언어 팩([D-76](../../adr/d-76-language-packs.md))과 다르다 — 프롬프트 팩은 한 사람의 사용자 층을 나누는 파일이고, 언어 팩은 기본 층 쪽의 읽기 전용 언어 층이다.

## 프롬프트 버전

- 사용자 층 파일이 바뀔 때마다 조립된 system 프롬프트 전체의 해시로 버전을 만든다(`sha256:<hex>`). 내용과 각 층의 원본을 `prompt_version` 테이블에 한 번만 저장하고, 트레이스는 버전 ID만 가리킨다.
- 버전 행은 그 버전을 쓴 발화를 기록할 때 같은 작업에서 발화보다 먼저 저장한다(`utterance.prompt_version_id`의 외래 키). 같은 ID면 다시 쓰지 않는다. 그래서 system이 같은 두 프로필은 버전 행 하나를 같이 쓰고, 그 행의 `layers_json`은 그 버전을 처음 만든 층의 원본이다.
- 에이전트를 통해 적용한 변경은 바꾸기 전 값을 설정 DB의 변경 기록에 남긴다([설정](config.md) 「되돌리기」). `talkloft prompt history`는 프롬프트 버전과 그 버전을 만든 변경 기록 ID를 함께 보이고, `talkloft prompt rollback <변경 기록 ID>`가 그 기록을 되돌린다.
- 사람이 가져오기로 고친 경우도 다음 발화에서 조립된 프롬프트가 바뀌어 버전이 생긴다. 가져오기와 에이전트 적용이 같은 이력에 남는다.
- 앱이 발화를 기록할 때 새 버전의 `source`는 사용자 층(공통 지침·스타일·예시·프로필 지시문)이 모두 비어 있으면 `app_update`, 하나라도 있으면 `user_edit`다. 앱은 프롬프트가 바뀐 이유를 모른다. 그래서 `prompt apply`·`prompt rollback`은 설정을 쓴 뒤 바뀐 버전(지금 설정의 모든 프로필과 프로필 없음 중 조립한 system이 바뀐 것)을 앱보다 먼저 출처 `agent_apply`·`rollback`으로 남긴다. 같은 ID면 다시 쓰지 않으므로 앱이 그 버전을 처음 써도 행은 그 출처로 남는다. 이미 있던 버전(예: 되돌려 예전 버전으로 돌아감)은 처음 출처 그대로다.

## CLI

모든 명령은 `--json`으로 기계가 읽을 형식을 낸다. 에이전트는 이 출력을 읽는다. 명령이 실패하면 `--json`이어도 표준 출력은 비우고, 오류는 표준 오류에 쓰며 종료 코드는 0이 아니다. 읽는 쪽이 표준 출력을 먼저 닫으면(`| head`) 남은 출력을 버리고 종료 코드 0으로 끝난다.

| 명령 | 하는 일 | 부작용 |
| --- | --- | --- |
| `talkloft traces list [--since 1d] [--profile messenger] [--tone-changed] [--fallback] [--corrected] [--limit 20]` | 트레이스 목록 | 없음 |
| `talkloft traces show <id> [--prompt]` | 단계별 상세. `--prompt`면 LLM에 보낸 요청을 프롬프트 버전(system 텍스트·층), LLM 입력, 요청 매개변수, few-shot ID로 재구성해 포함(요청 원본은 저장하지 않는다. few-shot 본문은 ID만 있어 7단계에서 다시 본다, D-29) | 없음 |
| `talkloft traces diff <id>` | 원문 → 치환 → 최종 → (있으면) 수정, 단어 단위 차이와 말투 변화. 없는 단계는 빠진다. 말투를 재지 않은 발화(LLM 단계를 지나지 않음)는 바뀐 종결 어미를 「재지 않음」으로 보인다 | 없음 |
| `talkloft traces purge-audio [--db <파일>]` | 보관된 최근 오디오를 지금 모두 지운다(기록 DB가 있는 폴더의 `audio/recent/`, 위 「최근 오디오 보관」) | 보관 오디오 파일 삭제 |
| `talkloft prompt show [--profile id] [--layers] [--pack <id·파일> [--mixed <코드,…>]]` | 지금 적용되는 프롬프트, 층별 출처. `--pack` 은 그 언어 팩으로 바꿔 조립한다(가져오지 않는다, D-76) | 없음 |
| `talkloft replay <id...> [--llm provider] [--model m] [--style s] [--rules-file f] [--instructions "..."] [--from stt\|replace\|llm] [--yes]` | 바꾼 설정으로 다시 돌려 원래 결과와 비교 | 없음 (API 호출 비용만) |
| `talkloft compare --traces <query> --variant a.yaml --variant b.yaml [--from replace\|llm] [--yes]` | 여러 변형 × 여러 트레이스 비교표 | 없음 |
| `talkloft prompt propose <patch.yaml> [--traces <query>] [--eval-manifest <파일>] [--yes]` | 사용자 층 변경안 검증 + 최근 트레이스·평가 세트 답변 함정으로 변경 전·후 다시 돌리기 + 회귀 확인 | 기록 DB의 `prompt_proposal` 한 행, `playground/runs/`. 제안 ID 반환 |
| `talkloft prompt apply <proposal-id> [--force]` | 제안 적용(설정의 쓰기 경로), 변경 기록(`agent_apply`), 버전 기록. 경고가 있는 제안은 `--force` 없이 거부 | 설정 DB 변경 |
| `talkloft prompt history [--limit N]` / `rollback <변경 기록 ID> [--yes]` | 이력(사용자 층 변경 기록과 그 제안·프롬프트 버전, 프롬프트 버전 목록), 되돌리기. `prompt rollback`은 `talkloft settings undo`와 같은 되돌리기이고(`--yes` 없이는 미리보기), 대상은 에이전트 적용(`agent_apply`) 기록뿐이다 | 롤백은 설정 DB 변경 |
| `talkloft examples add --from-trace <id> --output "..." [--scope style=<s>\|profile=<p>] [--id <id>]` | 트레이스로 예시 추가 제안 (propose 와 같은 길, 적용은 `prompt apply`) | `propose`와 같다 |
| `talkloft dict add --match ... --to ... [--regex] [--no-particles]` | 사전 치환 규칙 추가 제안 (같은 `match`면 바꿈) | `propose`와 같다 |
| `talkloft prompt export --output <파일>` / `import <file>` | 프롬프트 팩 내보내기·가져오기 (가져오기는 propose 거침) | 내보내기는 새 파일만, 가져오기는 `propose`와 같다 |
| `talkloft eval ...` | 평가 세트 실행 (D-14의 채점 도구) | 없음 |
| `talkloft stats [--since 30d\|YYYY-MM-DD] [--until …] [--by day\|profile\|app\|provider] [--profile id] [--app id] [--data-dir <폴더>]` | 사용 통계([통계](stats-dashboard.md) 「CLI와 MCP」) | 없음 |
| `talkloft mcp [--redact] [--data-dir <폴더>]` | stdio MCP 서버(아래 「MCP 서버」) | 도구에 따라 위 명령과 같다 |
| `talkloft skill install [--target <dir>] [--force]` | 에이전트 스킬 패키지 설치(아래 「에이전트 스킬」) | 대상 폴더에 패키지 파일만 |

`traces`의 규칙:

- DB를 읽기 전용으로 연다([저장소](storage.md) 「운영」). 톰스톤인 발화는 목록에서 빠지고 `show`·`diff`도 거부한다. WAL DB는 읽기만 해도 같은 폴더에 `-shm` 파일을 만들어야 해서, 쓰기 권한이 없는 폴더의 DB는 열지 못한다. 이때 SQLite의 「쓰려 했다」 오류 대신 폴더에 쓰기 권한이 없다는 것과, 쓸 수 있는 폴더로 DB를(`-wal`이 있으면 함께) 복사해 `--db`로 주라고 알린다.
- `--tone-changed`: `tone_shift`가 있거나 `ending_changes`가 0보다 크다(등급은 같아도 어미가 바뀐 경우 포함).
- `--fallback`: 셋 중 하나다. `llm_skipped_reason`이 `fallback_`으로 시작한다. `llm_attempts_json`에 `ok`도 `cancelled`도 아닌 시도가 있다(`skipped_budget` 포함). `stt_params_json.failed_attempts`에 `cancelled`가 아닌 시도가 있다. 사용자 취소는 폴백으로 세지 않는다.
- `--limit`은 거른 뒤에 자른다(기본 20).
- 시각은 UTC로 보인다(사람용 출력 머리글에 「(UTC)」).

`prompt show`·`replay`·`compare`의 규칙:

- `--data-dir`로 데이터 폴더를 받는다(없으면 이 OS 기본 위치). 설정 DB와 기록 DB를 읽기 전용으로 열고, 둘 중 하나가 없거나 읽지 못하면 실패한다 — 다른 설정(OS 기본값)으로 돌면 앱과 다른 결과를 앱의 결과처럼 보이게 된다.
- `prompt show`는 `--profile`이 없으면 맞는 앱이 없을 때 앱이 쓰는 프로필의 프롬프트다: `profiles.yaml`의 `default`가 켜진 프로필을 가리키면 그 프로필, 없거나 꺼졌으면 프로필 없음. 앱의 녹음 시작과 같은 판정(core `ProfileMatcher`)을 부른다. `--profile`로 고르면 켜지 않은 프로필도 보인다(켜기 전에 확인하는 데 쓴다). `--layers`는 조립 순서대로 층(`base_template`·`language`(언어 층, 출처 `language_pack`, D-76)·`base_style`·`user_style`·`user_rules`·`vocabulary`·`profile_instructions`·`builtin_examples`·`user_examples`)과 출처(앱 내장 `builtin` 또는 설정 DB의 몫 이름 — `settings export --only`와 같은 이름)를 보인다.
- 다시 돌리기는 기록 당시 설정을 되살리지 않는다. 지금 설정에 변형을 얹은 설정으로 돈다(기록에는 프롬프트 버전 ID와 매개변수만 있고 그때의 설정 전체는 없다). 같은 프롬프트였는지는 결과의 `prompt_version_id`로 본다. 조립·출력 검사·건너뛰기·체인 폴백은 앱의 받아쓰기와 같은 core 함수다. 발화 예산은 실행마다 그 실행을 시작한 순간부터 잰다.
- `--from`은 기본 `llm`이다. `llm`은 트레이스의 치환 후 텍스트(그때의 LLM 입력)로 LLM 단계만, `replace`는 STT 원문에 지금(변형을 얹은) 사전 치환을 적용한 뒤 LLM, `stt`는 보관된 오디오(위 「최근 오디오 보관」)를 지금 VAD 설정으로 다시 잘라 변형을 얹은 설정의 STT(프로필의 STT 경로·언어·용어, 앱의 녹음 시작과 같다)로 받아쓴 뒤 지금 사전 치환과 LLM 이다. 변형에는 STT 키가 없어 STT 는 지금 설정의 것이다. 맥락·명령 방식 트레이스는 저장된 선택 텍스트에서 STT 용어를 다시 뽑아 용어 목록 앞에 둔다(그 수도 요청에 싣는다, D-65). 오디오가 없는 트레이스(`audio_path` 없음, 지워짐)는 `skipped`(`no_audio`)이고 표준 오류·결과의 경고에 그 수를 알린다. 파일을 읽지 못하면 `skipped`(`audio_unreadable`)다. 다시 받아쓴 것은 결과의 `stt`(텍스트·상태·조각·용어 수·덤프를 지운 조각 수·실패한 시도·STT에 보내지 않은 약한 조각(D-67))에, 기록의 STT 원문은 `original.raw_text`에 실린다. `stt`는 `replay`만 받는다 — `compare`는 거부한다(변형이 STT 를 바꾸지 않아 변형마다 같은 받아쓰기를 되풀이한다). 예상 호출 수는 받아쓰기 전이라 오디오가 있는 실행을 모두 LLM 까지 가는 것으로 센다. 전사가 이어지지 않은 트레이스(치환 후 텍스트 없음, `--from stt`면 다시 받아쓴 것이 실패·빈 것)는 어느 쪽이든 다시 돌리지 않고 `skipped`(`no_input`)로 남는다.
- 프로필은 트레이스의 `profile_id`를 지금 설정에서 찾는다. 기록이 프로필 없음이면 앱처럼 프로필 없음, 그 프로필을 지웠으면 프로필 없음으로 돌고 결과에 `profile_missing: true`를 단다. 없는 발화 ID·톰스톤은 명령 실패다.
- 변형: `replay`의 `--llm`(체인을 그 제공자 하나로)·`--model`(`--llm`과 함께, 그 제공자의 모델)·`--style`·`--rules-file`(사용자 공통 지침 전체를 파일 내용으로)·`--instructions`(프로필 지시문)는 변형 하나다. `compare --variant`는 같은 것을 YAML 맵으로 쓴다: `name`(없으면 파일 이름에서 확장자 뺀 것), `llm`(문자열 하나나 목록), `model`(`llm`이 한 칸일 때만), `style`, `rules`(공통 지침 전체를 바꿈), `rules_add`(공통 지침 끝에 `- …` 줄을 더함), `instructions`. 모르는 키·없는 제공자·없는 스타일은 오류다. 모르는 키·타입 오류·문법 오류에는 설정 YAML과 같이 파일·줄·열·키 경로가 붙는다. 빈 파일은 지금 설정 그대로다. 변형은 사용자 층과 체인·모델만 바꾸고 조립은 앱과 같으므로 사용자 층은 기본 규칙 뒤에만 붙는다(규칙 9).
- `compare --traces <query>`: 쉼표로 나눈 항목이다. 항목은 발화 ID(ULID)이거나 `traces list`와 같은 거르기(`since=1d`, `profile=<id>`, `limit=N`, `tone-changed`, `fallback`, `corrected`)다. ID와 거르기를 섞지 않는다. 빈 문자열은 최근 20개다.
- 결과는 (트레이스 × 변형)마다 원래 기록(최종 텍스트·제공자·프롬프트 버전·말투 변화)과 다시 돌린 결과(종류 `llm`·`raw`·`skipped`·`cancelled`, 텍스트, 제공자·모델, 사유, 시도·매개변수·출력 검사, 프롬프트 버전, 말투 변화)를 나란히 싣는다. 다시 돌린 결과의 말투 변화는 트레이스와 같은 정의로 이번 LLM 입력 → 새 결과를 잰다(LLM이 결과를 냈을 때만). 원래와의 비교는 `same_as_original`(최종 텍스트가 같은가)이다. `compare`는 변형마다 실행·종류별·원래와 다름·말투 변화·출력 검사에 걸린 응답 수를 함께 싣는다.
- 예상 호출 수(아래 「안전장치」)는 실행 전에 표준 오류에 한 줄로 보이고(`--json`이어도 표준 출력에는 섞지 않는다) 결과의 `run`에도 싣는다. 다시 돌린 결과는 받아쓴 내용을 담고 있어 표준 출력에 싣는다(`traces show`와 같다). 로그에는 실행·발화 ID, 변형 번호, 결과 종류, 수만 남긴다.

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

```yaml
# 전체 문법 (모두 선택, 하나는 있어야 한다)
version: 1                       # 없으면 1
rules:
  add: [줄...]                   # 공통 지침 끝에 `- 줄`. 같은 줄이 있으면 건너뜀
  append: "본문"                 # 본문 덩어리를 끝에 덧붙임(팩). 그 줄들이 연속해 있으면 건너뜀(줄 단위로 본다)
styles:
  casual: { add: [규칙...] }     # 내장 스타일: 추가 규칙
  terse_ko: { base: minimal, add: [규칙...] }   # 새 스타일: base 는 내장만
profiles:
  <id>: { instructions: "..." }  # 있는 프로필의 지시문만 바꿈(빈 문자열은 지움)
examples:
  add:
    - { id: ex-1, input: "...", output: "...", scope: { style: casual }, source: utterance/<id> }
    - { from_trace: <발화 ID>, output: "..." }   # input 대신. id 를 빼면 ex-<ULID>
dictionary:
  vocabulary: { add: [용어...] }
  replacements: { add: [{ match: 쿠버네티스, to: Kubernetes, regex: false, particles: true }] }   # 같은 match 면 바꿈
```

변경안·제안의 규칙:

- 모르는 키는 오류다. 그래서 기본 템플릿·기본 스타일·출력 검사·체인·모델·프로필의 다른 키를 바꾸는 변경안은 문법에서 거부된다(규칙 9). 문법·타입·모르는 키 오류에는 설정 YAML과 같이 파일·줄·열·키 경로가 붙고, 의미 오류(없는 프로필, 내장 스타일에 `base`, `base`가 내장이 아님, 빈 줄·출력, `from_trace`와 `input`을 함께 줌, 없는·톰스톤·전사가 이어지지 않은 발화, 같은 예시 `id`가 다른 내용(입력·출력·범위 중 하나라도 다름)으로 있음)는 키 경로(`examples.add[0].from_trace`)로 모두 모아 알린다. 바뀌는 것이 하나도 없는 변경안은 오류다.
- `from_trace`는 그 발화의 치환 후 텍스트(LLM 입력)를 예시 `input`으로, `source`를 `utterance/<id>`로 쓴다. 이것을 푼 변경안을 제안에 저장하므로 적용할 때 발화를 다시 읽지 않는다.
- 얹는 곳은 설정 DB에 저장된 값이고, 얹은 설정 전체를 쓰기 경로와 같은 검증으로 본다(오류면 거부, 경고는 싣는다). 바뀐 몫(`prompt_rules`·`prompt_styles`·`prompt_examples`·`profiles`·`dictionary`)이 적용의 변경 기록 몫이다.
- 제안은 바뀌는 몫들의 저장된 값의 해시(`base_digest`)를 묶는다. `apply`는 쓰기 잠금을 잡고 다시 읽은 그 몫들의 해시가 같을 때만 다시 읽은 값에 변경안을 얹는다. 다르면(그사이 가져오기·화면·다른 제안이 같은 몫을 바꿈) 아무것도 쓰지 않고 다시 `propose`하라고 알린다. 해시는 제안 때 바뀌던 몫만 보므로, 다시 얹었을 때 바뀌는 몫이 제안 때와 다르면(제안 때 이미 있어 건너뛴 줄을 그사이 지웠거나, 팩의 없던 프로필이 그사이 생김) 같은 이유로 거부한다 — 미리보기·회귀 확인이 보지 않은 몫을 쓰지 않는다. 다른 몫이 바뀐 것은 막지 않는다. 열린(`open`) 제안만 적용하고, 적용하면 `applied`가 된다.
- `apply`는 설정 DB를 먼저 커밋하고(실제 효과), 그 뒤 기록 DB에 프롬프트 버전과 적용 표시를 남긴다. 뒤쪽이 실패하면 「설정은 적용했다(변경 기록 ID)」와 함께 실패로 알린다 — 같은 제안을 다시 적용해도 해시가 달라 두 번 얹히지 않는다.
- `prompt history`는 사용자 층 몫을 바꾼 변경 기록(가져오기·에이전트 적용·플레이그라운드 저장·되돌리기, 새것부터)과 기록 DB의 프롬프트 버전(새것부터)을 보인다. 에이전트 적용 기록에는 그 제안 ID와 바뀐 프롬프트 버전이 붙고, 그 버전에는 변경 기록 ID가 붙는다(제안의 적용 표시가 둘을 잇는다). 다른 길로 생긴 버전은 변경 기록을 모른다.
- 이 명령들(`prompt propose·apply·history·rollback·export·import`, `examples add`, `dict add`)도 `--data-dir`(로그도 따른다)·`--json`을 받고, 설정 DB·기록 DB가 없거나 읽지 못하면 실패한다(CLI는 둘 다 만들지 않고 판을 올리지 않는다). 쓰는 명령(제안 행, `apply`, `rollback --yes`)은 데이터 폴더의 `device_id`가 있어야 한다. `propose`는 `device_id`와 기록 DB 쓰기 연결(파일이 쓰기 금지면 오류)을 회귀 확인 전에 확인한다 — 없으면 LLM을 부르지 않고 실패한다. 제안 행은 회귀 확인 결과로만 넣는다(runtime `playground::record_proposal`, 열린 제안. MCP도 같은 함수). 실패하면 `--json`이어도 표준 출력은 비운다. 로그에는 제안·실행·변경 기록·발화 ID와 수, 몫 이름만 남긴다.
- 프롬프트 팩은 변경안 파일 그 자체다. `prompt export`는 지금 사용자 층 전체를 쓴다: 공통 지침 본문 → `rules.append`, 스타일 → `styles`, 예시(원래 `id`·`source`) → `examples.add`, 지시문이 있는 프로필 → `profiles`, 사전 → `dictionary`. 맨 위에 팩이라는 주석을 단다. 같은 이름 파일이 있으면 쓰지 않는다. `prompt import`는 `propose`와 같은 길이고, 받는 쪽에 없는 프로필의 지시문만 오류 대신 건너뛰고 결과의 `notes`에 남긴다. 같은 팩을 다시 가져오면 바뀌는 것이 없어 오류다.

## MCP 서버

`talkloft mcp [--redact] [--data-dir <폴더>]`는 stdio로 동작하는 로컬 MCP 서버다. 네트워크 포트를 열지 않는다. 에이전트 설정 예:

```json
{ "mcpServers": { "talkloft": { "command": "talkloft", "args": ["mcp"] } } }
```

- 전송은 줄 단위 JSON-RPC 2.0(MCP stdio)이다. MCP SDK를 쓰지 않고 `talkloft-mcp`가 직접 다룬다: 받는 메서드가 `initialize`·`ping`·`tools/list`·`tools/call`·`resources/list`·`resources/templates/list`·`resources/read` 일곱 개뿐이고 도구 실행은 동기라, SDK가 끌어오는 비동기 런타임·스키마 생성 의존과 잦은 판 변경(규칙 16 고정·고지)을 들일 까닭이 없다. 알림(`notifications/*`)과 응답(`method` 없이 `result`·`error` 가 있는 메시지)에는 답하지 않고, 요청은 받은 차례대로 하나씩 처리한다(요청 취소는 받기만 한다). 묶음(배열)은 MCP `2025-06-18` 에서 빠져 받지 않는다 — 받으면 JSON-RPC 대로 `-32600` 하나로 답한다. 리소스 읽기에서 없는 발화·프로필은 MCP 의 「리소스 없음」(`-32002`), 그 밖의 실패(DB 를 열 수 없음 등)는 내부 오류(`-32603`)다.
- 프로토콜 판은 `2025-11-25`·`2025-06-18`·`2025-03-26`·`2024-11-05` 중 클라이언트가 요청한 것이고, 모르는 판이면 맨 앞 판으로 답한다. 도구 결과는 `content[0].text`에 JSON 문자열로, `2025-06-18` 이상이면 같은 값을 `structuredContent`에도 싣는다.
- 표준 출력에는 프로토콜 메시지만 쓴다(규칙 13). 안내는 표준 오류에, 로그는 데이터 폴더(`--data-dir`, 없으면 기본 위치)의 `logs/mcp-YYYYMMDD.log`에만 쓴다(`--verbose`여도 표준 오류로 내지 않는다). 로그에는 메서드·도구 이름, 결과 종류(성공·도구 오류·인자 오류·확인 거부), 걸린 시간만 남고 인자·결과 본문은 남지 않는다.
- 실패는 `isError: true`인 도구 결과다(문구는 CLI가 표준 오류에 쓰는 것과 같다). 인자는 엄격히 읽어 모르는 인자·타입이 틀린 인자도 도구 오류로 알린다 — `confirm`을 잘못 쓴 호출이 조용히 「확인 없음」이 되지 않게 한다. 모르는 도구는 `-32602`, 모르는 메서드는 `-32601`, 읽을 수 없는 줄은 `-32700`이다.

| 도구 | 대응 CLI(`--json` 결과가 같다) | 종류 | 인자(굵게는 필수) |
| --- | --- | --- | --- |
| `list_traces` | `traces list` | 읽기 | `since`, `profile`, `tone_changed`, `fallback`, `corrected`, `limit` |
| `get_trace` | `traces show` | 읽기 | **`id`**, `prompt` |
| `diff_trace` | `traces diff` | 읽기 | **`id`** |
| `get_prompt` | `prompt show` | 읽기 | `profile`, `layers` |
| `replay` | `replay` | 실험 (부작용 없음) | **`ids`**, `llm`, `model`, `style`, `rules`(공통 지침 본문 — CLI는 `--rules-file`), `instructions`, `from`, `confirm_calls` |
| `compare_variants` | `compare` | 실험 | **`variants`**(변형 YAML과 같은 객체의 배열, 이름이 없으면 `variant-<n>`), `traces`, `from`, `confirm_calls` |
| `propose_prompt_change` | `prompt propose` | 실험 (제안만 만듦) | **`patch`**(변경안 객체), `traces`, `eval_manifest`, `confirm_calls` |
| `apply_prompt_change` | `prompt apply` | 쓰기, `confirm: true` 필요 | **`proposal_id`**, **`confirm`**, `force` |
| `rollback_prompt` | `prompt rollback --yes` | 쓰기, `confirm: true` 필요 | **`change_id`**, **`confirm`** |
| `list_prompt_history` | `prompt history` | 읽기 | `limit` |
| `get_stats` | `stats`([통계](stats-dashboard.md) 「CLI와 MCP」) | 읽기 | `since`, `until`, `group_by`(`day`·`profile`·`app`·`provider`), `profile`, `app` |

- 쓰기 도구는 `confirm`이 JSON `true`일 때만 실행한다(`"true"`·`1`·없음은 거부하고 아무것도 바꾸지 않는다). 백엔드의 쓰기 메서드는 `talkloft-mcp`만 만들 수 있는 확인 값(`Confirmed`)을 받으므로 확인 없이 쓰기를 부를 길이 타입에 없다. `rollback_prompt`는 미리보기를 하지 않는다 — 거부 문구가 `list_prompt_history`로 보고 사용자 확인을 받으라고 알린다.
- `confirm_calls: true`가 CLI `--yes`다(아래 「안전장치」의 100회 확인). 이름을 `confirm`과 나눠 쓰기 확인과 섞이지 않게 한다. 없으면 core 실행이 거부하고, 도구 오류가 「아무것도 부르지 않았다 — 사용자에게 비용을 확인받은 뒤 `confirm_calls: true`」를 알린다.
- 리소스는 지금 프롬프트와 트레이스다. 도구 호출 없이 에이전트 문맥에 붙인다. 내용은 `get_prompt`(`layers: true`)·`get_trace`와 같은 JSON(`application/json`)이다.
    - `talkloft://prompt/effective`: 인자 없는 `prompt show`(맞는 앱이 없을 때 앱이 쓰는 프로필). `resources/list`에는 이것 하나만 싣는다 — 트레이스 목록은 받아쓴 것의 목록이라 싣지 않는다.
    - 템플릿 `talkloft://prompt/effective/{profile}`(프로필 ID, 퍼센트 인코딩)과 `talkloft://trace/{id}`. 프로필 ID에는 글자 제한이 없어 「앱이 고르는 프로필」을 특수 ID로 둘 수 없으므로 세그먼트가 없는 URI로 가른다.

## 에이전트 스킬

`talkloft skill install [--target <dir>] [--force] [--json]`이 에이전트용 스킬 패키지(`SKILL.md` + 예시)를 설치한다. 기본 대상은 Claude Code(`HOME`의 `.claude/skills/talkloft-tuning/`, Windows는 `USERPROFILE`)이고, `--target <dir>`로 다른 에이전트의 스킬·지침 폴더에 둘 수 있다.

- 패키지의 원본은 저장소의 `skills/talkloft-tuning/`(`SKILL.md`, `examples/patch-keep-endings.yaml`, `examples/variant-keep-endings.yaml`, `examples/session.md`)이고, 빌드할 때 CLI 실행 파일에 들어간다. 원본에 파일을 더하거나 빼면 `apps/cli/src/skill.rs`의 목록도 고친다(CLI 시험이 원본 폴더와 설치 결과를 바이트로 견준다).
- 대상 폴더와 `examples/`를 만들고 패키지 파일만 쓴다: 없으면 쓰고, 같은 내용이면 그대로 두고, 다른 내용으로 있는 파일이 하나라도 있으면 아무것도 쓰지 않고 거부한다(`--force`면 바꾼다). 사람이 고친 스킬을 말없이 덮지 않는다. 패키지에 없는 파일은 지우지 않는다.
- 대상 안의 쓸 자리(패키지 파일·`examples/`)가 심볼릭 링크면 `--force`여도 거부한다 — 링크를 따라가 대상 밖에 쓰지 않는다. 스킬은 CLI를 쓰는 방법과 아래 작업 순서를 담는다. MCP 서버를 연결한 에이전트는 같은 순서를 MCP 도구로 따른다.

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
    - 최근 트레이스 K개(기본 20, `--traces`로 `compare`와 같은 문법)와, 있으면 평가 세트 `dev`에서 답변 함정 범주(D-14 「구성」의 `ai_coding_question`)를 변경 전(지금 설정)·후(얹은 설정) 두 변형으로 다시 돌린다. 시작은 늘 `--from replace`다(사전 변경도 비교에 든다). 평가 세트는 오디오 없이 매니페스트의 `verbatim`을 STT 원문으로 보고 그 변형의 사전 치환부터 돌며, 프로필은 항목의 `profile`을 지금 설정에서 찾는다. 매니페스트는 `--eval-manifest`, 없으면 작업 폴더의 `eval/manifest.yaml`(`talkloft eval`과 같은 기본)이고 그것도 없으면 건너뛰고 결과에 사유를 싣는다.
    - 출력 검사 실패, 답변·요약으로 보이는 결과, 말투 등급 유지율, 영어 용어 정확도를 변경 전과 비교한다. 답변·요약으로 보이는 실행은 출력 검사가 응답을 길이 비율·용어 손실로 거부했거나, LLM 결과가 기준 텍스트와 CER 0.3을 넘게 다른 것이다(기준은 평가 항목이면 `expected`, 트레이스면 이번 LLM 입력. 평가의 「답변·요약 확인 후보」와 같은 수). 말투 등급 유지율은 이번 LLM 입력 → 결과로, 평가의 말투 등급 유지율과 같은 채점 함수(core `ToneComparison::level_retention`)다. 영어 용어 정확도는 평가 항목이면 `terms`, 트레이스면 이번 LLM 입력에 나온 사전 용어가 결과에 나온 비율이다(LLM 결과만 센다). CER·용어 판정은 `talkloft eval`과 같은 함수다.
    - 답변·요약이 늘거나 용어 정확도가 떨어지면 제안에 경고를 붙이고, `apply`는 `--force` 없이는 거부한다. 변경 전이나 후에 출력 검사까지 간 응답이 하나도 없으면 견줄 수 없으므로 「확인하지 못함」 경고를 붙인다. 문턱은 「조금이라도」다 — LLM이 흔들려 경고가 날 수 있고, 사람이 결과를 보고 `--force`로 넘긴다.
- 사용자 지침이 기본 템플릿의 답변 금지 규칙을 끌 수는 없다. 사용자 층은 기본 규칙 뒤에 "추가"만 된다.
- 프라이버시: 트레이스에는 받아쓴 모든 내용이 들어 있다. 에이전트에 연결하면 에이전트가 쓰는 모델 제공자에게 그 내용이 전달된다. 연결 안내(스킬 `SKILL.md` 「먼저 알릴 것」)와 `talkloft mcp` 첫 실행 때 이 점을 알린다. `--redact`를 주면 트레이스 본문 대신 길이·차이 위치만 보낸다.
    - `talkloft mcp`의 표준 출력은 프로토콜 전용이라 안내는 세 곳에 싣는다: `initialize` 결과의 `instructions`(에이전트가 연결 때 읽는다), 시작 때 표준 오류 한 줄(클라이언트의 MCP 로그), 그 세션의 첫 결과에 덧붙인 텍스트 항목(도구 결과면 `content` 에, 리소스 읽기면 `contents` 에 같은 URI 의 `text/plain` 항목으로 — 에이전트가 첫 상호작용으로 리소스를 문맥에 붙여도 안내가 간다). 사람에게 닿는 길은 에이전트뿐이라 안내는 「트레이스를 처음 읽기 전에 사용자에게 알린다」를 담는다.
    - 「첫 실행」은 세션(프로세스)마다다. 기기마다 한 번이면 표시 파일을 데이터 폴더에 써야 하고, 에이전트를 바꾸면(다른 모델 제공자) 다시 알려야 하는데 서버는 그것을 가를 수 없다.
    - `--redact`는 모든 도구·리소스 결과에 걸린다. 허용 목록 방식이다: 결과마다 메타데이터 경로(ID·시각·제공자·모델·상태·사유·말투 변화·시도·매개변수·출력 검사)의 문자열만 그대로 두고, 그 밖의 문자열은 모두 `{"redacted": true, "chars": N, "words": W}`로 바꾼다. 수·불리언·`null`과 객체의 키는 그대로다. `diff_trace`의 단어 차이는 연산 종류와 단어·글자 수가 순서대로 남아 차이 위치가 된다. 다시 돌린 결과 줄의 `--from stt` 결과(`results[].stt`)는 상태·제공자·모델·언어(`status`·`provider`·`model`·`language`)와 조각의 제공자·모델(`chunks[].provider`·`model`), 수만 남고, 다시 받아쓴 글(`text`·조각의 `text`)과 원래 STT 원문(`original.raw_text`)은 가린다. 프롬프트 본문(`get_prompt`, `get_trace`의 `prompt`)과 변형의 지침·지시문, 제안의 `notes`·설정 경고도 사용자 예시·규칙 줄을 담을 수 있어 가린다. 사전의 용어와 치환 규칙 문자열(`match`·`to`)은 받아쓴 말을 드러내므로 어느 도구에서나 가린다: `get_prompt`의 층 내용, `get_trace`의 치환 적중(`replace.hits[]`는 위치 `start`·`end`만 남는다), 설정 미리보기(`propose_prompt_change`의 `settings_preview`, `rollback_prompt`의 `preview`)의 `vocabulary`·`replacements` 목록(몫 이름·파일·개수·문서 키 경로·프로필 ID는 남는다). `get_stats`는 수치를 모두 남기고 문자열은 기간·시간대·필터·앱 ID·프로필 ID·제공자·모델·상태·사유·통화·날짜·식만 남긴다(`list_traces`가 앱·프로필·제공자를 남기는 것과 같은 쪽). 많이 쓰인·안 쓰인 치환 규칙의 `match`는 가린다. 쓰기·이력 도구(`apply_prompt_change`·`rollback_prompt`·`list_prompt_history`)도 경로를 하나씩 적은 허용 목록이다: 변경 기록(ID·시각·출처·바뀐 몫)·제안 ID·버전 ID·미리보기의 위 메타데이터·설정 진단의 심각도·파일·위치·키 경로만 남고, 진단 문구(`message`)는 값을 인용할 수 있어 가린다. 결과 전체를 통과시키는 경로는 없다. 막을 것만 고르는 목록이면 결과에 새 필드가 생길 때 본문이 새어 나간다 — 허용 목록이면 새 필드는 가려지는 쪽으로 틀린다.
- 다시 돌리기의 API 비용: `replay`·`compare`·`propose`는 실행 전 예상 호출 수를 보여 주고, 한 번에 100회를 넘으면 `--yes`(MCP `confirm_calls: true`)를 요구한다(100회 정확히는 돈다).
    - 예상 호출 수는 (트레이스 × 변형) 중 LLM 단계까지 가는 실행 수다: 시작 텍스트가 있고, 건너뛰기(`disabled`·`short_utterance`)에 걸리지 않고, 체인이 비지 않은 것. 체인 폴백이 끝까지 가면 실행마다 체인 칸 수만큼 부르므로 그 합(`max_calls`)도 함께 보인다. 100회 기준은 정상 경로의 수(`estimated_calls`)다. 로컬 LLM도 센다.
    - 이 확인은 서비스의 실행 안에 있어 CLI·MCP 어느 껍데기도 건너뛸 수 없다. 거부하면 제공자를 하나도 부르지 않고 키도 읽지 않으며 결과 파일도 남기지 않는다.

## 저장소 변경 (D-10 확장)

MVP 1단계부터 기록해야 나중에 플레이그라운드에서 볼 수 있으므로, 아래 열과 테이블은 1단계 스키마에 넣는다.

| 대상 | 추가 | 형식 | 설명 |
| --- | --- | --- | --- |
| `utterance` | `stt_params_json` | TEXT | `{model, revision, quant, sha256_prefix, device, language, vocabulary_len, vocabulary_hash, context_terms, failed_attempts, vocabulary_echo_chunks, context_echo_chunks, weak_chunks, audio_error}`. 모델 출처([모델](models.md) 「기록과 재현」), 언어, 용어 목록은 길이와 해시(`fnv1a64:<16자리 hex>`)만. 용어 목록은 설정의 것이 아니라 모델·출처와 같이 마지막으로 성공한 조각의 제공자에게 실제로 실은 것이다(Whisper는 받지 않아 길이 0, D-39). 싣지 않았으면 `stt.use_vocabulary: false`일 때와 같은 값이다. `vocabulary_echo_chunks`는 STT가 용어 목록을 통째로 받아쓴 것을 제공자가 지운 조각 수다(D-43, 내용은 남기지 않는다). `weak_chunks`는 조각 나누기가 약한 조각으로 보아 STT에 보내지 않은 조각마다 `{start_ms, end_ms, reason, peak_rms_dbfs}`다(D-67, `reason`은 `quiet`, 수치는 소수 셋째 자리). 받아쓰지 않았으므로 텍스트는 없다. `failed_attempts`는 STT 체인에서 실패한 시도(`llm_attempts_json`과 같은 모양에 몇째 조각인지 `chunk`(0부터)를 더한다, D-55). 체인이 그 발화의 남은 조각에서 건너뛴 칸은 시도로 남지 않는다. `audio_error`는 녹음 중 오디오 입력이 끊겼을 때 `{kind: device\|stream, detail}`, 아니면 `null`이다(D-30). 남은 조각으로 입력해도 `status`는 입력 결과를 따르므로 끊긴 것은 여기에만 남는다 |
| `utterance` | `chunks_json` 확장 | TEXT | 조각별 문맥 프롬프트·제공자·모델 추가([저장소](storage.md) 「`utterance`」) |
| `utterance` | `dictionary_hits_json` | TEXT | 적용된 치환 규칙과 위치 `{match, to, start, end, from}` 배열. 위치는 STT 원문의 글자 단위이고, 살린 조사는 범위 밖이다 |
| `utterance` | `llm_attempts_json` | TEXT | 시도한 제공자별 `{provider, outcome, elapsed_ms, detail?}` 배열. `outcome`은 `ok`, `timeout`, `unavailable`, `auth`, `invalid_output`, `cancelled`, `skipped_budget`(예산이 끝나 부르지 못함). `detail`은 메타데이터(상태 코드, 출력 검사 항목·수치)만 |
| `utterance` | `prompt_version_id` | TEXT | 쓴 프롬프트 버전 |
| `utterance` | `fewshot_ids` | TEXT | 쓴 예시 ID 목록(JSON 배열) |
| `utterance` | `llm_params_json` | TEXT | 요청을 시도한 제공자마다 `{provider, params}` 배열(D-29). `params`는 그 제공자가 요청 본문에 실은 매개변수이고(내용·`model` 제외), 이름은 API 이름 그대로다(`temperature`, `max_tokens`, `stream`, `output_config`, `reasoning_effort`). 거부하는 모델이라 보내지 않은 `temperature`는 없다. 예산으로 건너뛰었거나 요청을 만들지 않은 제공자(키 없음)는 빠진다. 연결 실패·연결 전 시간 초과처럼 본문이 서버에 닿지 않은 시도도 실으려던 값이 남는다 |
| `utterance` | `llm_raw_output` | TEXT | 출력 검사 전 원본 응답. `raw`로 끝났으면 마지막으로 검사에 걸린 응답 |
| `utterance` | `guard_json` | TEXT | 출력 검사까지 간 응답마다 항목별 값과 결과([정리 프롬프트](cleanup-prompt.md) 「출력 검사」) |
| `utterance` | `tone_shift`, `ending_changes` | TEXT, INTEGER | 말투 변화 표시 |
| `utterance` | `audio_path` | TEXT | 최근 오디오 보관이 켜진 경우만. 데이터 폴더 기준 상대 경로 `audio/recent/<ULID>.wav` |
| 새 테이블 `prompt_version` | `id`(해시), `created_at`, `base_version`, `system_text`, `layers_json`, `source`(`app_update`, `user_edit`, `agent_apply`, `rollback`) + `device_id`, `updated_at`, `deleted_at` | TEXT(시각은 INTEGER) | 프롬프트 버전 |
| 새 테이블 `prompt_proposal` | `id`, `created_at`, `patch_json`, `preview_json`, `status`(`open`, `applied`, `discarded`) + `device_id`, `updated_at`, `deleted_at` | TEXT(시각은 INTEGER) | 제안과 미리보기 결과. `patch_json`은 `{version, patch(from_trace 를 푼 변경안), parts, base_digest, missing_profiles}`, `preview_json`은 회귀 확인 요약 `{run{id, file, …}, parts, notes, config_warnings, eval_set, metrics{before, after}, warnings[{code, message}]}`(결과 본문은 runs 파일에)이고, 적용하면 `applied{change_id, prompt_version_ids, applied_at_ms}`를 더한다. `discarded`는 아직 쓰지 않는다(묵은 제안은 `apply`가 해시로 거부한다) |

두 새 테이블의 `device_id`·`updated_at`·`deleted_at`은 모든 행에 두는 규칙(구현 안내 규칙 14)에 맞춘 열이다. `prompt_version.id`는 그 규칙의 ULID 예외다.

`replay`·`compare` 결과는 DB에 넣지 않고 데이터 폴더의 `playground/runs/`에 JSONL로 남긴다. 기록이 실제 사용 데이터와 섞이지 않게 하기 위해서다.

- 실행 하나가 파일 하나다: `playground/runs/<실행 ULID>-<replay|compare|propose>.jsonl`. 첫 줄은 `{"type":"run", …}`(실행 ID·종류·시각 `created_at_ms`·`from`·변형·트레이스 ID·(`propose`면) 평가 항목 ID·실행 수·예상 호출 수·경고), 그 뒤 (트레이스 × 변형)마다 `{"type":"result", …}` 한 줄(모양은 `--json` 출력의 `results[]`와 같다. 평가 항목이면 `trace_id`가 `null`이고 `eval_item`이 붙는다), 끝에 `{"type":"end", "results": N}`이다.
- 줄 단위로 쓴다: 첫 호출 전에 파일을 열어 첫 줄을 쓰고, 결과가 나올 때마다 한 줄을 덧붙인다. 중간에 끊으면(Ctrl-C) 이미 부른 결과가 남고, 끝 줄이 없어 덜 끝난 실행인 것을 안다. 줄을 쓰지 못하면 다음 호출 전에 멈춘다. 파일을 열지 못하면 아무것도 부르지 않는다.
- 받아쓴 내용이 들어 있어 unix에서는 새로 만드는 폴더를 0700, 파일을 0600으로 만든다. 같은 이름이 있으면 덮지 않는다. 앱은 이 폴더를 지우지 않는다 — 지우는 것은 사람 몫이다. 진단 정보 내보내기에도 넣지 않는다.
- 결과를 남기지 못하면 명령은 실패다. 결과가 어디에도 없는 실행을 성공으로 보이지 않는다.

## 데스크톱 화면

[D-69](../../adr/d-69-desktop-playground.md). 에이전트 없이 사람이 손으로 실험하는 화면이다. 녹음 하나를 두고 단계마다 설정을 바꿔 결과를 보고, 마음에 들면 프로필로 남긴다. 시안은 [2026-11-23-playground-mockup.html](../../superpowers/specs/2026-11-23-playground-mockup.html).

### 자리와 구성

- 설정 창 내비 「받아쓰기」 묶음 끝에 「플레이그라운드」를 둔다. 창 폭을 쓴다([설정](config.md) 「설정 창의 틀」).
- 처리 단계를 왼쪽에서 오른쪽으로 이어진 노드 다섯 개로 보인다. 설정 칸은 노드 안에 있고 옆 패널은 없다. 창 폭이 모자라면 노드 줄을 가로로 넘긴다.
- 노드는 묶음 카드다: 머리(단계 번호, 이름, 걸린 시간, 상태), 라벨 왼쪽·값 오른쪽 행, 맨 아래 「그 단계를 지난 글」. 지난 글은 앞 단계와 달라진 곳을 차이 색으로 표시한다.

| 노드 | 맨 아래 글 | 노드 안의 칸 |
| --- | --- | --- |
| ① 입력 | 받은 것(오디오 길이, 구간 수, 버린 조용한 구간 수 — D-67 의 약한 조각) | 입력 소스, 선택 텍스트 맥락 넣기 |
| ② 음성 인식 | 받아쓴 글 | 방식·모델·언어(프로필), 조용한 구간 문턱(기기, D-67 의 약한 조각 문턱) |
| ③ 사전 치환 | 바꾼 글, 걸린 치환 | 실험용 치환 추가(공통) |
| ④ LLM 정리 | 정리한 글 | 정리 방식·스타일·프로필 지시문(프로필), 공통 지침(공통), 예시, 조립된 프롬프트 보기 |
| ⑤ 검사·결과 | 최종 결과 | 출력 검사 결과, 입력 방식(프로필) |

- 범위 표시는 「공통」·「기기」 칸에만 단다. 표시가 없는 칸은 프로필 칸이다.
- 노드 줄 아래에 「시작 프로필 그대로 돌린 결과」와 「지금 결과」를 차이 표시와 함께 나란히 보이고, 이번 화면에서 돌린 실험 목록을 둔다. 목록을 누르면 그때의 실험 값으로 돌아간다.

### 실험 값

- 칸의 값은 실험 값이다. 고르거나 써도 설정 DB에 쓰지 않는다. 쓰는 것은 「프로필로 저장」뿐이다(아래). 설정 창의 다른 화면과 달리 「바뀜」 점·저장 체크 표시를 쓰지 않는다.
- 시작 프로필과 다른 칸은 강조색 테두리로 보이고, 칸 옆 되돌리기 아이콘은 시작값으로 돌린다. 화면 위 줄에 「실험 값 N개 · 프로필 a · 공통 b」와 「모두 시작값으로」를 늘 보인다.
- 시작 프로필을 고르면 그 프로필의 지금 저장된 값으로 모든 칸을 채운다. 「프로필 없음」을 고르면 프로필 없는 기본값이다([단축키와 프로필](hotkeys-profiles.md) 「어떤 프로필을 쓰나」). 실험 값이 있을 때 시작 프로필을 바꾸거나 화면을 떠나면 버릴지 묻는다.
- 실험 값은 저장된 설정 위에 얹는 변형이다. `replay`·`compare`의 변형과 같은 길(core `playground` 서비스)로 얹는다.

### 입력과 다시 돌리기

- 입력 소스는 셋이다(노드 ①의 분할 단추).
    - 녹음: 화면의 「녹음해서 돌리기」 단추로만 녹음하고, 음성 인식부터 돈다. 전역 녹음 단축키는 이 화면이 앞에 있어도 평소 받아쓰기다. 오디오는 메모리에만 두고 새로 녹음하거나 화면을 떠나면 버린다.
        - 녹음은 5분에서 저절로 멈추고 그때까지의 오디오로 돈다. 노드 ①에 「5분에서 멈췄어요」를 보인다.
        - 받아쓰기가 이긴다: 받아쓰기 녹음이 시작되면 도는 플레이그라운드 녹음을 멈추고 녹음한 것을 버린다. 받아쓰기 녹음 중에는 플레이그라운드 녹음을 시작하지 않는다. 둘은 한 잠금 안에서 판정하므로 어느 순서로 겹쳐도 둘 중 하나만 마이크를 쥔다.
        - 음량 확인과는 나중에 연 쪽이 이긴다: 플레이그라운드 녹음을 시작하면 음량 확인을 닫고, 음량 확인을 열면 도는 플레이그라운드 녹음을 멈추고 녹음한 것을 버린다. 같은 마이크를 둘이 열지 않는다. 버린 까닭은 노드 ①에 보인다.
        - 녹음 중에 화면을 떠나거나 설정 창을 닫으면 묻지 않고 녹음을 버린다. 실험 값이 있으면 실험 값을 버릴지 묻는 기존 확인은 그대로 뜬다.
        - 녹음 중에는 노드 ①의 분할 단추에서 다른 소스를 고를 수 없다. 끝내고 돌리면 지금 소스가 돌기 때문이다.
        - 녹음도 텍스트처럼 노드 ①의 「선택 텍스트 맥락」 칸에서 지난 발화를 골라 그 맥락을 실을 수 있다. 시작값은 맥락 없음이다.
    - 지난 발화: 기록에서 고른다. 보관한 오디오가 있으면 음성 인식부터, 없으면 사전 치환부터 돈다(`replay --from stt`·`--from replace`와 같다). 「보관한 오디오가 있다」는 기록에 경로가 있는 것이 아니라 그 파일이 실제로 있는 것이다. 목록을 읽을 때와 돌리기 직전에 둘 다 확인하고, 그사이 파일이 지워졌으면 사전 치환부터 돈다.
    - 텍스트: 음성 인식을 건너뛰고 사전 치환부터 돈다.
- 다시 돌릴 때는 바뀐 칸 중 가장 앞 단계부터 돈다. 그보다 뒤의 노드는 다시 돌리기 전까지 「다시 돌려야 함」을 보이고 맨 아래 글을 흐리게 한다. 다시 돌리기 단추 옆에 이번에 부를 LLM·STT 호출 수를 보인다. 100회가 넘으면 한 번 더 묻는다(「안전장치」).
- 실행은 기록 DB에 발화를 남기지 않고, 다른 앱에 입력하지 않으며, 클립보드를 건드리지 않는다. 결과는 `playground/runs/`에 남는다.

### 프로필로 저장

- 새 프로필로 만들기: 시작 프로필을 복사하고 바꾼 프로필 칸을 얹는다. 이름을 받고 `id`는 프로필 화면의 규칙을 따른다([설정](config.md) 「설정 화면: 프로필」). 대상 앱(`match`)과 전용 단축키는 비워 둔다.
- 시작 프로필에 덮어쓰기: 바꾼 프로필 칸만 쓴다. 실험을 시작할 때 읽은 그 프로필 값의 해시가 지금과 다르면 쓰지 않고 다시 시작하라고 알린다.
- 저장 창은 「프로필에 들어가는 것」(전·후 차이), 「모든 프로필에 적용되는 것」(공통 칸, 따로 켬, 기본 꺼짐. 기기 칸은 저장하지 않음), 「저장 전 확인」(최근 발화 20개를 바꾸기 전·후로 다시 돌림, 기본 켬, 항목은 `prompt propose`의 회귀 확인과 같음)으로 나눈다.
- 저장은 설정 쓰기 경로를 지나고 변경 기록의 출처는 `playground`다. 가져오기·내보내기 화면의 기록에서 되돌릴 수 있다.
- 머리의 「프로필로 저장…」은 실험 값이 있을 때만 누를 수 있다.
- 새 프로필의 기본 이름은 「<시작 프로필 이름> 사본」이고, 「프로필 없음」으로 시작했으면 「새 프로필」이다. 「프로필 없음」으로 시작하면 덮어쓰기를 고를 수 없다(덮어쓸 프로필이 없다).
- 새 프로필의 `id`는 저장 창이 보인 그 `id`로 쓴다. 저장하는 순간 같은 `id`가 그사이 생겼으면 다른 `id`로 피하지 않고 거부하고, 지금 목록으로 새 `id`를 만들어 다시 보인다.
- 덮어쓰기에서 바꾼 프로필 칸이 없고 공통 칸도 쓰지 않으면 쓸 것이 없다. 저장 단추를 미리 막고 그 이유를 글로 보인다.
- 저장 전 확인은 창을 열 때 저절로 돌지 않고 「확인 돌리기」를 눌러야 돈다. 「기본 켬」은 확인 칸이 켜져 있다는 뜻이고, 켜져 있으면 확인을 돌리기 전에는 저장 단추를 막는다. 확인을 끄면 바로 저장할 수 있다. 확인 뒤 값이나 공통 칸 켬을 바꾸면 결과를 흐리게 하고 다시 돌리기 전까지 저장을 막는다. 경고가 있어도 저장할 수 있다.
- 확인 발화는 시작 프로필로 받아쓴 최근 발화(「프로필 없음」이면 프로필 없이 받아쓴 발화)를 새것부터 20개 고른다. STT 원문이 없는 발화(실패·취소)는 건너뛰고 다음 것을 고른다. 고를 발화가 없으면 「확인할 수 없음」이고 저장을 막지 않는다. 확인할 발화 수와 LLM 호출 수를 읽지 못하면 그 줄에 오류와 「다시 시도」를 보이고, 확인을 끄면 저장할 수 있다고 함께 알린다.
- 확인 결과는 `prompt propose`의 회귀 확인 지표 넷(답변·요약, 영어 용어 정확도, 말투 등급 유지, 출력 검사 걸림)을 바꾸기 전 → 후로 보인다. 경고 색은 `prompt propose`의 경고(답변·요약 증가, 용어 정확도 하락)를 따른다.
- 저장 전 확인 결과는 `playground/runs/<ID>-propose.jsonl`로 남고 기록 DB의 제안 행은 만들지 않는다(그 파일로 `prompt apply`할 길은 없다).
- 저장한 뒤에는 저장한 프로필이 시작 프로필이 되고 실험 값과 실험 목록을 비운다(저장한 값이 곧 시작값이다).

## 로드맵

| 시점 | 내용 |
| --- | --- |
| MVP 1단계 | 트레이스 열과 `prompt_version` 기록, 말투 변화 표시. `talkloft` CLI에 `eval`, `traces list/show/diff` (읽기 전용) |
| MVP 3단계 (LLM 정리) | 프롬프트 층 구조(설정 DB의 사용자 층, 가져오기·내보내기는 `prompts/`) |
| 후속 8단계 (플레이그라운드, [D-56](../../adr/d-56-playground-scope.md)) | 셋으로 나눠 차례로 병합한다. A(읽기·실험, 병합): core `playground` 서비스, `prompt show`, `replay`(`--from replace`·`llm`), `compare`, `playground/runs/`, 예상 호출 수 확인. B(쓰기·안전장치, 병합): `prompt propose`(회귀 확인)·`apply`·`history`·`rollback`, `examples add`, `dict add`, 프롬프트 팩(`prompt export`·`import`), 줄 단위 runs 파일. C(MCP·스킬, 만듦): `talkloft mcp`(도구 10개·리소스, 쓰기 도구의 `confirm: true`, 첫 실행 안내, `--redact`), `talkloft skill install`. 남은 것은 아래 음성 트랙 줄뿐이다 |
| 데스크톱 화면 ([D-69](../../adr/d-69-desktop-playground.md)) | 셋으로 나눠 차례로 병합한다. A(무음, 병합, [판단 기록](../../superpowers/reports/2026-11-24-playground-screen-a.md)): 내비 항목, 노드와 노드 안 칸, 시작 프로필, 지난 발화·텍스트 입력, 다시 돌리기, 원래/지금 비교, 실험 목록. B(무음, 병합, [판단 기록](../../superpowers/reports/2026-11-24-playground-save-b.md)): 프로필로 저장, 공통 칸, 저장 전 확인, 출처 `playground`. C(음성, 병합, [판단 기록](../../superpowers/reports/2026-11-26-playground-record-c.md)): 녹음 입력 |
| 음성 트랙 | 최근 오디오 보관과 `replay --from stt`(D-56, 만듦, [판단 기록](../../superpowers/reports/2026-11-17-recent-audio.md)). 설정 화면 칸은 없다 |
