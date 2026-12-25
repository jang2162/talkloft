// 설정 창 여러 화면이 같이 쓰는 부품의 문구(`shared.tsx`·`ui.tsx`·`useScreen.tsx`, `screen.ts` 의 칸 저장 결과).

import { withParticle } from "./particle.ts";

export const common = {
  loading: "불러오는 중",
  retry: "다시 시도",
  defaultBadge: "기본값",
  none: "없음",
  inUse: "사용 중",
  readinessChecking: "준비 상태 확인 중",
  readyToDictate: "받아쓸 준비가 됐습니다.",
  /** 릴레이 토큰을 받은 서버가 아닌 주소(D-93). 키 상태·연결 확인이 같이 쓴다. */
  tokenOtherServer: "이 주소는 토큰을 받은 서버가 아닙니다. 릴레이에 다시 연결하세요.",
  /** 앱이 제 비밀을 두는 키 이름(D-94). */
  secretNameReserved: "앱에서 사용하는 이름이라 키 이름으로 쓸 수 없습니다. 다른 이름을 입력하세요.",
  /** 릴레이 토큰(이나 받은 서버의 기록)을 읽지 못했다. */
  tokenUnreadable: "토큰을 읽지 못했습니다. 릴레이에 다시 연결하세요.",
  keysChecking: "키 확인 중",
  keyStateMissing: "키 상태를 찾지 못했습니다. ‘API 키’ 화면에서 확인하세요.",
  /** 내비 배지의 읽는 글자(「주의 필요 3개」). */
  navCount: (label: string, count: number) => `${label} ${count}개`,
  changedTitle: "기본값에서 변경됨",
  changed: "변경됨",
  resetField: (field: string) => `${field} 기본값으로 되돌리기`,
  savedCheck: "저장됨",
  closeNotice: "알림 닫기",
  /** 확인 단계(`ConfirmStep`)의 물러서는 단추. */
  cancel: "취소",
  /** 칸 하나의 저장 결과(`savedMessage`). */
  saved: "저장했습니다.",
  savedWithWarnings: "저장했습니다. 확인할 내용이 있습니다.",
  notSaved: "저장하지 않았습니다.",
  saveFailed: (reason: string) => `저장하지 못했습니다: ${reason}`,
  /** 단축키 칸(`HotkeyRecorder.tsx`, `logic.ts` 의 기록 결과). */
  hotkey: {
    change: "단축키 변경",
    stop: "취소",
    stopLabel: (label: string) => `${label} 기록 취소`,
    changeLabel: (label: string, spoken: string) => `${label} 단축키 ${spoken}, 눌러서 변경`,
    pressKeys: "키를 누르세요…",
    recording: "새 단축키를 누르세요. 수정 키만 쓰려면 눌렀다 떼세요. 취소하려면 Esc를 누르세요.",
    remove: (label: string) => `${label} 단축키 제거`,
    /** 다른 단축키와 같은 키라 쓰지 않는 줄의 까닭(`yieldsToText`). 상대 이름은 단축키 줄의 이름이거나 아래 둘이다. */
    yieldsTo: (name: string) => `${name}${withParticle(name)} 같은 키라서 지금은 작동하지 않습니다`,
    ownerProfile: (name: string) => `${name} 프로필`,
    ownerDropSelection: "선택 텍스트 제외",
    cancelled: "변경하지 않았습니다",
    timedOut: "10초 동안 입력이 없어 취소했습니다",
  },
};
