// 「가져오기·내보내기」 화면(`Transfer.tsx`, `screen.ts` 의 몫 이름·변경 출처·미리보기 요약).

export const transfer = {
  title: "가져오기·내보내기",
  intro: "화면에 없는 설정(LLM 제공자, 프롬프트 등)은 파일로 내보내 수정한 뒤 가져오세요.",
  /** 설정의 몫(`part`). 칸 오류의 위치에도 쓴다. */
  parts: {
    config: "기기 설정",
    profiles: "프로필",
    dictionary: "사전",
    prompt_rules: "프롬프트 공통 지침",
    prompt_styles: "프롬프트 스타일",
    prompt_examples: "프롬프트 예시",
  },
  /** 변경 기록의 출처(`source`). */
  sources: {
    import: "가져오기",
    agent_apply: "에이전트 제안 적용",
    undo: "되돌리기",
    playground: "플레이그라운드",
    sync: "동기화(다른 기기)",
  },
  /** 미리보기 요약(`previewSummary`). */
  summary: {
    groups: { keys: "키", profiles: "프로필", vocabulary: "용어", replacements: "치환" },
    added: "추가",
    changed: "변경됨",
    removed: "삭제",
    line: (group: string, verb: string) => `${group} ${verb}`,
    reordered: (group: string) => `${group} 순서 변경됨`,
    wholeBody: "(본문 전체)",
    nothing: "변경 없음",
    count: (verb: string, n: number) => `${verb} ${n}`,
    orderChanged: "순서 변경됨",
  },
  import: {
    title: "가져오기",
    mode: "가져오는 방식",
    replace: "덮어쓰기: 선택한 항목 전체를 파일 내용으로 바꿉니다",
    merge: "병합: 프로필과 사전만 지원합니다. 같은 항목은 덮어쓰고 새 항목은 끝에 추가합니다",
    pickFile: "파일 선택",
    pickFolder: "폴더 선택",
    rejected: "파일을 가져오지 못했습니다. 변경된 설정은 없습니다.",
    preview: "아래와 같이 변경됩니다.",
    confirm: "가져오기",
    cancel: "취소",
    /** 미리보기를 본 뒤 방식을 바꿈(`importModeChanged`). 미리보기는 고를 때의 방식으로 만든 것이라 버린다. */
    modeChanged: "가져오는 방식을 변경해 미리보기를 닫았습니다. 다시 선택하세요.",
    repickFile: "파일 다시 선택",
    repickFolder: "폴더 다시 선택",
  },
  export: {
    title: "내보내기",
    hint: "저장된 값만 내보냅니다. 설정하지 않은 값은 기본값을 주석으로 적습니다.",
    pick: "폴더 선택 후 내보내기",
    overwriteConfirm: "이름이 같은 파일을 덮어쓸까요?",
    overwrite: "덮어쓰기",
    cancel: "취소",
    wrote: (files: string) => `에 저장했습니다: ${files}`,
    nothing: "선택한 항목에 저장된 값이 없어 내보내지 않았습니다.",
  },
  changes: {
    title: "변경 기록",
    hint: "최근 50개까지 보관합니다. 화면에서 변경한 값은 남지 않습니다.",
    loading: "변경 기록 불러오는 중",
    empty: "변경 기록이 없습니다",
    undo: "되돌리기",
    undoPreview: (when: string, source: string) =>
      `${when} ${source} 이전으로 되돌리면 아래와 같이 변경됩니다. 그 뒤 화면에서 변경한 값도 함께 되돌아갑니다.`,
    undoBlocked: "그 뒤에 변경한 다른 설정과 맞지 않아 되돌릴 수 없습니다.",
    close: "닫기",
  },
};
