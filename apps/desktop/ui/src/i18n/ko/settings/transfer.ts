// 「가져오기·내보내기」 화면(`Transfer.tsx`, `screen.ts` 의 몫 이름·변경 출처·미리보기 요약).

export const transfer = {
  title: "가져오기·내보내기",
  intro: "설정을 YAML 파일로 꺼내 고치고 다시 넣어요. 화면이 없는 설정(LLM 제공자, 프롬프트, 프로필 등)도 이렇게 바꿔요.",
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
    added: "더함",
    changed: "바뀜",
    removed: "지움",
    line: (group: string, verb: string) => `${group} ${verb}`,
    reordered: (group: string) => `${group} 순서 바뀜`,
    wholeBody: "(본문 전체)",
    nothing: "바뀌는 것 없음",
    count: (verb: string, n: number) => `${verb} ${n}`,
    orderChanged: "순서 바뀜",
  },
  import: {
    title: "가져오기",
    mode: "가져오는 방식",
    replace: "바꾸기: 고른 몫 전체를 파일 내용으로",
    merge: "합치기: 프로필·사전만. 같은 항목은 바꾸고 새 항목은 끝에 더해요",
    pickFile: "파일 고르기",
    pickFolder: "폴더 고르기",
    rejected: "가져오지 않았어요. 아무것도 바꾸지 않았어요.",
    preview: "이렇게 바뀌어요. 확인하면 한 번에 저장하고 변경 기록에 남겨요.",
    confirm: "가져오기",
    cancel: "취소",
    /** 미리보기를 본 뒤 방식을 바꿈(`importModeChanged`). 미리보기는 고를 때의 방식으로 만든 것이라 버린다. */
    modeChanged: "가져오는 방식을 바꿔서 미리보기를 닫았어요. 이 방식으로 보려면 다시 고르세요.",
    repickFile: "파일 다시 고르기",
    repickFolder: "폴더 다시 고르기",
  },
  export: {
    title: "내보내기",
    hint: "저장된 값만 써요. 정하지 않은 기기 설정 키는 기본값을 주석으로 함께 적어요.",
    pick: "폴더 골라 내보내기",
    conflict: " 에 같은 이름 파일이 있어요. 덮어쓸까요?",
    overwrite: "덮어쓰기",
    cancel: "취소",
    wrote: (files: string) => ` 에 썼어요: ${files}`,
    nothing: "고른 몫에 저장된 값이 없어 쓸 것이 없었어요.",
  },
  changes: {
    title: "변경 기록",
    hint: "가져오기·에이전트 제안 적용·플레이그라운드 저장·되돌리기를 최근 50개까지 남겨요. 화면에서 바꾼 값은 남기지 않아요.",
    loading: "기록을 읽는 중이에요",
    empty: "아직 변경 기록이 없어요",
    undo: "되돌리기",
    undoPreview: (when: string, source: string) =>
      `${when} ${source} 전으로 되돌리면 이렇게 바뀌어요. 그 뒤 화면에서 바꾼 같은 몫의 값도 함께 되돌아가요.`,
    undoBlocked: "되돌리면 설정 검사에 실패해 되돌릴 수 없어요(그 뒤 다른 몫이 바뀌었어요).",
    close: "닫기",
  },
};
