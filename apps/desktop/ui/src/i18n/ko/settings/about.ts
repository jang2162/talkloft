// 「정보」 화면(`About.tsx`): 앱 판과 라이선스 고지(distribution.md 「라이선스 고지」).

export const about = {
  title: "정보",
  intro: "Talkloft 판과, 앱에 함께 들어 있는 다른 소프트웨어의 라이선스예요.",
  version: (v: string) => `Talkloft ${v}`,
  appLicense: "Talkloft 는 MIT 라이선스예요.",
  licensesTitle: "라이선스",
  show: "보기",
  hide: "닫기",
  loading: "불러오는 중…",
  /** 고지마다 이름과 한 줄 설명(`NoticeId`). */
  notices: {
    third_party: { name: "함께 넣은 코드와 모델", detail: "Handy, Silero VAD, opus-rs, ONNX Runtime" },
    onnx_runtime_license: { name: "ONNX Runtime 1.24.2 라이선스", detail: "MIT" },
    onnx_runtime_notices: { name: "ONNX Runtime 1.24.2 제3자 고지", detail: "ONNX Runtime 에 들어 있는 라이브러리" },
    cargo_licenses: { name: "Rust 라이브러리", detail: "앱과 CLI 에 들어 있는 Cargo 의존" },
    npm_licenses: { name: "화면 라이브러리", detail: "설정 창 등 화면 코드의 npm 의존" },
  },
};
