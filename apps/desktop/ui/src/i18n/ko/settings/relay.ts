import { subjectParticle } from "../particle.ts";
// 「릴레이」 화면(`Relay.tsx`, `relayLogic.ts`). D-74 「기기 쪽 설정과 화면」.

export const relay = {
  title: "릴레이",
  intro:
    "직접 띄운 모델 릴레이에 연결하면, 통합 처리를 쓰는 기기는 받아쓰기를 릴레이가 한 번에 처리해요. 릴레이에 닿지 않으면 그 발화는 기기가 단계별로 다시 해요.",
  /** 데스크톱 받아쓰기는 아직 통합 처리를 쓰지 않는다(D-74 작업 E 의 음성 트랙이 이어 붙이면 걷는다). */
  desktopNotYet: "이 판의 데스크톱은 아직 단계별로 처리해요. 켠 값은 저장돼 Android 와 다음 판에서 쓰여요.",
  connect: {
    title: "릴레이에 연결",
    hint: "릴레이 서버에서 `talkloft-relay token create --name <기기 이름>` 이 보여 준 연결 링크를 붙여 넣으세요. 토큰은 키체인에만 두고 설정에는 참조만 남겨요.",
    label: "연결 링크",
    placeholder: "talkloft-relay:1:…",
    submit: "연결",
    connecting: "연결하는 중…",
    /** 부작용 ②: 이미 릴레이가 있으면 새 링크가 그 연결(주소·토큰)을 바꾼다. */
    replaceTitle: "다른 링크로 다시 연결",
    replaceHint: "새 링크를 붙여 넣으면 지금 릴레이의 주소와 토큰이 그것으로 바뀌어요. 바꾸지 않으려면 그대로 두세요.",
    reconnected: "새 링크로 다시 연결했어요.",
    connected: "연결했어요. 아래 「연결 확인」이 릴레이에 한 번 물어봐요.",
  },
  status: {
    title: "연결",
    address: "주소",
    notInUse: "이 릴레이는 쓰이고 있지 않아요(설정의 `pipeline.relay` 가 다른 곳을 가리켜요). 다시 연결하면 이 릴레이를 써요.",
    check: "연결 확인",
    checking: "확인하는 중…",
    ok: (version: string) => `연결됨 · 릴레이 ${version}`,
    oldRelay: "이 릴레이는 이 앱의 설정 묶음을 읽지 못해요. 통합 처리 발화가 모두 단계별로 다시 처리돼요 — 릴레이 이미지를 앱과 같은 판으로 올리세요.",
    /** `RelayCheckFailure::code` → 문구. 모르는 코드는 `failed`. */
    failures: {
      unknown_relay: "연결한 릴레이가 없어요.",
      missing_token: "키체인에 릴레이 토큰이 없어요. 연결 링크로 다시 연결하세요.",
      invalid_address: "릴레이 주소를 쓸 수 없어요.",
      unauthorized: "릴레이가 토큰을 받지 않았어요(해제했거나 틀린 토큰). 새 연결 링크로 다시 연결하세요.",
      connect: "릴레이에 닿지 않아요.",
      timeout: "릴레이가 제때 답하지 않았어요.",
      status: "릴레이가 오류로 답했어요.",
      protocol: "릴레이의 프로토콜 판이 이 앱과 달라요. 릴레이를 앱과 같은 판으로 올리세요.",
      malformed: "릴레이의 답을 읽지 못했어요.",
    } as Record<string, string>,
    failed: "연결을 확인하지 못했어요.",
  },
  integrated: {
    title: "통합 처리",
    label: "통합 처리로 받아쓰기",
    hint: "통합 처리를 쓰는 판에서는 켜면 받아쓰기 방식의 발화를 릴레이가 STT부터 정리까지 처리해요. 선택 텍스트 명령은 늘 기기에서 단계별이에요.",
    /** 부작용 ①: 자기 방식이 통합 처리인 프로필은 이 칸과 상관없이 릴레이로 간다. */
    profiles: (names: string) => `통합 처리를 고른 프로필(${names})은 통합 처리를 쓰는 기기에서 이 칸과 상관없이 릴레이를 써요.`,
    profilesBeforeConnect: "동기화로 받은 프로필 가운데 통합 처리를 고른 것이 있으면, 통합 처리를 쓰는 기기에서는 연결하는 즉시 그 프로필이 릴레이를 써요.",
  },
  disclosure: {
    title: "보내는 것",
    sends: (host: string, items: string) => `통합 처리를 쓰면 ${items}${subjectParticle(items)} 릴레이(${host})로 전송돼요.`,
    /** 이 판의 데스크톱이 지금 실제로 보내는 곳(단계별). */
    nowSteps: "지금 이 기기는 단계별로 처리해요 — 릴레이로는 아무것도 가지 않아요.",
    nowStt: (line: string) => `음성 인식: ${line}`,
    nowSttLocal: "음성 인식: 이 기기에서 해요.",
    nowCleanup: "정리가 보내는 곳은 「기본 설정」 「정리」 탭이 보여요.",
    audio: "말한 오디오",
    dictionary: "사전",
    style: "말투·지시문",
    selectedText: "선택 텍스트 맥락",
    join: (...items: string[]) => {
      if (items.length <= 1) return items.join("");
      const head = items.slice(0, -1).join(", ");
      // 「와/과」는 앞 낱말의 받침을 따른다(「이/가」와 같은 갈래).
      return `${head}${subjectParticle(head) === "이" ? "과" : "와"} ${items[items.length - 1]}`;
    },
    ownServers: (n: number) => `릴레이는 자체 서버 ${n}곳으로 처리한다고 알려요.`,
    cloud: (vendors: string) => `릴레이는 클라우드(${vendors})도 쓴다고 알려요. 그 회사의 정책대로 기록이 남을 수 있어요.`,
    unchecked: "업스트림 목록은 「연결 확인」 뒤에 보여요.",
    selfReport: "업스트림 목록은 릴레이의 자기 신고예요. 릴레이가 놓인 기기를 믿을 수 있어야 해요.",
    roles: { stt: "음성 인식", llm: "정리" },
    statuses: { up: "켜짐", down: "꺼짐", unchecked: "확인 안 함" },
  },
  gateway: {
    /** 끊으면 키가 없어지는 게이트웨이 제공자. */
    users: (names: string) => `릴레이 주소를 쓰는 제공자(${names})는 끊으면 키가 없어져요.`,
    parts: { stt: "음성 인식", llm: "정리" },
    /** 「릴레이 주소 쓰기」가 이미 있는 주소를 덮기 전에 한 번 묻는다. */
    replace: (current: string, next: string) =>
      `지금 주소(${current})를 릴레이 게이트웨이(${next})로 바꾸고 키도 릴레이 토큰으로 바꿔요. 앞 주소는 되돌릴 수 없어요.`,
    yes: "바꾸기",
    no: "그대로 두기",
  },
  disconnect: {
    title: "연결 끊기",
    hint: "릴레이를 해제하면 이 기기의 토큰을 지우고, 통합 처리를 끄고, 릴레이 설정을 지워요.",
    /** D-74 「대가」: 기기 목록이 둘이다. 해제 안내에 서로를 적는다. */
    serverToken: "릴레이 서버의 토큰은 남아요. 기기를 잃었으면 릴레이 서버에서 `talkloft-relay token revoke <기기 이름>` 으로 그 기기 토큰을 해제하세요.",
    alsoSync: "동기화도 쓰고 있으면 「동기화」 화면의 기기 목록에서도 그 기기를 해제하세요 — 기기 목록이 둘이에요.",
    button: "연결 끊기",
    confirm: "정말 끊을까요?",
    yes: "끊기",
    no: "그대로 두기",
    done: "연결을 끊었어요.",
  },
};
