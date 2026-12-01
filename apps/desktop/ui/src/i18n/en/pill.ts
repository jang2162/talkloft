import type { Messages } from "../ko/index.ts";
import { count } from "./plural.ts";

const chars = (n: number) => count(n, "char");

export const pill = {
  noProfile: "Dictation",
  recording: "Recording",
  elapsed: "Recording time",
  partial: "Transcribed so far",
  listening: "Listening",
  stage: {
    transcribing: "Transcribing",
    cleaning: "Cleaning up",
    loadingModel: "Loading model",
  },
  pick: {
    hotkey: { mark: "Key", label: "Profile chosen by its own shortcut" },
    app_match: { mark: "App", label: "Profile chosen for the current app" },
  },
  selection: {
    commandMark: (n: number) => `Edit ${chars(n)}`,
    commandLabel: (n: number) => `Rewrites the ${chars(n)} of selected text as you say`,
    commandNotice: (provider: string) => `Sends the selection to ${provider} to rewrite it`,
    contextMark: (n: number) => chars(n),
    contextLabel: (n: number) => `Includes ${chars(n)} of selected text — Backspace removes it from this dictation`,
    contextNotice: (provider: string) => `Sends the selection to ${provider} for cleanup · Backspace to remove`,
  },
  hint: {
    paste: "to paste",
    todos: (mac: boolean) => `See the to-dos in the ${mac ? "menu bar" : "tray"} icon`,
  },
} satisfies Messages["pill"];
