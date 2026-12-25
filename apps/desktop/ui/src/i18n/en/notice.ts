import type { Messages } from "../ko/index.ts";
import { count } from "./plural.ts";

export const notice = {
  clipboard: {
    focus_changed: "You switched apps, so it's on the clipboard only",
    focus_unknown: "No app to paste into, so it's on the clipboard only",
    accessibility_denied: "No Accessibility permission, so it's on the clipboard only",
    input_blocked: "Admin app, so it's on the clipboard only",
    paste_failed: "Couldn't paste, so it's on the clipboard only",
    selection_changed: "The selection changed, so it's on the clipboard only",
    not_editable: "The text isn't editable, so it's on the clipboard only",
  },
  notReady: {
    model_missing: (model: string) => `The speech recognition model (${model}) isn't downloaded`,
    model_downloading: "Downloading the speech recognition model",
    model_loading: "Loading the speech recognition model",
    model_failed: "The speech recognition model can't be used",
    no_microphone: "No microphone found",
    microphone_denied: "No microphone permission",
    microphone_failed: "Couldn't open the microphone",
    vad_failed: "Couldn't set up speech detection",
  },
  modelProblem: {
    unknown_provider: (provider: string) => `Couldn't find the speech recognition provider in the settings (${provider})`,
    no_model: "The speech recognition provider settings have no model",
    unknown_model: (model: string) =>
      `This model isn't in the catalog (${model}). Choose the model file yourself`,
    unknown_quant: (model: string, quant: string) => `The model (${model}) has no ${quant} quantization`,
    not_downloaded: (model: string) => `The speech recognition model (${model}) isn't downloaded`,
    missing_file: (path: string) => `Model file not found: ${path}`,
    unverified: "Couldn't verify the downloaded model file. Download checks it first",
    unreadable: "Couldn't read the model file",
    load_failed: "Couldn't load the model",
  },
  kinds: {
    insert_failed: "Couldn't insert. You can paste it again from History",
    transcription_failed: "Couldn't transcribe",
    nothing_heard: "Didn't hear anything",
    not_ready: (reason: string) => `Can't record: ${reason}`,
    no_history: "No history yet",
    no_retry_audio: "No recording to process again",
    preview_open: "Finish the preview first",
  },
  command: {
    no_selection: "Select the text to change first",
    excluded: "Selected text isn't read in this app",
    refused: "Selected text isn't read in password fields",
    too_long: (chars: number, max: number) =>
      `The selection is too long (${count(chars, "character")}, max ${max.toLocaleString("en-US")})`,
    llm_disabled: "LLM is off for this profile",
    rewrite_failed: "Couldn't rewrite the selection. It's unchanged",
  },
  relayFallback: {
    reason: {
      timeout: "The relay didn't answer in time",
      unavailable: "Couldn't reach the relay",
      auth: "The relay refused this device's token",
      invalid_output: "The relay's reply didn't fit",
    },
    inserted: (reason: string) => `${reason}, so this device processed it`,
    failed: (reason: string) => `${reason}, and this device couldn't transcribe it either`,
  },
  limit: {
    name: { audio: "speech", tokens: "cleanup" },
    outcome: {
      inserted: (limit: string) => `This month's ${limit} limit is used up, so the relay was skipped`,
      not_transcribed: (limit: string) => `Couldn't transcribe. This month's ${limit} limit on the relay is used up`,
      not_rewritten: (limit: string) =>
        `Couldn't rewrite the selection. This month's ${limit} limit on the relay is used up`,
    },
    resets: (date: string) => `Available again from ${date}`,
  },
  earlier: (text: string) => `Previous dictation: ${text}`,
} satisfies Messages["notice"];
