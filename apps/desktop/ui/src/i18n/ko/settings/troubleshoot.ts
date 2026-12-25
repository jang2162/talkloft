// 「문제 해결」 화면(`Troubleshoot.tsx`, `screen.ts` `contentDebugView`).

export const troubleshoot = {
  title: "문제 해결",
  contentDebug: {
    title: "내용 디버그 모드",
    unavailable: "로그를 기록할 수 없어 사용할 수 없습니다.",
    on: (until: string) => `켜짐. ${until}까지 받아쓴 내용을 별도 로그 파일에 저장합니다.`,
    off: "꺼짐. 받아쓴 내용은 로그에 남지 않습니다.",
    oneHour: "1시간 켜기",
    oneDay: "24시간 켜기",
    turnOff: "끄기",
    /** 설명(가운데에 로그 파일 이름 코드가 낀다). */
    aboutBefore: "켜면 받아쓴 내용을 ",
    aboutFile: "logs/content-날짜.log",
    aboutAfter:
      "에 저장하고 트레이 아이콘에 빨간 점을 표시합니다. 정한 시간이 지나면 꺼지고, 로그는 24시간 뒤 삭제됩니다. 창 제목, 클립보드, API 키는 저장하지 않습니다.",
  },
  diagnostics: {
    title: "진단 정보 내보내기",
    intro: "로그, 설정 사본, 시스템 정보를 zip 파일로 저장합니다. 외부로 전송하지 않습니다.",
    showFiles: "포함할 파일 보기",
    withheld: " (설정 사본 대신 이유만 포함)",
    excluded: (list: string) => `포함하지 않는 것: ${list}`,
    includeContent: "내용 디버그 로그 포함",
    includeContentHint: "받아쓴 내용이 들어 있습니다.",
    making: "만드는 중",
    make: "저장 위치 선택",
    made: "저장했습니다: ",
    skipped: (n: number) => ` (그동안 삭제된 파일 ${n}개 제외)`,
  },
};
