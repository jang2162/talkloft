// 「문제 해결」 화면(`Troubleshoot.tsx`, `screen.ts` `contentDebugView`).

export const troubleshoot = {
  title: "문제 해결",
  intro: "문제를 알릴 때 쓸 로그와 진단 정보예요. 앱은 이것을 어디에도 보내지 않아요.",
  contentDebug: {
    title: "내용 디버그 모드",
    unavailable: "로그를 걸지 못해 쓸 수 없어요.",
    on: (until: string) => `켜져 있어요. ${until}까지 받아쓴 내용을 별도 로그 파일에 남겨요.`,
    off: "꺼져 있어요. 받아쓴 내용은 로그에 남지 않아요.",
    oneHour: "1시간 켜기",
    oneDay: "24시간 켜기",
    turnOff: "끄기",
    /** 설명(가운데에 로그 파일 이름 코드가 낀다). */
    aboutBefore: "켜져 있는 동안 받아쓴 내용을 ",
    aboutFile: "logs/content-날짜.log",
    aboutAfter:
      " 에만 따로 남기고, 트레이 아이콘에 빨간 점을 붙여요. 정한 시간이 지나면 저절로 꺼지고, 내용 로그는 꺼진 뒤 24시간이 지나면 지워져요. 창 제목·클립보드·API 키는 켜져 있어도 남기지 않아요.",
  },
  diagnostics: {
    title: "진단 정보 내보내기",
    intro: "로그·설정 사본·시스템 정보를 zip 파일 하나로 만들어요. 어디에도 보내지 않아요.",
    showFiles: "포함할 파일 보기",
    withheld: " (설정 사본 대신 이유만 넣어요)",
    excluded: (list: string) => `넣지 않는 것: ${list}`,
    includeContent: "내용 디버그 로그도 넣기 (받아쓴 내용이 들어 있어요)",
    making: "만드는 중…",
    make: "저장할 곳 골라 만들기",
    made: "만들었어요: ",
    skipped: (n: number) => ` (그사이 지워진 파일 ${n}개는 빠졌어요)`,
  },
};
