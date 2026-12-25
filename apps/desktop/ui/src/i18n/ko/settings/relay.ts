import { subjectParticle } from "../particle.ts";
// 「릴레이」 화면(`Relay.tsx`, `relayLogic.ts`). D-74 「기기 쪽 설정과 화면」.

import { common } from "../common.ts";

export const relay = {
  title: "릴레이",
  intro:
    "직접 운영하는 릴레이가 음성 인식부터 정리까지 한 번에 처리합니다. 연결되지 않으면 이 기기에서 처리합니다.",
  connect: {
    title: "릴레이에 연결",
    hint: "서버 운영자가 관리자 콘솔이나 `talkloft-server device create --account <계정 ID> --name <기기 이름>` 명령으로 만든 링크를 붙여 넣으세요. 토큰은 키체인에만 저장됩니다.",
    label: "연결 링크",
    placeholder: "talkloft-relay:1:…",
    submit: "연결",
    connecting: "연결 중",
    /** 부작용 ②: 이미 릴레이가 있으면 새 링크가 그 연결(주소·토큰)을 바꾼다. */
    replaceTitle: "다른 링크로 다시 연결",
    replaceHint: "현재 릴레이의 주소와 토큰을 새 링크의 것으로 변경합니다.",
    reconnected: "새 링크로 다시 연결했습니다.",
    connected: "연결했습니다. ‘연결 확인’으로 응답을 확인하세요.",
    keysRemoved: (names: string) => `주소가 새 서버와 다른 제공자(${names})의 키를 삭제했습니다.`,
    replacedOther: "이전 릴레이 서버에 이 기기가 남아 있습니다. 서버 운영자에게 기기 해제를 요청하세요.",
    keyRequired: (providers: string) =>
      `제공자(${providers})가 현재 릴레이 토큰을 키로 사용해 연결하지 않았습니다. 제공자의 키를 변경한 뒤 다시 연결하세요.`,
    notApplied: "설정을 저장했지만 적용하지 못해 릴레이 토큰을 저장하지 않았습니다. 설정 오류를 수정하고 다시 연결하세요.",
    notAppliedReason: {
      unknown_llm_provider: (p: string) => `LLM 제공자 ${p} 설정이 없습니다.`,
      llm_provider: (p: string) => `LLM 제공자 ${p} 설정이 올바르지 않습니다. 주소와 종류를 확인하세요.`,
      unknown_remote_stt: (p: string) => `원격 음성 인식 제공자 ${p} 설정이 없습니다.`,
      remote_stt: (p: string) => `원격 음성 인식 제공자 ${p} 설정이 올바르지 않습니다. 주소와 종류를 확인하세요.`,
    },
    tokenNotStored: "설정을 변경했지만 키체인에 토큰을 저장하지 못했습니다. 다시 연결하세요.",
  },
  /** D-91 「앱의 연결」: 동기화 서버의 릴레이를 함께 쓴다(연결 흐름과 「릴레이」 화면의 단추). */
  syncRelay: {
    title: "동기화 서버의 릴레이",
    hint: "동기화 서버에 릴레이가 있으면 같은 기기 토큰으로 사용할 수 있습니다.",
    ask: "동기화 서버의 릴레이 사용",
    asking: "확인 중",
    choose: "이 서버의 릴레이도 사용",
    use: "사용",
    cancel: "취소",
    using: "연결 중",
    connected: "이 서버의 릴레이를 연결했습니다.",
    alreadyUsed: "이미 이 서버의 릴레이를 사용하고 있습니다.",
    none: "이 서버에 사용할 수 있는 릴레이가 없습니다. 서버 운영자에게 추론 서버와 계정의 릴레이 설정을 확인하세요.",
    offerFailed: "이 서버의 릴레이를 확인하지 못했습니다. ‘릴레이’에서 다시 시도하세요.",
    onlyRelayFailed: "동기화는 연결했지만 릴레이는 연결하지 못했습니다. ‘릴레이’에서 다시 시도하세요.",
  },
  status: {
    title: "연결",
    address: "주소",
    notInUse: "현재 설정에서 사용하지 않는 릴레이입니다. 사용하려면 다시 연결하세요.",
    check: "연결 확인",
    checking: "확인 중",
    ok: (version: string) => `연결됨 · 릴레이 ${version}`,
    oldRelay: "릴레이의 버전이 낮아 통합 처리를 사용할 수 없습니다. 릴레이를 앱과 같은 버전으로 업데이트하세요.",
    syncedUnauthorized: "릴레이가 토큰을 거절했습니다. 서버 운영자에게 이 계정의 릴레이가 켜져 있는지 확인하거나, 동기화 연결을 해제하고 다시 연결하세요.",
    /** `RelayCheckFailure::code` → 문구. 모르는 코드는 `failed`. */
    failures: {
      unknown_relay: "연결된 릴레이가 없습니다.",
      missing_token: "키체인에 릴레이 토큰이 없습니다. 연결 링크로 다시 연결하세요.",
      token_other_server: common.tokenOtherServer,
      secret_name_reserved: common.secretNameReserved,
      token_unreadable: common.tokenUnreadable,
      invalid_address: "릴레이 주소가 올바르지 않습니다.",
      unauthorized: "릴레이가 토큰을 거절했습니다. 새 연결 링크로 다시 연결하세요.",
      connect: "릴레이에 연결하지 못했습니다.",
      timeout: "릴레이가 제때 응답하지 않았습니다.",
      status: "릴레이에 문제가 생겼습니다.",
      protocol: "릴레이와 앱의 버전이 맞지 않습니다. 릴레이를 앱과 같은 버전으로 업데이트하세요.",
      malformed: "릴레이의 응답을 읽지 못했습니다.",
    } as Record<string, string>,
    failed: "연결을 확인하지 못했습니다.",
  },
  integrated: {
    title: "통합 처리",
    label: "통합 처리 사용",
    hint: "선택 텍스트 수정은 항상 이 기기에서 단계별로 처리합니다.",
    /** 부작용 ①: 자기 방식이 통합 처리인 프로필은 이 칸과 상관없이 릴레이로 간다. */
    profiles: (names: string) => `통합 처리를 선택한 프로필(${names})은 이 설정과 상관없이 릴레이를 사용합니다.`,
    profilesBeforeConnect: "동기화한 프로필 중 통합 처리를 선택한 것은 연결하면 바로 릴레이를 사용합니다.",
  },
  disclosure: {
    title: "전송 항목",
    sends: (host: string, items: string) => `${items}${subjectParticle(items)} 릴레이(${host})로 전송됩니다.`,
    audio: "음성",
    dictionary: "사전",
    style: "말투·지시문",
    selectedText: "선택 텍스트",
    join: (...items: string[]) => {
      if (items.length <= 1) return items.join("");
      const head = items.slice(0, -1).join(", ");
      // 「와/과」는 앞 낱말의 받침을 따른다(「이/가」와 같은 갈래).
      return `${head}${subjectParticle(head) === "이" ? "과" : "와"} ${items[items.length - 1]}`;
    },
    ownServers: (n: number) => `릴레이가 알린 처리 방식: 자체 서버 ${n}곳`,
    cloud: (vendors: string) => `릴레이가 클라우드(${vendors})도 사용합니다. 해당 회사의 정책에 따라 기록이 남을 수 있습니다.`,
    unchecked: "서버 목록은 ‘연결 확인’ 뒤에 표시됩니다.",
    selfReport: "릴레이가 직접 알린 목록입니다. 신뢰하는 릴레이만 연결하세요.",
    roles: { stt: "음성 인식", llm: "정리" },
    statuses: { up: "켜짐", down: "꺼짐", unchecked: "확인 안 함" },
  },
  gateway: {
    /** 끊으면 키가 없어지는 게이트웨이 제공자. */
    users: (names: string) => `연결을 해제하면 릴레이 주소를 쓰는 제공자(${names})의 키가 삭제됩니다.`,
    parts: { stt: "음성 인식", llm: "정리" },
    /** 「릴레이 주소 쓰기」가 이미 있는 주소를 덮기 전에 한 번 묻는다. */
    replace: (current: string, next: string) =>
      `주소(${current})와 키를 릴레이 게이트웨이(${next})와 릴레이 토큰으로 변경합니다. 이전 주소로 되돌릴 수 없습니다.`,
    confirm: "릴레이 주소를 사용할까요?",
    yes: "변경",
  },
  disconnect: {
    title: "연결 해제",
    hint: "이 기기의 토큰과 릴레이 설정을 삭제하고 통합 처리를 끕니다.",
    /** D-74 「대가」: 기기 목록이 둘이다. 해제 안내에 서로를 적는다. */
    serverToken:
      "서버의 토큰은 남습니다. 기기를 잃어버렸으면 서버 운영자가 관리자 콘솔이나 `talkloft-server device revoke <계정 ID> <기기 ID>` 명령으로 해제해야 합니다.",
    sharedDevice:
      "이 릴레이는 동기화와 같은 기기 토큰을 씁니다. 기기를 잃어버렸으면 ‘동기화’의 기기 목록에서 해제하세요. 동기화와 릴레이가 함께 해제됩니다.",
    alsoSync: "동기화도 사용 중이면 ‘동기화’의 기기 목록에서도 해제하세요.",
    button: "연결 해제",
    confirm: "릴레이 연결을 해제할까요?",
    yes: "연결 해제",
    no: "취소",
    done: "연결을 해제했습니다.",
  },
};
