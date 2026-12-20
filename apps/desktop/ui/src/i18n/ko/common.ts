// 설정 창 여러 화면이 같이 쓰는 부품의 문구(`shared.tsx`·`ui.tsx`·`useScreen.tsx`, `screen.ts` 의 칸 저장 결과).

import { withParticle } from "./particle.ts";

export const common = {
  loading: "불러오는 중이에요",
  retry: "다시 시도",
  defaultBadge: "기본값",
  none: "없음",
  inUse: "쓰는 중",
  readinessChecking: "준비 상태를 확인하는 중이에요",
  readyToDictate: "받아쓸 준비가 됐어요.",
  /** 릴레이 토큰을 받은 서버가 아닌 주소(D-93). 키 상태·연결 확인이 같이 쓴다. */
  tokenOtherServer: "이 주소는 토큰을 받은 서버가 아니에요. 릴레이에 다시 연결하세요.",
  /** 앱이 제 비밀을 두는 키 이름(D-94). */
  secretNameReserved: "이 이름은 앱이 쓰는 자리라 키로 쓸 수 없어요. 다른 이름을 쓰세요.",
  /** 릴레이 토큰(이나 받은 서버의 기록)을 읽지 못했다. */
  tokenUnreadable: "토큰을 읽지 못했어요. 릴레이에 다시 연결하세요.",
  keysChecking: "키를 확인하는 중이에요",
  keyStateMissing: "키 상태를 찾지 못했어요. 「API 키」 화면에서 확인해 주세요.",
  /** 내비 배지의 읽는 글자(「주의 필요 3개」). */
  navCount: (label: string, count: number) => `${label} ${count}개`,
  changedTitle: "기본값에서 바뀜",
  changed: "바뀜",
  resetField: (field: string) => `${field} 기본값으로 되돌리기`,
  savedCheck: "저장됨",
  closeNotice: "알림 닫기",
  /** 확인 단계(`ConfirmStep`)의 물러서는 단추. */
  cancel: "취소",
  /** 칸 하나의 저장 결과(`savedMessage`). */
  saved: "저장했어요.",
  savedWithWarnings: "저장했어요. 확인할 것이 있어요.",
  notSaved: "저장하지 않았어요.",
  saveFailed: (reason: string) => `저장하지 못했어요: ${reason}`,
  /** 단축키 칸(`HotkeyRecorder.tsx`, `logic.ts` 의 기록 결과). */
  hotkey: {
    change: "단축키 바꾸기",
    stop: "그만두기",
    stopLabel: (label: string) => `${label} 기록 그만두기`,
    changeLabel: (label: string, spoken: string) => `${label} 단축키 ${spoken}, 눌러서 바꾸기`,
    pressKeys: "키를 누르세요…",
    recording: "새 단축키를 누르세요. 수정 키만 쓰려면 눌렀다 떼면 돼요. Esc 를 누르면 그만둬요.",
    remove: (label: string) => `${label} 단축키 제거`,
    /** 다른 단축키와 같은 키라 쓰지 않는 줄의 까닭(`yieldsToText`). 상대 이름은 단축키 줄의 이름이거나 아래 둘이다. */
    yieldsTo: (name: string) => `${name}${withParticle(name)} 같은 키라서 지금은 쓰지 않아요`,
    ownerProfile: (name: string) => `${name} 프로필`,
    ownerDropSelection: "선택 텍스트 빼기",
    cancelled: "바꾸지 않았어요",
    timedOut: "10초 동안 누른 키가 없어 그만뒀어요",
  },
};
