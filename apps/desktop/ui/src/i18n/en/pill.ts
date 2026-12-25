import type { Messages } from "../ko/index.ts";
import { count } from "./plural.ts";

// 칩 글자(`…Mark`)는 숫자만이다 — 아이콘(연필·복사)이 뜻을 나누고, 「Edit 12 chars」는 같은 줄의 조각 텍스트 자리를 줄인다.
// 풀어 쓴 말은 `…Label`(마우스·화면 읽기)에 있다.
const chars = (n: number) => count(n, "character");

export const pill = {
  noProfile: "Dictation",
  recording: "Recording",
  elapsed: "Recording time",
  partial: "Transcribed so far",
  listening: "Listening",
  preview: "Preview",
  done: "Done",
  opensInPreview: "Opens in preview",
  previewWaiting: "Earlier text is waiting",
  stage: {
    transcribing: "Transcribing",
    cleaning: "Cleaning up",
    loadingModel: "Loading model",
    relay: "Processing on the relay",
  },
  pick: {
    hotkey: { mark: "Key", label: "Profile chosen by its own shortcut" },
    app_match: { mark: "App", label: "Profile chosen for the current app" },
  },
  selection: {
    commandMark: (n: number) => n.toLocaleString("en-US"),
    commandLabel: (n: number) => `Rewrites the ${chars(n)} of selected text as you say`,
    commandNotice: (provider: string) => `Sends the selection to ${provider} to rewrite it`,
    contextMark: (n: number) => n.toLocaleString("en-US"),
    contextLabel: (n: number) => `Includes ${chars(n)} of selected text — Backspace removes it from this dictation`,
    contextNotice: (provider: string) => `Sends the selection to ${provider} for cleanup · Backspace to remove`,
    contextRelayNotice: (relay: string) => `Sends the selection to the relay (${relay}) as you speak · Backspace drops it from the result`,
  },
  hint: {
    paste: "to paste",
    todos: (mac: boolean) => `See the to-dos in the ${mac ? "menu bar" : "tray"} icon`,
  },
} satisfies Messages["pill"];
