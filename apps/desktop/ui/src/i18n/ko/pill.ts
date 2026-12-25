// 녹음 알약 문구(`pill/Pill.tsx`·`pill/view.ts`, D-70 작업 C). 알림 본문은 `notice.ts` 몫이다.

const chars = (n: number) => `${n.toLocaleString("ko-KR")}자`;

export const pill = {
  /** 프로필 없이 녹음할 때 이름 자리. */
  noProfile: "받아쓰기",
  recording: "녹음 중",
  elapsed: "녹음한 시간",
  partial: "지금까지 받아쓴 것",
  listening: "듣고 있어요",
  /** 녹음 중 단추. `preview` 는 이번 글만 미리보기로 켜고 끄고, `done` 은 녹음을 끝내고 제출한다. */
  preview: "미리보기",
  done: "완료",
  /** 늘 미리보기로 열리는 녹음(프로필, 명령 방식, 고칠 수 없는 선택)에서 「미리보기」 단추 자리에 두는 글. */
  opensInPreview: "미리보기로 열려요",
  /** 앞 발화의 미리보기 패널이 이 녹음이 끝나기를 기다린다. */
  previewWaiting: "앞 글이 확인을 기다려요",
  /** 처리 단계 이름. */
  stage: {
    transcribing: "받아쓰는 중",
    cleaning: "정리 중",
    loadingModel: "모델을 올리는 중",
    /** 통합 처리(D-74): 키를 뗀 뒤 릴레이가 꼬리 전사와 정리를 한 번에 하는 동안. */
    relay: "릴레이에서 처리 중",
  },
  /** 프로필을 고른 길(`ProfilePick`)의 작은 표시. 기본 프로필이면 없다. */
  pick: {
    hotkey: { mark: "단축키", label: "전용 단축키로 고른 프로필" },
    app_match: { mark: "앱", label: "지금 앱에 맞춰 고른 프로필" },
  },
  /** 녹음 줄의 선택 텍스트 칩(D-20). `…Mark` 는 알약 줄의 짧은 글자라 영어는 숫자만이다(조각 텍스트 자리를 지킨다). */
  selection: {
    commandMark: (n: number) => `고칠 ${chars(n)}`,
    commandLabel: (n: number) => `선택 텍스트 ${chars(n)}를 말한 대로 고쳐요`,
    commandNotice: (provider: string) => `선택 텍스트를 고칠 때 ${provider}에 보내요`,
    contextMark: (n: number) => chars(n),
    contextLabel: (n: number) => `선택 텍스트 ${chars(n)} 포함 — Backspace 로 이번 발화에서 빼요`,
    contextNotice: (provider: string) => `선택 텍스트를 정리할 때 ${provider}에 보내요 · Backspace 로 빼기`,
    /** 통합 처리(D-74): 맥락은 세션을 열 때 릴레이로 가고, Backspace 는 결과에서만 뺀다(이미 간 것은 되돌리지 못한다). */
    contextRelayNotice: (relay: string) => `선택 텍스트를 받아쓰는 동안 릴레이(${relay})에 보내요 · Backspace 로 결과에서 빼기`,
  },
  /** 알림 아래 할 일 힌트. `paste` 는 키캡(⌘V) 뒤에 잇는다. */
  hint: {
    paste: "로 넣기",
    todos: (mac: boolean) => `${mac ? "메뉴 막대" : "트레이"} 아이콘의 할 일을 봐 주세요`,
  },
};
