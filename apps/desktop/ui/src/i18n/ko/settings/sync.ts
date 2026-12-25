import { objectParticle } from "../particle.ts";
// 「동기화」 화면(`Sync.tsx`, `syncLogic.ts`). D-71 「데스크톱에서 보이는 것」.

export const sync = {
  title: "동기화",
  intro: "직접 운영하는 서버를 거쳐 기기끼리 설정을 맞춥니다. 서버에는 암호화된 데이터만 저장됩니다.",
  /** D-71 「종단간 암호화」: 연결 흐름과 화면에 이 문장을 보인다. */
  notBackup: "동기화는 백업이 아닙니다. 동기화 키를 잃으면 서버의 데이터를 아무도 열 수 없습니다. 각 기기의 값은 남습니다.",
  connect: {
    title: "서버에 연결",
    hint: "관리자가 보낸 초대 링크나, 다른 기기의 ‘새 기기 연결’에 표시된 코드를 붙여 넣으세요.",
    label: "초대 링크 또는 연결 코드",
    placeholder: "https://…/invite/… 또는 talkloft-sync:1?…",
    submit: "연결",
    connecting: "연결 중",
  },
  /** D-79 「복구」: 모든 기기를 잃었을 때 관리자의 복구 초대와 복구 암호문구로 키를 되찾는다. */
  recover: {
    title: "모든 기기를 잃었을 때 복구",
    hint: "관리자에게 받은 복구 초대 링크와 복구 암호문구를 입력하세요.",
    linkLabel: "복구 초대 링크",
    linkPlaceholder: "https://…/recover/…",
    passphraseLabel: "복구 암호문구",
    submit: "복구",
    working: "복구 중",
  },
  /** D-79: 연결했는데 이 기기에 맞는 동기화 키가 없다(다른 기기가 키를 바꿨거나 복구 암호문구가 틀림). */
  unlock: {
    title: "동기화 키 복구",
    hintChanged: "다른 기기에서 동기화 키를 변경했습니다. 그 기기의 ‘새 기기 연결’ 코드로 다시 연결하거나 복구 암호문구를 입력하세요. 그때까지 동기화를 멈춥니다.",
    hintMissing: "이 기기에 동기화 키가 없습니다. 복구 암호문구를 입력하세요.",
    submit: "키 복구",
    working: "복구 중",
    done: "동기화 키를 복구했습니다. 서버와 이 기기의 값을 병합합니다.",
  },
  /** D-79 「키 교체」. */
  rotate: {
    title: "동기화 키 변경",
    hint: "서버의 값을 새 키로 다시 암호화합니다. 해제하거나 잃어버린 기기는 이후의 값을 열 수 없습니다.",
    warn: "다른 기기는 새 연결 코드로 다시 연결하거나 복구 암호문구를 입력할 때까지 동기화를 멈춥니다.",
    passphraseLabel: "새 키의 복구 암호문구",
    passphraseHint: "복구 암호문구로 잠근 새 키의 사본을 서버에 저장합니다. 지금 쓰는 암호문구를 입력해도 됩니다.",
    noRecovery: "복구 암호문구 없이 변경",
    noRecoveryHint: "서버의 이전 복구본이 삭제됩니다. 모든 기기를 잃으면 서버의 데이터를 열 수 없습니다.",
    button: "동기화 키 변경",
    confirm: "동기화 키를 변경할까요?",
    yes: "변경",
    no: "취소",
    working: "변경 중",
    done: (version: number) => `동기화 키를 변경했습니다(버전 ${version}). 다른 기기를 다시 연결하세요.`,
    doneNoRecovery: "복구본 없이 변경했습니다. ‘복구 암호문구 변경’에서 다시 설정할 수 있습니다.",
    syncFailed: "키를 변경했지만 동기화하지 못했습니다. 다음 동기화에서 다시 시도합니다.",
    rotating: "키 변경이 아직 끝나지 않았습니다. 다음 동기화에서 이어서 진행합니다.",
  },
  steps: {
    scopes: "동기화할 항목",
    recovery: "복구 암호문구",
    recoveryHint:
      "모든 기기를 잃었을 때 동기화 키를 복구하는 암호문구입니다. 단어 4~5개(12자 이상)를 권장합니다. 서버에는 이 암호문구로 잠근 키의 사본만 저장됩니다.",
    recoveryLabel: "복구 암호문구",
    recoveryTooShort: (min: number) => `${min}자 이상 입력하세요`,
    recoverySave: "암호문구 설정",
    recoverySkip: "건너뛰기",
    recoverySkipped: "복구 암호문구를 설정하지 않았습니다. 모든 기기를 잃으면 서버의 데이터를 열 수 없습니다.",
    recoverySaved: "복구 암호문구를 설정했습니다.",
    first: "첫 동기화",
    firstEmpty: "서버에 값이 없습니다. 이 기기의 값을 업로드합니다.",
    firstHint: "이 기기에도 값이 있습니다. 처리 방법을 선택하세요.",
    merge: "병합",
    mergeHint: "같은 항목은 나중에 수정한 값을 사용합니다.",
    replace: "서버 값으로 덮어쓰기",
    replaceHint: "이 기기의 이전 값은 변경 기록에 남습니다.",
    /** D-76 B 이월: 바꾸기는 서버에 없는 이 기기의 받아쓰기 언어 고르기(`language`)를 지우지 않는다. */
    replaceKeepsLanguage: "서버에 받아쓰기 언어가 없으면 이 기기의 값을 업로드합니다.",
    /** D-76 작업 C 가 넘긴 몫: 합치면 이 기기에서 먼저 고른 받아쓰기 언어가 서버의 판 올림 `hide` 를 이긴다. */
    languageHideAtRisk:
      "병합하면 다른 기기에서 삭제한 언어 팩 항목이 다시 켜질 수 있습니다. 병합한 뒤 ‘사전’에서 끄거나 ‘서버 값으로 덮어쓰기’를 선택하세요.",
    start: "첫 동기화 시작",
    next: "다음",
  },
  /** 첫 동기화 미리보기 한 몫(`firstSyncLine`). */
  firstLine: {
    fromServer: (n: number) => `서버 값 ${n}개 적용`,
    keptLocal: (n: number) => `이 기기 값 ${n}개 업로드`,
    removedLocal: (n: number) => `이 기기에서 ${n}개 삭제`,
    nothing: "변경 없음",
  },
  scopes: {
    profiles: "프로필",
    dictionary: "사전",
    prompts: "프롬프트",
    history: "받아쓰기 기록과 수정 기록",
  },
  scopeHints: {
    profiles: "프로필 목록과 기본 프로필. 이 기기에서 따로 정한 단축키는 제외",
    dictionary: "용어와 치환 규칙",
    prompts: "공통 지침, 스타일, 예시",
    history: "받아쓴 내용, 상태, 앱, 프로필, 수정 내용. 선택 텍스트와 오디오는 제외",
  },
  /** D-71 「대가」: 기록 몫을 켜는 흐름에 이 문장을 보인다(`scopeNote`). */
  historyCost:
    "켜면 받아쓴 내용 전체가 연결된 모든 기기에 저장됩니다. 기기 하나를 잃으면 다른 기기의 내용까지 유출될 수 있습니다. 서버는 내용을 볼 수 없지만 받아쓴 시각과 양은 알 수 있습니다.",
  notSynced: "단축키, 입력 장치, 음성 인식과 LLM 제공자, API 키는 동기화하지 않습니다.",
  status: {
    title: "상태",
    server: "서버",
    lastSynced: "마지막 동기화",
    never: "기록 없음",
    pending: "업로드 대기",
    held: "보류",
    running: "동기화 중",
    syncNow: "지금 동기화",
    done: "동기화했습니다",
  },
  /** 보류 사유(`heldText`). */
  held: {
    newer_schema: (found: number, supported: number) =>
      `새 버전의 앱에서 저장한 값입니다(버전 ${found}, 이 앱은 ${supported}). 앱을 업데이트하세요.`,
    key_version: "다른 기기에서 동기화 키를 변경했습니다. 새 연결 코드로 다시 연결하거나 복구 암호문구를 입력하세요.",
    unreadable: "서버의 값을 열지 못했습니다. 다른 동기화 키로 잠겼거나 형식이 올바르지 않습니다.",
    rejected: "받은 값이 이 기기의 설정과 맞지 않아 적용하지 않았습니다. 제공자를 추가하는 등 설정을 수정하면 다음 동기화에서 적용합니다:",
    /** 받은 값이 이 기기에 없는 가져온 언어 팩을 고름(D-76 「동기화」, 팩 본문은 동기화하지 않는다). 쉼표로 이은 `id` 만 보인다. */
    missingLanguagePacks: (ids: string) =>
      `이 기기에 없는 언어 팩을 사용하는 설정을 받았습니다: ${ids}. 언어 팩을 가져오면 적용됩니다.`,
    /** 기록 몫의 `rejected` 는 받은 수정·발화가 가리키는 발화·기기가 서버에 없을 때뿐이다(sync.md 「받아쓰기 기록 몫」). */
    history_missing:
      "서버에 기록 일부가 없어 적용하지 못했습니다. 기록을 만든 기기에서 다시 연결하고 기록 동기화를 다시 켜세요.",
  },
  overwritten: (parts: string) => `다른 기기에서 나중에 변경한 값을 적용함: ${parts}`,
  overwrittenPart: (scope: string, n: number) => `${scope} ${n}개`,
  lastError: (problem: string) => `동기화하지 못했습니다: ${problem}`,
  /** 동기화 오류(`SyncProblem::kind`, `syncProblemText`). */
  problems: {
    not_connected: "연결된 동기화 서버가 없습니다",
    already_connected: "이미 연결되어 있습니다. 먼저 연결을 해제하세요",
    missing_secret: "보안 저장소(키체인)에 동기화 키나 기기 토큰이 없습니다. 연결을 해제하고 다시 연결하세요",
    secret: "보안 저장소(키체인)에 접근하지 못했습니다",
    bad_invite: "초대 링크가 올바르지 않습니다(…/invite/<코드>)",
    bad_recovery_link: "복구 초대 링크가 올바르지 않습니다(…/recover/<코드>)",
    wrong_passphrase: "복구 암호문구가 올바르지 않습니다. 다시 입력하세요",
    no_recovery_key: "서버에 이 계정의 복구본이 없습니다. 다른 기기의 새 연결 코드로 연결하세요",
    recovery_stale: "서버의 복구본이 이전 동기화 키의 것입니다. 키를 변경한 기기에서 복구 암호문구를 다시 설정하거나 새 연결 코드로 연결하세요",
    stale_key: "다른 기기에서 동기화 키를 변경했습니다. 새 연결 코드로 다시 연결하거나 복구 암호문구를 입력하세요",
    key_conflict: "다른 기기에서 먼저 동기화 키를 변경했습니다. 새 연결 코드로 다시 연결하거나 복구 암호문구를 입력하세요",
    rotation_in_progress: "이전 키 변경이 아직 끝나지 않았습니다. ‘지금 동기화’를 누른 뒤 다시 시도하세요",
    bad_link_code: "연결 코드를 읽지 못했습니다. 다시 복사하세요. 새 버전의 앱에서 만든 코드라면 앱을 업데이트하세요",
    insecure_http: "인터넷 주소는 https만 사용할 수 있습니다. http는 이 기기와 사설망(Tailscale 등)에서만 사용할 수 있습니다",
    bad_server_url: "서버 주소를 읽지 못했습니다",
    unauthorized: "서버가 이 기기를 거절했습니다(해제된 기기). 연결을 해제하고 다시 연결하세요",
    unreachable: "서버에 연결하지 못했습니다. 네트워크와 서버를 확인하세요",
    protocol: "서버와 앱의 버전이 맞지 않습니다. 앱이나 서버를 업데이트하세요",
    invalid_code: "초대나 연결 코드가 없거나 사용 완료 또는 만료되었습니다. 연결 코드는 10분 동안 유효합니다",
    limit_exceeded:
      "저장 용량 한도를 초과했습니다. 서버 관리자에게 한도를 늘려 달라고 요청하세요. 사전이나 프로필을 삭제해도 저장량은 거의 줄지 않습니다",
    device_limit_exceeded: "기기 수 한도를 초과했습니다. 이미 연결한 기기에서 사용하지 않는 기기를 해제한 뒤 다시 연결하세요",
    rate_limited: "1분 요청 한도를 초과했습니다. 1분 뒤에 다시 시도하세요",
    server: "서버에 문제가 생겼습니다",
    recovery: "복구 암호문구를 설정하지 못했습니다. 12자 이상 입력하세요",
    store: "설정 DB를 읽거나 쓰지 못했습니다",
    history_unavailable: "기록 DB를 열지 못해 기록을 동기화하지 못했습니다. 앱을 다시 시작하거나 기록 동기화를 끄세요",
  },
  problemUnknown: "동기화하지 못했습니다",
  devices: {
    title: "기기",
    load: "기기 목록 불러오기",
    thisDevice: "이 기기",
    lastSeen: (when: string) => `마지막 접속 ${when}`,
    revoke: "해제",
    /** 「해제」 확인 단계. 해제한 기기는 다시 연결해야 서버에 닿는다(되돌리는 명령이 없다). */
    revokeConfirm: (name: string) => `‘${name}’${objectParticle(name)} 해제할까요? 다시 연결해야 동기화할 수 있습니다.`,
    revokeHint: "해제한 기기는 서버에 연결할 수 없습니다. 그 기기에 있는 동기화 키와 값은 남습니다.",
    /** D-74 「대가」: 기기 목록이 둘(동기화·릴레이)이다. 두 화면의 해제 안내에 서로를 적는다. */
    relayNote: "같은 기기 토큰을 쓰는 릴레이도 함께 해제됩니다. 링크로 연결한 릴레이는 ‘릴레이’에서 따로 해제하세요.",
    /** D-79: 해제한 기기는 지금 동기화 키를 아직 안다. */
    rotateAdvice: (n: number) =>
      `해제한 기기 ${n}대가 현재 동기화 키를 알고 있습니다. 잃어버린 기기라면 아래에서 동기화 키를 변경하세요.`,
    empty: "기기가 없습니다",
  },
  link: {
    title: "새 기기 연결",
    hint: "새 기기의 ‘동기화’ 화면에 붙여 넣으세요. 코드에 동기화 키가 들어 있으니 다른 사람에게 보여 주지 마세요. 복사한 코드는 1분 뒤 클립보드에서 지워집니다.",
    create: "연결 코드 만들기",
    copy: "복사",
    copied: "복사했습니다(1분 뒤 클립보드에서 삭제)",
    expires: (when: string) => `${when}까지 한 번 사용할 수 있습니다`,
    qrLabel: "연결 코드 QR",
  },
  recovery: {
    title: "복구 암호문구 변경",
    hint: "다른 기기에서 설정한 암호문구도 함께 변경됩니다. 동기화 키와 서버의 값은 그대로입니다.",
    /** 확인 단계. 서버의 복구본을 새것으로 덮어 앞 암호문구로 감싼 사본은 남지 않는다. */
    confirm: "변경하면 이전 복구 암호문구로는 동기화 키를 복구할 수 없습니다. 변경할까요?",
    yes: "변경",
  },
  disconnect: {
    title: "연결 해제",
    hint: "이 기기의 동기화 상태와 키를 삭제합니다. 이 기기의 값은 남습니다.",
    button: "연결 해제",
    confirm: "동기화 연결을 해제할까요?",
    yes: "연결 해제",
    no: "취소",
    shared: (ids: string) => `같은 기기 토큰을 쓰는 릴레이(${ids})도 함께 해제됩니다.`,
    sharedUnknown: (reason: string) => `함께 해제되는 릴레이를 확인하지 못했습니다: ${reason}`,
    blocked: (reason: string) => `릴레이 연결을 해제하지 못해 동기화 연결도 그대로 두었습니다: ${reason}`,
    blockedHint: "‘동기화만 연결 해제’를 누르면 릴레이 토큰이 이 기기에 남을 수 있습니다.",
    force: "동기화만 연결 해제",
    syncFailed: (reason: string, ids: string) => `${reason}. 릴레이(${ids}) 연결은 이미 해제했습니다.`,
    tokenMayRemain: "릴레이 토큰이 이 기기에 남아 있을 수 있습니다. ‘릴레이’에서 확인하세요.",
    done: "연결을 해제했습니다.",
    doneNotRevoked: "이 기기의 연결을 해제했습니다. 서버에 연결하지 못해 서버의 기기 목록에는 남아 있을 수 있습니다.",
    keysRemoved: (names: string) => `제공자(${names})의 키를 삭제했습니다.`,
  },
};
