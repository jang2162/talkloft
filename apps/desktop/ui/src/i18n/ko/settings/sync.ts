import { objectParticle } from "../particle.ts";
// 「동기화」 화면(`Sync.tsx`, `syncLogic.ts`). D-71 「데스크톱에서 보이는 것」.

export const sync = {
  title: "동기화",
  intro: "직접 띄운 동기화 서버를 거쳐 다른 기기와 프로필·사전·프롬프트(켜면 받아쓰기 기록도)를 맞춰요. 서버에는 암호문만 가요.",
  /** D-71 「종단간 암호화」: 연결 흐름과 화면에 이 문장을 보인다. */
  notBackup: "동기화는 백업이 아니에요. 동기화 키를 잃으면 서버의 데이터는 누구도 열 수 없어요(각 기기의 값은 그대로예요).",
  connect: {
    title: "서버에 연결",
    hint: "관리자가 준 초대 링크나, 이미 연결된 다른 기기의 「새 기기 연결」이 보여 준 연결 코드를 붙여 넣으세요.",
    label: "초대 링크 또는 연결 코드",
    placeholder: "https://…/invite/… 또는 talkloft-sync:1?…",
    submit: "연결",
    connecting: "연결하는 중…",
  },
  /** D-79 「복구」: 모든 기기를 잃었을 때 관리자의 복구 초대와 복구 암호문구로 키를 되찾는다. */
  recover: {
    title: "복구 초대로 되찾기",
    hint: "모든 기기를 잃었으면 관리자에게 이 계정의 복구 초대를 받아 붙여 넣고, 처음 연결할 때 정한 복구 암호문구를 넣으세요.",
    linkLabel: "복구 초대 링크",
    linkPlaceholder: "https://…/recover/…",
    passphraseLabel: "복구 암호문구",
    submit: "되찾기",
    working: "되찾는 중…",
  },
  /** D-79: 연결했는데 이 기기에 맞는 동기화 키가 없다(다른 기기가 키를 바꿨거나 복구 암호문구가 틀림). */
  unlock: {
    title: "동기화 키 되찾기",
    hintChanged: "다른 기기가 동기화 키를 바꿨어요. 그 기기의 「새 기기 연결」 코드로 다시 연결하거나(연결을 끊고 붙여 넣기), 복구 암호문구로 새 키를 되찾으세요. 그때까지 이 기기는 받지도 올리지도 않아요.",
    hintMissing: "이 기기에는 아직 동기화 키가 없어요. 복구 암호문구를 넣으세요.",
    submit: "키 되찾기",
    working: "여는 중…",
    done: "동기화 키를 되찾았어요. 서버의 값을 받아 이 기기의 값과 합쳐요.",
  },
  /** D-79 「키 교체」. */
  rotate: {
    title: "동기화 키 바꾸기",
    hint: "새 무작위 키로 서버의 값을 모두 다시 잠가요. 해제한(잃은) 기기는 옛 키만 알아 이후의 값을 열지 못해요.",
    warn: "다른 기기는 모두 이 기기의 새 연결 코드로 다시 연결하거나 복구 암호문구로 새 키를 되찾아야 해요. 그때까지 그 기기들은 동기화를 멈춰요.",
    passphraseLabel: "새 키의 복구 암호문구",
    passphraseHint: "복구 암호문구를 넣으면 새 키를 감싼 사본을 서버에 둬요(지금 쓰는 암호문구를 그대로 넣어도 돼요).",
    noRecovery: "복구 암호문구 없이 바꾸기",
    noRecoveryHint: "서버의 옛 복구본은 지워져요. 모든 기기를 잃으면 서버의 데이터를 열 수 없어요.",
    button: "키 바꾸기",
    confirm: "정말 바꿀까요?",
    yes: "바꾸기",
    no: "그대로 두기",
    working: "바꾸는 중…",
    done: (version: number) => `동기화 키를 ${version}판으로 바꿨어요. 다른 기기를 다시 연결하세요.`,
    doneNoRecovery: "복구본 없이 바꿨어요. 복구 암호문구는 「복구 암호문구 바꾸기」로 다시 정할 수 있어요.",
    syncFailed: "키는 바꿨지만 이어진 동기화가 실패했어요. 다음 동기화가 이어 해요.",
    rotating: "키 교체가 아직 끝나지 않았어요. 다음 동기화가 이어 해요.",
  },
  steps: {
    scopes: "무엇을 동기화할지",
    scopesHint: "몫마다 켜고 꺼요. 나중에 이 화면에서 바꿀 수 있어요.",
    recovery: "복구 암호문구",
    recoveryHint:
      "모든 기기를 잃었을 때 동기화 키를 여는 암호문구예요. 낱말 네댓 개(12자 이상)를 권해요. 서버에는 이 암호문구로 잠근 키 사본만 가요.",
    recoveryLabel: "복구 암호문구",
    recoveryTooShort: (min: number) => `${min}자 이상이어야 해요`,
    recoverySave: "암호문구 정하기",
    recoverySkip: "건너뛰기",
    recoverySkipped: "건너뛰었어요. 모든 기기를 잃으면 서버의 데이터를 열 수 없어요.",
    recoverySaved: "복구 암호문구를 정했어요.",
    first: "첫 동기화",
    firstEmpty: "서버에 아직 값이 없어요. 이 기기의 값을 올려요.",
    firstHint: "이 기기에도 값이 있어요. 어떻게 만날지 고르세요.",
    merge: "합치기",
    mergeHint: "같은 항목은 나중에 고친 값을 써요.",
    replace: "서버 값으로 바꾸기",
    replaceHint: "이 기기 값은 변경 기록에 남아요.",
    /** D-76 B 이월: 바꾸기는 서버에 없는 이 기기의 받아쓰기 언어 고르기(`language`)를 지우지 않는다. */
    replaceKeepsLanguage: "서버에 받아쓰기 언어 고르기가 없으면 이 기기의 것을 남겨 올려요(옛 판 앱은 그 값을 갖지 못해요).",
    /** D-76 작업 C 가 넘긴 몫: 합치면 이 기기에서 먼저 고른 받아쓰기 언어가 서버의 판 올림 `hide` 를 이긴다. */
    languageHideAtRisk:
      "이 기기에서 받아쓰기 언어를 먼저 골라 합치면 이 기기 값이 이겨요. 다른 기기에서 지운 처음 사전 항목이 언어 팩 항목으로 다시 켜질 수 있어요 — 합친 뒤 사전 화면의 「<팩> 팩에서」 묶음에서 끄거나, 서버 값으로 바꾸기를 고르세요.",
    start: "첫 동기화 시작",
    next: "다음",
  },
  /** 첫 동기화 미리보기 한 몫(`firstSyncLine`). */
  firstLine: {
    fromServer: (n: number) => `서버 값으로 ${n}개`,
    keptLocal: (n: number) => `이 기기 값 ${n}개 올림`,
    removedLocal: (n: number) => `이 기기에서 ${n}개 지움`,
    nothing: "바뀌는 것 없음",
  },
  scopes: {
    profiles: "프로필",
    dictionary: "사전",
    prompts: "프롬프트",
    history: "받아쓰기 기록·수정 로그",
  },
  scopeHints: {
    profiles: "프로필 목록과 기본 프로필. 프로필 단축키의 이 기기 덮어쓰기는 기기에 남아요.",
    dictionary: "용어와 치환 규칙",
    prompts: "공통 지침·스타일·예시",
    history: "받아쓴 결과 글·상태·앱·프로필과 수정. 선택 텍스트·처리 과정·오디오는 보내지 않아요.",
  },
  /** D-71 「대가」: 기록 몫을 켜는 흐름에 이 문장을 보인다(`scopeNote`). */
  historyCost:
    "켜면 받아쓴 글 전체가 연결된 모든 기기에 모여요. 기기 하나를 잃으면 다른 기기에서 받아쓴 글까지 그 기기에 있어요(기기 잠금과 OS 암호화에 맡겨요). 서버에는 암호문만 가지만, 서버는 언제 얼마나 받아쓰는지는 알 수 있어요.",
  notSynced: "기기 설정(단축키·입력 장치·STT·LLM 제공자)과 API 키는 동기화하지 않아요.",
  status: {
    title: "상태",
    server: "서버",
    lastSynced: "마지막 동기화",
    never: "아직 없음",
    pending: "올리지 못한 변경",
    held: "보류",
    running: "동기화하는 중…",
    syncNow: "지금 동기화",
    done: "동기화했어요",
  },
  /** 보류 사유(`heldText`). */
  held: {
    newer_schema: (found: number, supported: number) =>
      `더 새 판 앱이 쓴 값이에요(판 ${found}, 이 앱은 ${supported}). 앱을 올리면 받아요.`,
    key_version: "다른 기기가 동기화 키를 바꿨어요. 새 연결 코드로 다시 연결하거나 복구 암호문구로 새 키를 되찾으세요.",
    unreadable: "서버의 값을 열지 못했어요(다른 동기화 키로 잠겼거나 모양이 틀림).",
    rejected: "받은 값이 이 기기 설정과 맞지 않아 얹지 않았어요. 이 기기에서 고치면(제공자 추가 등) 다음 동기화가 다시 얹어요:",
    /** 받은 값이 이 기기에 없는 가져온 언어 팩을 고름(D-76 「동기화」, 팩 본문은 동기화하지 않는다). 쉼표로 이은 `id` 만 보인다. */
    missingLanguagePacks: (ids: string) =>
      `이 기기에 없는 언어 팩 ${ids}${objectParticle(ids)} 가리키는 설정을 받았어요. 그 팩을 가져오면 적용돼요.`,
    /** 기록 몫의 `rejected` 는 받은 수정·발화가 가리키는 발화·기기가 서버에 없을 때뿐이다(sync.md 「받아쓰기 기록 몫」). */
    history_missing:
      "서버에 기록 일부가 없어 받은 기록을 얹지 못했어요. 그 기록을 만든 기기에서 연결을 끊고 다시 연결한 뒤 기록 몫을 다시 켜면 그 기기가 기록을 다시 올리고, 다음 동기화가 얹어요.",
  },
  overwritten: (parts: string) => `다른 기기의 더 나중 값으로 바뀜: ${parts}`,
  overwrittenPart: (scope: string, n: number) => `${scope} ${n}개`,
  lastError: (problem: string) => `마지막 동기화 실패: ${problem}`,
  /** 동기화 오류(`SyncProblem::kind`, `syncProblemText`). */
  problems: {
    not_connected: "동기화 서버에 연결하지 않았어요",
    already_connected: "이미 연결했어요. 먼저 연결을 끊으세요",
    missing_secret: "보안 저장소(키체인)에 동기화 키나 기기 토큰이 없어요. 연결을 끊고 다시 연결하세요",
    secret: "보안 저장소(키체인)를 쓰지 못했어요",
    bad_invite: "초대 링크의 모양이 틀렸어요(…/invite/<코드>)",
    bad_recovery_link: "복구 초대 링크의 모양이 틀렸어요(…/recover/<코드>)",
    wrong_passphrase: "복구 암호문구가 맞지 않아요. 다시 넣어 보세요",
    no_recovery_key: "서버에 이 계정의 복구본이 없어요. 다른 기기의 새 연결 코드로 연결하세요",
    recovery_stale: "서버의 복구본이 옛 동기화 키의 것이에요. 키를 바꾼 기기에서 복구 암호문구를 다시 정하거나 새 연결 코드로 연결하세요",
    stale_key: "다른 기기가 동기화 키를 바꿨어요. 새 연결 코드로 다시 연결하거나 복구 암호문구로 새 키를 되찾으세요",
    key_conflict: "다른 기기가 먼저 동기화 키를 바꿨어요. 새 연결 코드로 다시 연결하거나 복구 암호문구로 새 키를 되찾으세요",
    rotation_in_progress: "지난 키 교체가 아직 끝나지 않았어요. 지금 동기화를 한 번 마친 뒤 다시 하세요",
    bad_link_code: "연결 코드를 읽지 못했어요. 다시 복사해 오거나, 더 새 판 앱이 만든 코드면 앱을 올리세요",
    insecure_http: "공개망 주소는 https 만 받아요. http 는 이 기기·사설망(Tailscale 등) 주소만 돼요",
    bad_server_url: "서버 주소를 읽지 못했어요",
    unauthorized: "서버가 이 기기를 거절했어요(해제된 기기). 연결을 끊고 다시 연결하세요",
    unreachable: "서버에 닿지 못했어요. 네트워크와 서버를 확인하세요",
    protocol: "서버와 앱의 판이 맞지 않아요. 앱이나 서버를 올리세요",
    invalid_code: "초대·연결 코드가 없거나, 이미 썼거나, 지났어요(연결 코드는 10분)",
    server: "서버가 오류를 냈어요",
    recovery: "복구 암호문구를 정하지 못했어요(12자 이상)",
    store: "설정 DB 를 읽거나 쓰지 못했어요",
    history_unavailable: "기록 DB 를 열지 못해 기록을 동기화하지 못했어요. 앱을 한 번 열거나 기록 몫을 끄세요",
  },
  problemUnknown: "동기화하지 못했어요",
  devices: {
    title: "기기",
    load: "기기 목록 불러오기",
    thisDevice: "이 기기",
    lastSeen: (when: string) => `마지막 접속 ${when}`,
    revoke: "해제",
    /** 「해제」 확인 단계. 해제한 기기는 다시 연결해야 서버에 닿는다(되돌리는 명령이 없다). */
    revokeConfirm: (name: string) => `「${name}」${objectParticle(name)} 해제할까요? 그 기기는 다시 연결해야 동기화할 수 있어요.`,
    revokeHint: "해제하면 그 기기는 서버에 더 닿지 못해요. 그 기기가 가진 동기화 키와 값은 남아요.",
    /** D-74 「대가」: 기기 목록이 둘(동기화·릴레이)이다. 두 화면의 해제 안내에 서로를 적는다. */
    relayNote: "이 서버의 릴레이를 같은 기기 토큰으로 쓰는 기기는, 해제하면 동기화와 릴레이가 함께 끊겨요. 링크로 연결한 릴레이는 따로 해제해야 해요(「릴레이」 화면 안내).",
    /** D-79: 해제한 기기는 지금 동기화 키를 아직 안다. */
    rotateAdvice: (n: number) =>
      `해제한 기기 ${n}대가 지금 동기화 키를 아직 알아요. 잃어버린 기기라면 아래 「동기화 키 바꾸기」로 키를 바꾸세요.`,
    empty: "기기가 없어요",
  },
  link: {
    title: "새 기기 연결",
    hint: "새 기기의 「동기화」 화면에 이 연결 코드를 붙여 넣으세요. 이 코드에는 동기화 키가 들어 있어요 — 다른 사람에게 보이지 마세요. 복사하면 클립보드 기록에 남지 않게 하고 1분 뒤 아직 이 코드면 지워요.",
    create: "연결 코드 만들기",
    copy: "복사",
    copied: "복사했어요(1분 뒤 클립보드에서 지워요)",
    expires: (when: string) => `${when}까지 한 번 쓸 수 있어요`,
    qrLabel: "연결 코드 QR",
  },
  recovery: {
    title: "복구 암호문구 바꾸기",
    hint: "다른 기기에서 정한 암호문구도 이것으로 바뀌어요. 동기화 키와 서버의 값은 그대로예요.",
    /** 확인 단계. 서버의 복구본을 새것으로 덮어 앞 암호문구로 감싼 사본은 남지 않는다. */
    confirm: "바꾸면 앞의 복구 암호문구로는 동기화 키를 되찾을 수 없어요. 바꿀까요?",
    yes: "바꾸기",
  },
  disconnect: {
    title: "연결 끊기",
    hint: "이 기기의 동기화 상태와 키를 지워요. 이 기기의 값은 남아요.",
    button: "연결 끊기",
    confirm: "정말 끊을까요?",
    yes: "끊기",
    no: "그대로 두기",
    shared: (ids: string) => `같은 기기 토큰을 쓰는 릴레이(${ids})도 함께 끊겨요.`,
    sharedUnknown: (reason: string) => `함께 끊기는 릴레이를 확인하지 못했어요: ${reason}`,
    blocked: (reason: string) => `릴레이를 끊지 못해 동기화도 아직 끊지 않았어요: ${reason}`,
    blockedHint: "「그래도 끊기」를 누르면 동기화를 끊어요. 그때 릴레이 토큰이 이 기기에 남을 수 있어요.",
    force: "그래도 끊기",
    syncFailed: (reason: string, ids: string) => `${reason}. 릴레이(${ids})는 이미 끊었어요.`,
    tokenMayRemain: "릴레이 토큰이 이 기기에 남아 있을 수 있어요. 「릴레이」 화면에서 확인하세요.",
    done: "연결을 끊었어요.",
    doneNotRevoked: "이 기기 쪽은 지웠어요. 서버에 닿지 못해 서버의 기기 목록에는 남아 있을 수 있어요.",
    keysRemoved: (names: string) => `제공자(${names})의 키는 지워졌어요.`,
  },
};
