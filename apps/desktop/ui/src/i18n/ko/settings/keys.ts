// 「API 키」 화면과 키 줄(`ApiKeys.tsx` `KeyRow`, `screen.ts` `apiKeyText`·`apiKeyLabels`). 「정리」·「음성 인식」 탭도 이 줄을 그린다.

export const keys = {
  title: "API 키",
  intro: "키는 OS 보안 저장소에만 저장됩니다.",
  emptyTitle: "키를 사용하는 제공자가 없습니다",
  /** 빈 상태 안내(가운데에 `api_key: keychain:이름` 코드가 낀다). */
  emptyBefore: "제공자 설정에 ",
  emptyCode: "api_key: keychain:이름",
  emptyAfter: " 항목을 적고 가져오면 여기에 표시됩니다.",
  reason: (reason: string) => `이유: ${reason}`,
  details: "자세히",
  reference: "설정의 참조: ",
  replace: "새 키로 교체",
  paste: "키 붙여넣기",
  save: "저장",
  delete: "삭제",
  /** 「지우기」 확인 단계. 보안 저장소의 키는 지우면 앱 어디에도 남지 않는다. */
  deleteConfirm: (title: string) => `${title} 키를 삭제할까요? 삭제한 키는 되찾을 수 없습니다.`,
  /** 입력 칸의 이름(`aria-label`). 보이는 주 줄 이름(제공자)을 따른다. */
  input: (title: string) => `${title} 키`,
  state: {
    present: "설정됨",
    missing: "설정 안 됨",
    unreadable: "읽지 못함",
    otherServer: "다른 서버",
    reserved: "사용할 수 없는 이름",
    otherServerProviders: (names: string) => `(해당 제공자: ${names})`,
    envPresent: (name: string) => `환경 변수 ${name}에서 읽습니다`,
    envMissing: (name: string) => `환경 변수 ${name} 누락`,
    envUnreadable: (name: string) => `환경 변수 ${name} 읽기 실패`,
  },
};
