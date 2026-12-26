// 「정보」 화면(`About.tsx`): 앱 판과 라이선스 고지(distribution.md 「라이선스 고지」).

export const about = {
  title: "정보",
  version: (v: string) => `Talkloft ${v}`,
  licenses: "오픈소스 라이선스",
  /** 합친 원문의 맨 앞 줄(`aboutLogic.ts`). */
  appLicenseHeading: "Talkloft(MIT 라이선스)",
  /** 업데이트 묶음(distribution.md 「자동 업데이트」, `updateLogic.ts`). */
  update: {
    title: "업데이트",
    current: "현재 버전",
    lastChecked: "마지막 확인",
    never: "확인 기록 없음",
    check: "업데이트 확인",
    checking: "확인 중",
    auto: "업데이트 자동 확인",
    autoHint: "켜면 하루에 한 번 확인하고 새 버전을 다운로드합니다.",
    channel: "업데이트 채널",
    channelHint: "시험을 선택하면 출시 전 버전도 받습니다. 정식으로 바꾸면 더 높은 정식 버전이 나올 때까지 지금 버전을 사용합니다.",
    channels: { stable: "정식", preview: "시험" },
    status: {
      idle: "확인 기록 없음",
      checking: "새 버전 확인 중",
      up_to_date: "최신 버전입니다",
      downloading: (version: string, percent: number | null) =>
        percent == null ? `새 버전 ${version} 다운로드 중` : `새 버전 ${version} 다운로드 중 (${percent}%)`,
      ready: (version: string) => `새 버전 ${version}을 다운로드했습니다. 앱을 다시 시작하면 적용됩니다.`,
      install_failed: (version: string, reason: string) => `앱을 종료할 때 새 버전 ${version}을 설치하지 못했습니다. ${reason}`,
    },
    failed: {
      not_configured: "이 빌드에서는 업데이트를 확인할 수 없습니다. 새 버전은 GitHub Releases에서 다운로드하세요",
      network: "GitHub에 연결하지 못했습니다. 네트워크를 확인한 뒤 다시 시도하세요",
      rate_limited: "GitHub의 요청 한도를 초과해 확인하지 못했습니다. 1시간 뒤에 다시 시도하세요",
      bad_signature: "다운로드한 파일의 서명이 올바르지 않아 설치하지 않았습니다. 파일이 변조되었을 수 있습니다",
      bad_manifest: "새 버전 정보를 읽지 못했습니다. 잠시 후 다시 시도하세요",
      no_release: "자동 업데이트 정보가 없습니다. 새 버전은 GitHub Releases에서 다운로드하세요",
      no_build_for_this_device: "새 버전에 이 Mac용 파일이 없습니다",
      not_installable: "설치한 앱이 아니라서 업데이트를 확인할 수 없습니다",
      read_only_location: "앱이 업데이트할 수 없는 위치에 있습니다. ‘응용 프로그램’ 폴더로 이동한 뒤 다시 열고 업데이트를 확인하세요",
      other: "업데이트하지 못했습니다. ‘문제 해결’에서 진단 정보를 내보내 알려 주세요",
    },
    restart: "지금 다시 시작",
    restartWaiting: "녹음, 처리, 미리보기가 끝나면 다시 시작할 수 있습니다.",
  },
  show: "보기",
  hide: "닫기",
  loading: "불러오는 중",
  /** 합친 원문에서 고지마다 앞에 붙는 머리 줄(`NoticeId`). */
  notices: {
    third_party: "포함된 코드와 모델 (Handy, Silero VAD, opus-rs, ONNX Runtime)",
    onnx_runtime_license: "ONNX Runtime 1.24.2 라이선스",
    onnx_runtime_notices: "ONNX Runtime 1.24.2 제3자 고지",
    cargo_licenses: "Rust 라이브러리",
    npm_licenses: "화면 라이브러리 (npm)",
  },
};
