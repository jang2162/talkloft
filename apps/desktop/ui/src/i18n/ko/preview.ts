// 미리보기 패널 문구(`preview/Preview.tsx`·`preview/view.ts`, D-70 작업 C). 키캡의 키(「↵」「⌘E」)는 문구가 아니라 두 언어가
// 같고, 하는 일만 여기 있다.

export const preview = {
  /** 키캡·모든 키 겹침의 「하는 일」. */
  keys: {
    stop: "중지",
    choose: "선택",
    insertChoice: "입력",
    back: "돌아가기",
    cancel: "취소",
    newline: "줄바꿈",
    undo: "실행 취소",
    redo: "다시 실행",
    reclean: "다른 프로필로 다시 정리",
    /** 전역 단축키라 패널은 무슨 키인지 모른다. 이름으로 부른다. */
    recordKey: "녹음 단축키",
    append: "커서 위치에 이어 말하기",
    recordKeySelected: "선택하고 녹음 단축키",
    respeak: "선택한 부분 다시 말하기",
    keepOnClipboard: "클립보드에 남기기",
    replaceSelection: "선택 텍스트 바꾸기",
    replaceAndEnter: "바꾸고 Enter",
    insert: "입력",
    insertAndSend: "입력 후 전송",
  },
  /** 말로 고치는 목적(`EditPurpose`). */
  purposes: {
    edit_all: "전체 내용 수정",
    edit_selection: "선택영역 수정",
    respeak: "다시 녹음",
    append: "커서 위치에 추가",
  },
  /** 명령 방식 패널의 두 칸 제목(D-20). */
  columns: { original: "원래 선택", rewritten: "새 텍스트" },
  commandNotEditable: "편집할 수 없는 곳이라 클립보드에만 복사합니다",
  /**
   * 위쪽 줄(D-68). 굵게 그리는 앱 이름(`target`) 앞에 `…Before`, 뒤에 한 칸 띄고 나머지를 잇는다. 한국어는 앞 조각이 비고,
   * 영어는 앞에 온다(「Into **Slack**」). 칩이 셋이면 머리 줄이 좁아 앞 조각은 짧게 둔다 — 길면 앱 이름까지 줄임표에 잘린다.
   */
  head: {
    originalApp: "녹음을 시작한 앱",
    replaceBefore: "",
    replaceSelection: "의 선택 텍스트를 바꿉니다",
    keepOnClipboard: "클립보드에 복사합니다",
    insertBefore: "",
    insert: "에 입력합니다",
    cleanupFailed: "정리 실패 · 원문",
  },
  /** 정보 요약 줄(D-17·D-68). */
  summary: {
    noCleanup: "정리 안 함",
    cleanupFailed: "정리 실패(원문)",
    tooShort: "짧아서 정리 안 함",
    noChain: "정리 체인 없음",
    cleanupOff: "정리 꺼짐",
    none: "없음",
    prompt: (version: string, base: string) => `${version} (기본 ${base})`,
    noLlm: "LLM 호출 없음",
    cleanup: (value: string) => `정리: ${value}`,
    stt: (value: string) => `음성 인식: ${value}`,
    unknown: "알 수 없음",
    replacements: (value: string) => `사전 치환: ${value}`,
    promptLine: (value: string) => `프롬프트: ${value}`,
  },
  /** 다른 앱으로 갔을 때 묻는 안내. */
  ask: {
    currentApp: "현재 앱",
    text: (from: string, now: string) => `${from}${from.endsWith("앱") ? "이" : " 앱이"} 더 이상 앞에 없습니다. ${from}에 입력할까요, ${now}에 입력할까요?`,
    original: "원래 앱에 입력",
    current: "현재 앱에 입력",
  },
  waiting: (n: number) => `대기 중인 받아쓰기 ${n}개. 이 미리보기를 종료하면 이어서 입력합니다`,
  /** 패널 안의 작업 표시(D-61). `profile` 은 보일 프로필 이름. */
  busy: {
    loadingModel: (profile: string) => `모델 불러오는 중 · ${profile}`,
    recleaning: (profile: string) => `정리 중 · ${profile}`,
  },
  /** 패널이 열린 동안 끝난 다른 받아쓰기의 알림. */
  behind: (text: string) => `다른 받아쓰기: ${text}`,
  /** 한 번 보일 알림(`PreviewNote`, 화면만 아는 `LocalNote`). */
  notes: {
    discarded_edits: (n: number) => `수정 ${n}개를 버리고 다시 정리했습니다`,
    reclean_failed: "다시 정리하지 못했습니다",
    nothing_heard: "인식된 말이 없습니다",
    needs_selection: "수정할 부분을 먼저 선택하세요",
    nothing_to_edit: "수정할 글이 없습니다",
    llm_off: "이 프로필은 LLM 정리가 꺼져 있어 음성으로 수정할 수 없습니다",
    voice_raw: "정리하지 못해 받아쓴 그대로 입력했습니다",
    stale: "그사이 글이 변경되어 결과를 적용하지 않았습니다",
  },
  /** 음성 수정이 실패했을 때(`VoiceFailure`). */
  failed: {
    unchanged: (reason: string) => `${reason}. 글은 그대로입니다`,
    reasons: {
      not_transcribed: "말을 받아쓰지 못했습니다",
      no_place: "수정할 부분의 선택이 해제되었습니다",
      llm_off: "이 프로필은 LLM 정리가 꺼져 있습니다",
      no_provider: "정리에 사용할 모델이 없습니다",
      no_key: "API 키가 없거나 올바르지 않습니다",
      timeout: "제한 시간 안에 응답이 없습니다",
      bad_answer: "사용할 수 있는 응답을 받지 못했습니다",
      unavailable: "모델에 연결하지 못했습니다",
    },
    heard: "인식한 말",
    retry: "다시 시도",
    /** 알아들은 말로 다른 목적을 실행하는 단추. 새로 녹음하지 않는다. */
    retryAs: {
      edit_all: "전체 내용 수정",
      edit_selection: "선택영역 수정",
      respeak: "선택 부분을 이 말로 변경",
      append: "이 말을 커서 위치에 삽입",
    },
  },
  /** 성공한 음성 수정. */
  applied: (purpose: string) => `적용: ${purpose}`,
  /** 화면의 이름표(`aria-label`)·글자. */
  ui: {
    editor: "입력할 글",
    /** 음성 수정을 하는 동안 글이 잠긴 까닭(화면 낭독기가 읽는다). */
    editorLocked: "음성 수정이 끝날 때까지 수정할 수 없습니다",
    /** 선택한 글 옆의 단추 묶음과 그 안의 짧은 이름. */
    selectionBar: "선택한 글 수정",
    editSelection: "수정",
    chips: "번호 키로 다른 프로필로 다시 정리",
    moreChips: (n: number) => `프로필 ${n}개 더(번호 키로 선택)`,
    info: "이 받아쓰기의 처리 요약",
    allKeys: "모든 키",
    allKeysOpened: "모든 키를 표시했습니다",
    closeHelp: "로 닫기",
  },
};
