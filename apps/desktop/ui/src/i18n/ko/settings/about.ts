// 「정보」 화면(`About.tsx`): 앱 판과 라이선스 고지(distribution.md 「라이선스 고지」).

export const about = {
  title: "정보",
  version: (v: string) => `Talkloft ${v}`,
  licenses: "오픈소스 라이선스",
  /** 합친 원문의 맨 앞 줄(`aboutLogic.ts`). */
  appLicenseHeading: "Talkloft — MIT 라이선스",
  /** 업데이트 묶음(distribution.md 「자동 업데이트」, `updateLogic.ts`). */
  update: {
    title: "업데이트",
    current: "지금 판",
    lastChecked: "마지막 확인",
    never: "아직 확인하지 않았어요",
    check: "업데이트 확인",
    checking: "확인하는 중…",
    auto: "업데이트 자동 확인",
    autoHint: "켜면 하루 한 번 확인해 새 판을 받아 두고, 끄면 「업데이트 확인」을 누를 때만 확인해요.",
    status: {
      idle: "이번 실행에서는 아직 확인하지 않았어요",
      checking: "새 판이 있는지 확인하는 중이에요",
      up_to_date: "지금 판이 가장 새것이에요",
      downloading: (version: string, percent: number | null) =>
        percent == null ? `새 판 ${version} 을 받는 중이에요` : `새 판 ${version} 을 받는 중이에요 (${percent}%)`,
      ready: (version: string) => `새 판 ${version} 을 받아 두었어요. 앱을 다시 시작하면 적용돼요.`,
      install_failed: (version: string, reason: string) => `앱을 끝낼 때 새 판 ${version} 을 설치하지 못했어요. ${reason}`,
    },
    failed: {
      not_configured: "이 빌드에는 업데이트 서명 키가 없어 확인할 수 없어요. 새 판은 GitHub Releases 에서 받으세요",
      network: "GitHub 에 연결하지 못했어요. 네트워크를 확인한 뒤 다시 확인해 주세요",
      bad_signature: "받은 업데이트 파일의 서명이 Talkloft 의 서명과 맞지 않아 설치하지 않았어요. 파일이 바뀌었을 수 있어요",
      bad_manifest: "새 판 정보를 읽지 못했어요. 잠시 뒤 다시 확인해 주세요",
      no_release: "GitHub 에 자동 업데이트 정보가 없어요. 새 판은 GitHub Releases 에서 직접 받으세요",
      no_build_for_this_device: "새 판에 이 Mac 용 파일이 없어요",
      not_installable: "설치한 앱에서 연 것이 아니라 업데이트를 확인하지 않았어요",
      read_only_location: "Talkloft 가 바꿀 수 없는 자리에 있어요. 앱을 「응용 프로그램」 폴더로 옮겨 다시 연 뒤 업데이트를 확인해 주세요",
      other: "업데이트하지 못했어요. 문제 해결의 진단 정보로 알려 주세요",
    },
    restart: "지금 재시작",
    restartWaiting: "녹음·처리·미리보기가 끝나면 재시작할 수 있어요.",
  },
  show: "보기",
  hide: "닫기",
  loading: "불러오는 중…",
  /** 합친 원문에서 고지마다 앞에 붙는 머리 줄(`NoticeId`). */
  notices: {
    third_party: "함께 넣은 코드와 모델 (Handy, Silero VAD, opus-rs, ONNX Runtime)",
    onnx_runtime_license: "ONNX Runtime 1.24.2 라이선스",
    onnx_runtime_notices: "ONNX Runtime 1.24.2 제3자 고지",
    cargo_licenses: "Rust 라이브러리",
    npm_licenses: "화면 라이브러리 (npm)",
  },
};
