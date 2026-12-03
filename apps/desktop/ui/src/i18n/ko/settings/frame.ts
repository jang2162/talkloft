// 설정 창의 틀: 내비, 내비 아래 상태, 창 밖 변경 토스트, 시작 실패·설정을 읽지 못한 화면(`Settings.tsx`·`frame.ts`).

export const frame = {
  navLabel: "설정",
  nav: {
    home: "홈",
    dictation: "받아쓰기",
    settings: "기본 설정",
    profiles: "프로필",
    dictionary: "사전",
    playground: "플레이그라운드",
    activity: "활동",
    history: "기록",
    stats: "통계",
    manage: "관리",
    apiKeys: "API 키",
    sync: "동기화",
    relay: "릴레이",
    transfer: "가져오기·내보내기",
    troubleshoot: "문제 해결",
    about: "정보",
  },
  attention: "주의 필요",
  /** 내비 아래 녹음 단축키 줄의 앞 글자. */
  record: "녹음",
  /** 준비 상태 요약(트레이 맨 위와 같은 말, `readinessSummary`). */
  readiness: {
    checking: "확인 중",
    ready: "준비됨",
    todos: (count: number) => `할 일 ${count}개`,
  },
  toast: {
    notApplied: "바뀐 설정에 오류가 있어 적용하지 않았어요. 마지막으로 정상이던 설정을 계속 써요.",
    applied: "바뀐 설정을 적용했어요.",
  },
  startupError: {
    title: "Talkloft 를 시작하지 못했어요",
    lede: "아래 이유를 해결한 뒤 앱을 다시 시작하세요.",
    restart: "앱 다시 시작",
  },
  unreadable: {
    title: "설정을 읽지 못해 받아쓰기를 시작하지 않았어요",
    lede: (reason: string) => `사유: ${reason}. 기록·모델·로그는 그대로 있어요. 아래 셋 중 하나를 고르세요.`,
    resetTitle: "기본값으로 초기화",
    // 코드 조각(`settings.db.unreadable-날짜-시각`, CLI 명령)은 화면이 사이에 끼운다.
    resetBefore: "지금 설정 파일은 지우지 않고 ",
    resetFileName: "settings.db.unreadable-날짜-시각",
    resetMiddle: " 으로 옮겨 남긴 뒤, 기본 설정으로 새로 만들고 앱을 다시 시작해요. 저장된 값은 ",
    resetCommand: "talkloft settings export --db <옮긴 파일>",
    resetAfter: " 로 꺼낼 수 있어요.",
    reset: "기본값으로 초기화",
    importTitle: "YAML 가져오기",
    importBefore: "내보낸 설정 파일(",
    importAfter:
      " 등)을 고르면 먼저 검사해요. 통과하면 지금 설정 파일을 옮겨 남기고 고른 설정으로 새로 만들어요. 고르지 않은 몫은 기본 설정이에요. 검사에 실패하면 아무것도 바꾸지 않아요.",
    pickFile: "파일 고르기",
    pickFolder: "폴더 고르기",
    unchanged: "바꾸지 않았어요.",
  },
};
