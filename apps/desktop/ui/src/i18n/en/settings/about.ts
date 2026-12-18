import type { Messages } from "../../ko/index.ts";

export const about = {
  title: "About",
  version: (v: string) => `Talkloft ${v}`,
  licensesTitle: "Licenses",
  update: {
    title: "Updates",
    current: "Current version",
    lastChecked: "Last checked",
    never: "Not checked yet",
    check: "Check for Updates",
    checking: "Checking…",
    auto: "Check for updates automatically",
    autoHint: "On: once a day. Off: only when you press Check for Updates.",
    status: {
      idle: "Not checked during this run yet",
      checking: "Checking for a new version",
      up_to_date: "You're on the latest version",
      downloading: (version: string, percent: number | null) =>
        percent == null ? `Downloading version ${version}` : `Downloading version ${version} (${percent}%)`,
      ready: (version: string) => `Version ${version} is downloaded. Restart the app to apply it.`,
    },
    failed: {
      not_configured: "This build has no update signing key, so it can't check. Get new versions from GitHub Releases",
      network: "Couldn't connect to GitHub. Check your network and try again",
      bad_signature: "The downloaded update's signature doesn't match Talkloft's, so it wasn't installed. The file may have been altered",
      bad_manifest: "Couldn't read the new-version info. Try again in a moment",
      no_release: "GitHub has no auto-update info. Download new versions from GitHub Releases",
      no_build_for_this_device: "The new version has no file for this Mac",
      not_installable: "Not downloaded because this isn't the installed app",
      other: "Couldn't update. Report it with the diagnostics in Troubleshoot",
    },
    restart: "Restart Now",
    restartWaiting: "You can restart once recording, processing, and the preview are done.",
  },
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
