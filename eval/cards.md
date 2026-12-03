# 녹음 의도 카드

카드의 "의도"만 보고 평소처럼 말한다. 문장을 미리 만들지 않는다. 용어 힌트는 말 안에 자연스럽게 넣을 단어이고, 실제 프로젝트 이름이나 파일 이름으로 바꿔도 된다. 바꾸면 `eval/manifest.yaml`(저장소 밖 개인 파일, [README](README.md) 「매니페스트」)의 `terms`도 맞춰 적는다.

- 기준 작업 환경: 프론트엔드(React, Next.js, TypeScript), 백엔드(Node.js, Java·Spring, Python), 인프라(Docker, Kubernetes, AWS, CI/CD)
- AI 코딩 도구: 터미널의 Claude Code
- 메신저: Slack, 카카오톡, Discord. 대화 맥락은 개인 프로젝트(같이 하는 사람, 커뮤니티)
- 문서: GitHub PR·이슈, README, 개발 기록

`holdout` 표시가 있는 10개는 튜닝에 쓰지 않고 최종 확인에만 쓴다.

## Claude Code에 하는 질문·요청 (12, `ai_coding`)

답하거나 요약하지 않고 문장만 정리되는지 확인한다. 질문과 지시 형태를 섞는다.

| ID | 의도 | 용어 힌트 | split |
| --- | --- | --- | --- |
| code-001 | useEffect 의존성 배열을 빼먹으면 어떻게 되는지 묻기 | React, useEffect | dev |
| code-002 | 이 컴포넌트를 리팩터링하고 테스트도 추가해 달라고 요청 | TypeScript, Vitest, React Testing Library | dev |
| code-003 | GitHub Actions 빌드가 왜 실패하는지 로그를 보고 원인을 찾아 달라고 요청 | GitHub Actions, CI | dev |
| code-004 | Next.js App Router에서 서버 액션으로 폼 처리하는 방법 묻기 | Next.js, App Router, Server Action | dev |
| code-005 | 지금 브랜치 변경 사항을 리뷰하고 문제점을 알려 달라고 요청 | diff, PR | dev |
| code-006 | Spring에서 트랜잭션이 안 걸리는 이유 묻기 | Spring Boot, @Transactional | dev |
| code-007 | API 응답이 느린 원인을 찾고 Redis 캐시를 붙이자고 지시 | Redis, latency, Node.js | dev |
| code-008 | 타입 에러 메시지를 읽고 고쳐 달라고 요청 | TypeScript, interface, generic | dev |
| code-009 | Docker 이미지 크기를 줄이는 방법 묻기 | Dockerfile, multi-stage build | dev |
| code-010 | FastAPI 엔드포인트에 인증 미들웨어 추가해 달라고 요청 | FastAPI, middleware, JWT | dev |
| code-011 | 테스트가 가끔 실패하는 원인을 찾고 고쳐 달라고 지시 | flaky test, race condition | holdout |
| code-012 | TanStack Query 캐시 무효화가 안 되는 이유 묻기 | TanStack Query, invalidateQueries | holdout |

## 영어 용어가 많은 설명 (8)

| ID | 의도 | 용어 힌트 | 프로필 | split |
| --- | --- | --- | --- | --- |
| term-001 | Kubernetes 파드가 크래시 루프에 빠진 상황 설명 | Kubernetes, CrashLoopBackOff, kubectl | ai_coding | dev |
| term-002 | Next.js 서버 컴포넌트와 클라이언트 컴포넌트 차이 정리 | Next.js, Server Component, hydration | document | dev |
| term-003 | PostgreSQL 인덱스가 안 타는 이유 설명 | PostgreSQL, EXPLAIN ANALYZE | ai_coding | dev |
| term-004 | GraphQL과 REST 중 무엇을 쓸지 의견 | GraphQL, REST, N+1 | document | dev |
| term-005 | AWS에서 ECS와 Lambda 중 무엇으로 배포할지 비교 | AWS, ECS, Lambda | ai_coding | dev |
| term-006 | 모노레포에서 pnpm workspace와 Turborepo 구성 설명 | pnpm, workspace, Turborepo | document | dev |
| term-007 | OAuth 토큰 갱신 흐름 설명 | OAuth, refresh token, JWT | ai_coding | holdout |
| term-008 | Terraform으로 S3 버킷과 CloudFront 구성 설명 | Terraform, S3, CloudFront | document | holdout |

## 메신저 대화 (8, `messenger`)

개인 프로젝트를 같이 하는 사람이나 커뮤니티에 보내는 메시지.

| ID | 의도 | 앱 | 말투 | split |
| --- | --- | --- | --- | --- |
| msg-001 | 같이 하는 사람에게 이번 주 회의 시간 바꿀 수 있는지 묻기 | Slack | 존댓말 | dev |
| msg-002 | 친구에게 사이드 프로젝트 배포했다고 링크 보내기 | 카카오톡 | 반말 | dev |
| msg-003 | Discord 서버에 새 버전 릴리스 소식 알리기 | Discord | 존댓말 | dev |
| msg-004 | 리뷰 늦어져서 미안하다고 하고 오늘 밤에 보겠다고 하기 | Slack | 존댓말 | dev |
| msg-005 | 버그 재현 방법을 짧게 공유 | Discord | 반말 | dev |
| msg-006 | 다음 주에 바빠서 작업 못 한다고 알리기 | 카카오톡 | 반말 | dev |
| msg-007 | 커뮤니티 질문에 해결 방법 짧게 답하기 | Discord | 존댓말 | holdout |
| msg-008 | 서비스가 잠깐 내려갔다고 공유하고 지금 확인 중이라고 알리기 | Slack | 존댓말 | holdout |

## 문서·PR 설명 (6, `document`)

| ID | 의도 | split |
| --- | --- | --- |
| doc-001 | PR 설명: 무엇을 바꿨고 왜 바꿨는지 | dev |
| doc-002 | PR 설명: 바꾼 것 세 가지를 나열 (목록이 되어야 함) | dev |
| doc-003 | GitHub 이슈: 버그 현상, 재현 방법, 기대 동작 | dev |
| doc-004 | README의 설치 방법 한 문단 | dev |
| doc-005 | 개발 기록: 오늘 한 일과 막힌 점 | dev |
| doc-006 | 설계 메모 한 문단: 왜 이 방식을 골랐는지 | holdout |

## 자기 수정이 들어간 발화 (6)

말하는 도중 일부러 한 번 바꿔 말한다("아 아니다", "아니 그게 아니라", "다시 말하면").

| ID | 의도 | 프로필 | split |
| --- | --- | --- | --- |
| fix-001 | 회의 요일을 말했다가 다른 요일로 정정 | messenger | dev |
| fix-002 | 함수·컴포넌트 이름을 잘못 말했다가 정정 | ai_coding | dev |
| fix-003 | 숫자(타임아웃 값, 포트 번호)를 말했다가 정정 | ai_coding | dev |
| fix-004 | 대상 브랜치 이름을 잘못 말했다가 정정 | document | dev |
| fix-005 | 요청 범위를 말하다가 줄여서 다시 말하기 | ai_coding | dev |
| fix-006 | 만날 장소를 말했다가 정정 | messenger | holdout |

## 외래어 함정 (4)

정착된 외래어가 영어로 바뀌지 않아야 한다.

| ID | 의도 | 한글로 남아야 할 말 | 프로필 | split |
| --- | --- | --- | --- | --- |
| loan-001 | 서버 로그인이 안 된다고 알리기 | 서버, 로그인 | messenger | dev |
| loan-002 | 데이터 백업을 언제 하는지 묻기 | 데이터, 백업 | messenger | dev |
| loan-003 | 버튼 디자인 리뷰 요청 | 버튼, 디자인, 리뷰 | document | dev |
| loan-004 | 메모리 사용량 그래프를 보고 이야기 | 메모리, 그래프 | ai_coding | holdout |

## 짧은 발화 (3)

4단어 이하. LLM을 건너뛰는 경로를 확인한다.

| ID | 의도 | 프로필 | split |
| --- | --- | --- | --- |
| short-001 | "확인했어요" 정도의 답 | messenger | dev |
| short-002 | 커밋해 달라고 한마디 | ai_coding | dev |
| short-003 | 고맙다는 한마디 | messenger | dev |

## 긴 발화 (3, 20초 이상)

중간에 자연스럽게 쉬면서 길게 말한다. 조각 나누기와 조각 간 문맥을 확인한다.

| ID | 의도 | 프로필 | split |
| --- | --- | --- | --- |
| long-001 | 새 기능 요구사항을 Claude Code에 길게 설명 (화면, API, DB 변경 포함) | ai_coding | dev |
| long-002 | 지난주 사이드 프로젝트 진행 상황 공유 | document | dev |
| long-003 | 배포 후 생긴 버그 상황과 지금까지 해 본 것을 길게 설명 | ai_coding | holdout |
