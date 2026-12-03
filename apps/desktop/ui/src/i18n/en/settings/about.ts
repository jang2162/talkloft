import type { Messages } from "../../ko/index.ts";

export const about = {
  title: "About",
  intro: "The Talkloft version, and the licenses of other software that ships with the app.",
  version: (v: string) => `Talkloft ${v}`,
  appLicense: "Talkloft is MIT licensed.",
  licensesTitle: "Licenses",
  show: "View",
  hide: "Close",
  loading: "Loading…",
  notices: {
    third_party: { name: "Bundled code and models", detail: "Handy, Silero VAD, opus-rs, ONNX Runtime" },
    onnx_runtime_license: { name: "ONNX Runtime 1.24.2 license", detail: "MIT" },
    onnx_runtime_notices: { name: "ONNX Runtime 1.24.2 third-party notices", detail: "Libraries inside ONNX Runtime" },
    cargo_licenses: { name: "Rust libraries", detail: "Cargo dependencies in the app and CLI" },
    npm_licenses: { name: "Window libraries", detail: "npm dependencies of the settings window and other screens" },
  },
} satisfies Messages["about"];
