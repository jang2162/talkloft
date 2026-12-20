// 「API 키」 화면과 키 줄(`ApiKeys.tsx` `KeyRow`, `screen.ts` `apiKeyText`·`apiKeyLabels`). 「정리」·「음성 인식」 탭도 이 줄을 그린다.

export const keys = {
  title: "API 키",
  intro: "LLM 정리와 원격 음성 인식에 쓰는 키예요. OS 보안 저장소에만 둬요.",
  emptyTitle: "키를 쓰는 제공자가 없어요",
  /** 빈 상태 안내(가운데에 `api_key: keychain:이름` 코드가 낀다). */
  emptyBefore: "제공자 설정에 ",
  emptyCode: "api_key: keychain:이름",
  emptyAfter: " 을 적어 가져오면 여기에 나와요.",
  reason: (reason: string) => `이유: ${reason}`,
  details: "자세히",
  reference: "설정의 참조: ",
  replace: "새 키로 바꾸기",
  paste: "키 붙여넣기",
  save: "저장",
  delete: "지우기",
  /** 「지우기」 확인 단계. 보안 저장소의 키는 지우면 앱 어디에도 남지 않는다. */
  deleteConfirm: (title: string) => `${title} 키를 보안 저장소에서 지울까요? 지운 키는 되찾을 수 없어요.`,
  /** 입력 칸의 이름(`aria-label`). 보이는 주 줄 이름(제공자)을 따른다. */
  input: (title: string) => `${title} 키`,
  state: {
    present: "넣어 둠",
    missing: "아직 없음",
    unreadable: "읽지 못함",
    otherServer: "다른 서버",
    reserved: "쓸 수 없는 이름",
    otherServerProviders: (names: string) => `(해당 제공자: ${names})`,
    envPresent: (name: string) => `환경 변수 ${name} 에서 읽어요`,
    envMissing: (name: string) => `환경 변수 ${name} 가 없어요`,
    envUnreadable: (name: string) => `환경 변수 ${name} 를 읽지 못함`,
  },
};
