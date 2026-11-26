// 「사전」 화면(`Dictionary.tsx`, `dictionaryLogic.ts`).

export const dictionary = {
  title: "사전",
  intro: "자주 쓰는 용어를 알려 주고, 잘못 들은 말을 바로잡아요.",
  loading: "사전을 읽는 중이에요",
  foot: "긴 말부터 적용해요. 조사가 붙어도 바꿔요(리액트를 → React를). 행을 누르면 고쳐요.",
  terms: {
    title: "용어",
    hint: "음성 인식과 정리에 함께 알려 줘요 · 앞쪽이 우선",
    list: "용어 목록",
    remove: (term: string) => `${term} 지우기`,
    add: "더할 용어",
    placeholderEmpty: "아직 용어가 없어요. 용어 입력 후 Enter…",
    placeholder: "용어 입력 후 Enter…",
  },
  rules: {
    title: "치환 규칙",
    search: "규칙 찾기",
    emptyTitle: "아직 치환 규칙이 없어요",
    emptyHint: "위 칸에 찾을 말과 바꿀 말을 넣고 Enter 를 눌러요.",
    noMatch: (query: string) => `「${query}」에 맞는 규칙이 없어요`,
    list: "치환 규칙 목록",
    match: "찾을 말",
    to: "바꿀 말",
    add: "더하기",
    existing: (to: string) => `이미 있는 규칙이에요(→ ${to}). 더하면 그 규칙을 바꿔요.`,
    edit: (match: string) => `${match} 규칙 고치기`,
    remove: (match: string) => `${match} 규칙 지우기`,
    emptyMatch: "찾을 말이 비었어요. 저장하지 않았어요.",
    regex: "정규식",
    particles: "조사 살리기",
    close: "닫기",
    /** 방식 칩(기본값과 다른 것만). */
    chipRegex: "정규식",
    chipNoParticles: "조사 안 살림",
    /** 행 끝의 최근 30일 적용 횟수. */
    hitsNone: "30일간 0회",
    hits: (n: string) => `${n}회`,
  },
};
