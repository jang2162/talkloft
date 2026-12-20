// 미리보기 패널 문구(`preview/Preview.tsx`·`preview/view.ts`, D-70 작업 C). 키캡의 키(「↵」「⌘E」)는 문구가 아니라 두 언어가
// 같고, 하는 일만 여기 있다.

export const preview = {
  /** 키캡·모든 키 겹침의 「하는 일」. */
  keys: {
    stop: "멈추기",
    move: "문장 이동",
    editDone: "고치기 끝",
    editCancel: "고치기 취소",
    editAllDone: "전체 편집 끝",
    editAllCancel: "전체 편집 취소",
    choose: "고르기",
    insertChoice: "넣기",
    back: "돌아가기",
    edit: "고치기",
    cancel: "취소",
    newline: "줄바꿈",
    revert: "원문으로",
    respeak: "다시 말하기",
    reclean: "다른 프로필로 다시 정리",
    delete: "지우기",
    editAll: "전체 편집",
    info: "정보",
    keepOnClipboard: "클립보드에 남기기",
    replaceSelection: "선택을 바꾸기",
    replaceAndEnter: "바꾸고 Enter",
    insert: "입력",
    insertAndSend: "입력+전송",
    /** 키 이름 안의 낱말(「Space 길게」). */
    holdSpace: "Space 길게",
  },
  /** 크게 바뀐 조각의 표시. */
  changes: {
    tone: "말투 바뀜",
    ending: "어미 바뀜",
    words: "많이 바뀜",
  },
  /** 조각에 한 조작의 표시(`op`). */
  ops: {
    edit: "고침",
    revert: "원문",
    delete: "지움",
    respeak: "다시 말함",
  },
  /** 명령 방식 패널의 두 칸 제목(D-20). */
  columns: { original: "원래 선택", rewritten: "새 텍스트" },
  commandNotEditable: "편집할 수 없는 곳이라 바꾸지 않고 클립보드에만 남겨요",
  /**
   * 위쪽 줄(D-68). 굵게 그리는 앱 이름(`target`) 앞에 `…Before`, 뒤에 한 칸 띄고 나머지를 잇는다. 한국어는 앞 조각이 비고,
   * 영어는 앞에 온다(「Into **Slack** · 2 changes」). 칩이 셋이면 머리 줄이 좁아 앞 조각은 짧게 둔다 — 길면 앱 이름까지 줄임표에 잘린다.
   */
  head: {
    originalApp: "녹음을 시작한 앱",
    replaceBefore: "",
    replaceSelection: "의 선택을 바꿔요",
    keepOnClipboard: "클립보드에 남겨요",
    insertBefore: "",
    insert: (changed: number) => `에 넣어요 · ${changed > 0 ? `${changed}곳 바뀜` : "바뀐 곳 없음"}`,
    cleanupFailed: "정리 실패 · 원문",
  },
  /** 정보 요약 줄(D-17·D-68). */
  summary: {
    noCleanup: "정리 안 함",
    cleanupFailed: "정리 실패 — 원문",
    tooShort: "짧아서 정리 안 함",
    noChain: "정리 체인 없음",
    cleanupOff: "정리 끔",
    none: "없음",
    prompt: (version: string, base: string) => `${version} (기본 ${base})`,
    noLlm: "LLM 을 부르지 않음",
    cleanup: (value: string) => `정리: ${value}`,
    stt: (value: string) => `STT: ${value}`,
    unknown: "알 수 없음",
    replacements: (value: string) => `사전 치환: ${value}`,
    promptLine: (value: string) => `프롬프트: ${value}`,
  },
  /** 다른 앱으로 갔을 때 묻는 안내. */
  ask: {
    currentApp: "지금 앱",
    text: (from: string, now: string) => `${from}이(가) 더 이상 앞에 없어요. ${from}으로 돌아가 넣을까요, ${now}에 넣을까요?`,
    original: "원래 앱에 넣기",
    current: "지금 앱에 넣기",
  },
  waiting: (n: number) => `뒤에 기다리는 받아쓰기 ${n}개 — 이 미리보기를 끝내면 이어서 입력해요`,
  /** 패널 안의 작업 표시(D-61). `profile` 은 보일 프로필 이름. */
  busy: {
    loadingModel: (profile: string) => `모델을 올리는 중 · ${profile}`,
    recleaning: (profile: string) => `정리 중 · ${profile}`,
    respeaking: "다시 말하는 중",
    cleaning: "정리 중",
  },
  /** 한 번 보일 알림(`PreviewNote`). */
  notes: {
    discarded_edits: (n: number) => `고친 것 ${n}개를 버리고 다시 정리했어요`,
    reclean_failed: "다시 정리하지 못했어요",
    nothing_heard: "들리지 않았어요",
    respeak_failed: "다시 말한 것을 받아쓰지 못했어요",
    segment_gone: "다시 말한 문장을 찾지 못했어요",
  },
  /** 화면의 이름표(`aria-label`)·글자. */
  ui: {
    editor: "입력할 글",
    /** 음성 수정을 하는 동안 글이 잠긴 까닭(화면 낭독기가 읽는다). */
    editorLocked: "음성 수정이 끝날 때까지 고칠 수 없어요",
    editAll: "전체 편집",
    editSegment: (n: number) => `${n}번 문장 고치기`,
    deleted: "지운 말 ",
    inserted: "넣은 말 ",
    spoken: "말한 그대로: ",
    chips: "번호 키로 다른 프로필로 다시 정리",
    moreChips: (n: number) => `프로필 ${n}개 더(번호 키로 고름)`,
    info: "이 발화의 처리 요약",
    allKeys: "모든 키",
    allKeysOpened: "모든 키를 펼쳤어요",
    closeHelp: "로 닫기",
  },
};
