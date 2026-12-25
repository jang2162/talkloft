// 미리보기 패널 문구(`preview/Preview.tsx`·`preview/view.ts`, D-70 작업 C). 키캡의 키(「↵」「⌘E」)는 문구가 아니라 두 언어가
// 같고, 하는 일만 여기 있다.

import { subjectParticle } from "./particle.ts";

export const preview = {
  /** 키캡·모든 키 겹침의 「하는 일」. */
  keys: {
    stop: "멈추기",
    choose: "고르기",
    insertChoice: "넣기",
    back: "돌아가기",
    cancel: "취소",
    newline: "줄바꿈",
    undo: "되돌리기",
    redo: "다시 하기",
    reclean: "다른 프로필로 다시 정리",
    /** 전역 단축키라 패널은 무슨 키인지 모른다. 이름으로 부른다. */
    recordKey: "녹음 단축키",
    append: "커서 자리에 이어 말하기",
    recordKeySelected: "고르고 녹음 단축키",
    respeak: "고른 부분 다시 말하기",
    keepOnClipboard: "클립보드에 남기기",
    replaceSelection: "선택을 바꾸기",
    replaceAndEnter: "바꾸고 Enter",
    insert: "입력",
    insertAndSend: "입력 후 전송",
  },
  /** 말로 고치는 목적(`EditPurpose`). */
  purposes: {
    edit_all: "전체 내용 수정",
    edit_selection: "선택영역 수정",
    respeak: "다시 녹음",
    append: "커서에 추가",
  },
  /** 명령 방식 패널의 두 칸 제목(D-20). */
  columns: { original: "원래 선택", rewritten: "새 텍스트" },
  commandNotEditable: "편집할 수 없는 곳이라 바꾸지 않고 클립보드에만 남겨요",
  /**
   * 위쪽 줄(D-68). 굵게 그리는 앱 이름(`target`) 앞에 `…Before`, 뒤에 한 칸 띄고 나머지를 잇는다. 한국어는 앞 조각이 비고,
   * 영어는 앞에 온다(「Into **Slack**」). 칩이 셋이면 머리 줄이 좁아 앞 조각은 짧게 둔다 — 길면 앱 이름까지 줄임표에 잘린다.
   */
  head: {
    originalApp: "녹음을 시작한 앱",
    replaceBefore: "",
    replaceSelection: "의 선택을 바꿔요",
    keepOnClipboard: "클립보드에 남겨요",
    insertBefore: "",
    insert: "에 넣어요",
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
  },
  /** 패널이 열린 동안 끝난 다른 받아쓰기의 알림. */
  behind: (text: string) => `다른 받아쓰기: ${text}`,
  /** 한 번 보일 알림(`PreviewNote`, 화면만 아는 `LocalNote`). */
  notes: {
    discarded_edits: (n: number) => `고친 것 ${n}개를 버리고 다시 정리했어요`,
    reclean_failed: "다시 정리하지 못했어요",
    nothing_heard: "들리지 않았어요",
    needs_selection: "고칠 부분을 먼저 선택해 주세요",
    nothing_to_edit: "고칠 글이 없어요",
    llm_off: "이 프로필은 LLM 정리를 꺼 두어 말로 시켜서 고칠 수 없어요",
    voice_raw: "말한 것을 정리하지 못해 받아쓴 그대로 넣었어요",
    stale: "그사이 글이 바뀌어 결과를 넣지 않았어요",
  },
  /** 음성 수정이 실패했을 때(`VoiceFailure`). */
  failed: {
    unchanged: (reason: string) => `${reason}. 글은 그대로예요`,
    reasons: {
      not_transcribed: "말을 받아쓰지 못했어요",
      no_place: "고칠 부분의 선택이 풀렸어요",
      llm_off: "이 프로필은 LLM 정리를 꺼 두었어요",
      no_provider: "정리에 쓸 모델이 없어요",
      no_key: "API 키가 없거나 맞지 않아요",
      timeout: "시간 안에 답이 오지 않았어요",
      bad_answer: "쓸 수 있는 답이 오지 않았어요",
      unavailable: "모델에 연결하지 못했어요",
    },
    heard: "알아들은 말",
    retry: "다시 시도",
    /** 알아들은 말로 다른 목적을 실행하는 단추. 새로 녹음하지 않는다. */
    retryAs: {
      edit_all: "전체 내용 수정",
      edit_selection: "선택영역 수정",
      respeak: "선택을 이 말로 바꾸기",
      append: "이 말을 커서에 넣기",
    },
  },
  /** 성공한 음성 수정. */
  applied: (purpose: string) => `${purpose}${subjectParticle(purpose) === "이" ? "으로" : "로"} 적용`,
  /** 화면의 이름표(`aria-label`)·글자. */
  ui: {
    editor: "입력할 글",
    /** 음성 수정을 하는 동안 글이 잠긴 까닭(화면 낭독기가 읽는다). */
    editorLocked: "음성 수정이 끝날 때까지 고칠 수 없어요",
    /** 선택한 글 옆의 단추 묶음과 그 안의 짧은 이름. */
    selectionBar: "선택한 글 고치기",
    editSelection: "수정",
    chips: "번호 키로 다른 프로필로 다시 정리",
    moreChips: (n: number) => `프로필 ${n}개 더(번호 키로 고름)`,
    info: "이 발화의 처리 요약",
    allKeys: "모든 키",
    allKeysOpened: "모든 키를 펼쳤어요",
    closeHelp: "로 닫기",
  },
};
