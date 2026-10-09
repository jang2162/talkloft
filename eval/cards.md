# 녹음 의도 카드

카드의 "의도"만 보고 평소처럼 말한다. 문장을 미리 만들지 않는다. 용어 힌트는 말 안에 자연스럽게 넣을 단어이고, 필요하면 내 실제 프로젝트 용어로 바꿔도 된다. 바꾸면 `manifest.yaml`의 `terms`도 맞춰 적는다.

`holdout` 표시가 있는 10개는 튜닝에 쓰지 않고 최종 확인에만 쓴다.

## AI 코딩 도구에 하는 질문·요청 (12, `ai_coding`)

답하거나 요약하지 않고 문장만 정리되는지 확인한다. 질문과 지시 형태를 섞는다.

| ID | 의도 | 용어 힌트 | split |
| --- | --- | --- | --- |
| code-001 | useEffect 의존성 배열을 빼먹으면 어떻게 되는지 묻기 | React, useEffect | dev |
| code-002 | 이 함수를 리팩터링하고 테스트도 추가해 달라고 요청 | TypeScript, Jest | dev |
| code-003 | 빌드가 왜 실패하는지 로그를 보고 원인을 찾아 달라고 요청 | CI, GitHub Actions | dev |
| code-004 | Rust에서 async trait을 dyn으로 쓰는 방법 묻기 | Rust, async-trait, Arc | dev |
| code-005 | 이 PR 변경 사항을 리뷰하고 문제점을 알려 달라고 요청 | PR, diff | dev |
| code-006 | SQLite에서 WAL 모드를 켜는 이유 묻기 | SQLite, WAL | dev |
| code-007 | API 응답이 느린 원인을 찾고 캐시를 붙이자고 지시 | Redis, latency | dev |
| code-008 | 타입 에러 메시지를 읽고 고쳐 달라고 요청 | TypeScript, interface | dev |
| code-009 | 도커 이미지 크기를 줄이는 방법 묻기 | Docker, multi-stage build | dev |
| code-010 | 이 정규식이 왜 안 맞는지 설명해 달라고 요청 | regex, lookahead | dev |
| code-011 | 테스트가 가끔 실패하는 원인을 찾고 고쳐 달라고 지시 | flaky test, race condition | holdout |
| code-012 | Tauri 앱에서 전역 단축키를 등록하는 방법 묻기 | Tauri, global shortcut | holdout |

## 영어 용어가 많은 설명 (8)

| ID | 의도 | 용어 힌트 | 프로필 | split |
| --- | --- | --- | --- | --- |
| term-001 | 쿠버네티스 파드가 크래시 루프에 빠진 상황 설명 | Kubernetes, CrashLoopBackOff, kubectl | ai_coding | dev |
| term-002 | Next.js에서 서버 컴포넌트와 클라이언트 컴포넌트 차이 설명 | Next.js, Server Component | document | dev |
| term-003 | PostgreSQL 인덱스가 안 타는 이유 설명 | PostgreSQL, EXPLAIN ANALYZE | ai_coding | dev |
| term-004 | GraphQL과 REST 중 무엇을 쓸지 의견 | GraphQL, REST, N+1 | document | dev |
| term-005 | 웹소켓 연결이 끊기는 문제와 재연결 방식 설명 | WebSocket, heartbeat | ai_coding | dev |
| term-006 | 모노레포에서 pnpm workspace 구성 설명 | pnpm, workspace, Turborepo | document | dev |
| term-007 | OAuth 토큰 갱신 흐름 설명 | OAuth, refresh token, JWT | ai_coding | holdout |
| term-008 | Whisper와 Qwen3-ASR 비교 결과 공유 | Whisper, Qwen3-ASR, CER | document | holdout |

## 메신저 대화 (8, `messenger`)

| ID | 의도 | 말투 | split |
| --- | --- | --- | --- |
| msg-001 | 동료에게 회의 시간 바꿀 수 있는지 묻기 | 존댓말 | dev |
| msg-002 | 친한 동료에게 점심 뭐 먹을지 묻기 | 반말 | dev |
| msg-003 | 배포 끝났다고 팀 채널에 알리기 | 존댓말 | dev |
| msg-004 | 리뷰 늦어져서 미안하다고 하고 오늘 중에 보겠다고 하기 | 존댓말 | dev |
| msg-005 | 버그 재현 방법을 짧게 공유 | 반말 | dev |
| msg-006 | 내일 휴가라 급한 건 누구에게 연락하라고 안내 | 존댓말 | dev |
| msg-007 | 동료가 보낸 링크 고맙다고 하고 나중에 읽겠다고 하기 | 반말 | holdout |
| msg-008 | 장애 상황 공유하고 지금 확인 중이라고 알리기 | 존댓말 | holdout |

## 문서·PR 설명 (6, `document`)

| ID | 의도 | split |
| --- | --- | --- |
| doc-001 | PR 설명: 무엇을 바꿨고 왜 바꿨는지 | dev |
| doc-002 | PR 설명: 바꾼 것 세 가지를 나열 (목록이 되어야 함) | dev |
| doc-003 | 회의록: 결정 사항과 다음 할 일 | dev |
| doc-004 | 메일: 일정 조정 요청 | dev |
| doc-005 | 장애 회고: 원인, 영향, 재발 방지 | dev |
| doc-006 | 설계 문서 한 문단: 왜 이 방식을 골랐는지 | holdout |

## 자기 수정이 들어간 발화 (6)

말하는 도중 일부러 한 번 바꿔 말한다("아 아니다", "아니 그게 아니라", "다시 말하면").

| ID | 의도 | 프로필 | split |
| --- | --- | --- | --- |
| fix-001 | 회의 요일을 말했다가 다른 요일로 정정 | messenger | dev |
| fix-002 | 함수 이름을 잘못 말했다가 정정 | ai_coding | dev |
| fix-003 | 숫자(타임아웃 값)를 말했다가 정정 | ai_coding | dev |
| fix-004 | 받는 사람을 잘못 말했다가 정정 | document | dev |
| fix-005 | 요청 내용을 말하다가 범위를 줄여 다시 말하기 | ai_coding | dev |
| fix-006 | 장소를 말했다가 정정 | messenger | holdout |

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
| short-001 | "확인했습니다" 정도의 답 | messenger | dev |
| short-002 | 커밋해 달라고 한마디 | ai_coding | dev |
| short-003 | 고맙다는 한마디 | messenger | dev |

## 긴 발화 (3, 20초 이상)

중간에 자연스럽게 쉬면서 길게 말한다. 조각 나누기와 조각 간 문맥을 확인한다.

| ID | 의도 | 프로필 | split |
| --- | --- | --- | --- |
| long-001 | 새 기능 요구사항을 AI 코딩 도구에 길게 설명 | ai_coding | dev |
| long-002 | 지난주에 한 일을 팀에 공유 | document | dev |
| long-003 | 버그 상황과 지금까지 해 본 것을 길게 설명 | ai_coding | holdout |
