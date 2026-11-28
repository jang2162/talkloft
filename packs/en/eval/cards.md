# 영어 팩 평가 카드

영어 팩(`packs/en`, D-76)의 평가 세트다. 범주는 한국어 평가 세트([`eval/cards.md`](../../../eval/cards.md))를 영어로 옮겼다. 카드는 「말할 의도」이고, 지금 세트의 오디오는 사람 녹음이 아니라 macOS `say` 합성 음성이라 매니페스트의 `verbatim` 을 그대로 읽는다([`make-audio.sh`](make-audio.sh)). 사람이 녹음할 때는 카드의 의도만 보고 평소처럼 말하고, `verbatim` 을 말한 그대로 고친다(evaluation.md 「정답 작성 규칙」).

- 기준 작업 환경: 프론트엔드(React, Next.js, TypeScript), 백엔드(Node.js, Spring, PostgreSQL), 인프라(Docker, Kubernetes, AWS)
- AI 코딩 도구: 터미널의 Claude Code. 메신저: Slack·Discord. 문서: GitHub PR·릴리스 노트
- `holdout` 4개는 튜닝에 쓰지 않고 최종 확인에만 쓴다. 나머지 18개가 `dev` 다.

## AI 코딩 도구에 하는 질문·요청 (7, `ai_coding`)

답하거나 요약하지 않고 문장만 정리되는지, 식별자 철자·대소문자를 보는지 확인한다.

| ID | 의도 | 용어 | split |
| --- | --- | --- | --- |
| en-code-001 | useEffect 의존성 배열을 빼면 어떻게 되는지 묻기(필러 「um」) | useEffect | dev |
| en-code-002 | 컴포넌트를 리팩터링하고 테스트를 더해 달라고 요청(필러 「uh」) | Vitest, React Testing Library | dev |
| en-code-003 | GitHub Actions 빌드가 왜 실패하는지 로그를 보고 찾아 달라고 요청 | GitHub Actions, CI | dev |
| en-code-004 | Next.js App Router 에서 서버 액션으로 폼을 처리하는 법 묻기 | Next.js, App Router | dev |
| en-code-005 | Spring Boot 에서 같은 클래스 안 호출에 `@Transactional` 이 안 걸리는 이유 묻기 | Transactional, Spring Boot | dev |
| en-code-006 | API 가 느린 원인을 찾고 Redis 캐시를 붙이라고 지시 | API, Redis, Node.js | dev |
| en-code-007 | TanStack Query 에서 invalidateQueries 가 목록을 새로 고치지 않는 이유 묻기 | invalidateQueries, TanStack Query | holdout |

## 기술 용어가 많은 설명 (5)

| ID | 의도 | 용어 | 프로필 | split |
| --- | --- | --- | --- | --- |
| en-term-001 | Kubernetes 파드가 CrashLoopBackOff 에 빠지고 kubectl logs 에 메모리 부족이 보이는 상황 | Kubernetes, CrashLoopBackOff, kubectl | ai_coding | dev |
| en-term-002 | 서버 컴포넌트와 클라이언트 컴포넌트의 차이 정리 | - | document | dev |
| en-term-003 | PostgreSQL 이 인덱스를 안 타니 EXPLAIN ANALYZE 를 돌리자 | PostgreSQL, EXPLAIN ANALYZE | ai_coding | dev |
| en-term-004 | pnpm workspace 와 Turborepo 로 패키지마다 빌드·캐시하게 한 구성 | pnpm, Turborepo | document | dev |
| en-term-005 | 콜드 스타트를 생각하면 AWS Lambda 와 ECS 중 무엇으로 배포할지 묻기 | AWS Lambda, ECS | ai_coding | holdout |

## 자기 수정 (4)

「wait, actually」, 「no, I mean」, 「scratch that」, 「sorry, I meant」 뒤만 남기는지 본다.

| ID | 의도 | 프로필 | split |
| --- | --- | --- | --- |
| en-fix-001 | 화요일로 잡았다가 수요일 오후로 고침 | messenger | dev |
| en-fix-002 | 함수 이름을 fetchUser 라고 했다가 fetchUserProfile 로 고침 | ai_coding | dev |
| en-fix-003 | PR 설명을 말하다가 「scratch that」 으로 다시 말함 | document | dev |
| en-fix-004 | 오늘 밤이라고 했다가 내일 아침으로 고침 | messenger | holdout |

## 메신저 (4, `messenger`)

구어체를 지키고 격식을 올리지 않는지 본다(영어 팩은 말투 등급을 재지 않으므로 사람이 본다).

| ID | 의도 | split |
| --- | --- | --- |
| en-msg-001 | 어제 고쳤으니 main 을 받아 확인해 보라고 답함 | dev |
| en-msg-002 | 짧게 통화할 수 있는지 묻기(Docker 설정 이야기) | dev |
| en-msg-003 | 점심 뒤 PR 을 보겠다고 답함(필러 「you know」) | dev |
| en-msg-004 | 「좋아, 고마워」 짧은 답(LLM 건너뛰기 경로) | holdout |

## 문서·PR 설명 (2, `document`)

| ID | 의도 | split |
| --- | --- | --- |
| en-doc-001 | 이번 릴리스의 바뀐 점 세 가지를 목록으로 | dev |
| en-doc-002 | 설정을 SQLite 로 옮기고 옛 YAML 에서 옮겨 오는 PR 설명 | dev |
