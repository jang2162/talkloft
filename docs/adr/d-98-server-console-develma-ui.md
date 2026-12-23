# D-98 서버 콘솔의 화면 부품은 `@develma/ui` 를 쓴다

- 상태: 제안 (2026-12-23). 서버 콘솔에 공통 디자인 시스템을 처음 적용하는 것과 강조색·크기·확인 창의 규칙은 사용자가 디자인 시스템 설계에서 정했다. 아래 「결정」의 세부는 작성자 판단이다. 확정되면 [D-91](d-91-unified-server-admin-console.md) 「3. 관리자 콘솔」의 「모양은 데스크톱 설정 창의 색과 카드 꼴을 따른다」를 대체한다.
- 설계: [통합 서버](../guides/design/server.md) 「화면」.

## 결정

1. **`apps/server/ui` 의 단추, 입력, 선택, 카드, 배지, 알림, 창, 빈 상태는 공개 npm 의 `@develma/ui` 로 그린다.** 데스크톱 설정 창(`apps/desktop/ui`)은 바꾸지 않는다.
2. **판을 고정한다**(`0.7.0`). 1.0 전이라 판마다 화면이 바뀔 수 있다. peer 인 `react-aria`·`react-aria-components` 도 고정한다. Tailwind 는 넣지 않는다.
3. **강조색은 [D-90](d-90-logo-accent-color.md) 의 `#00708c`(밝은 모양)와 `#2dc2e0`(어두운 모양)이다.** 회색과 상태 색은 거기서 만든다.
4. **부품의 모양을 앱의 CSS 로 덮지 않는다.** 모자라면 `@develma/ui` 를 고친다.
5. **되돌릴 수 없는 일의 단추는 평소 테두리만 빨갛고, 마지막 확인 창에서만 빨강으로 채운다.**

## 대가

- 화면 파일이 커진다. JS 는 gzip 88KB 에서 141KB, CSS 는 2KB 에서 12KB 다(`pnpm --filter talkloft-server-ui build` 의 출력). 이 파일은 서버 실행 파일에 든다.
- 데스크톱 설정 창과 색조는 같지만 단추 크기와 카드 모양이 조금 다르다.
- `react-aria` 등 npm 의존이 늘어 `notices/npm-licenses.txt` 가 길어진다.
