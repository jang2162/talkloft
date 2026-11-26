import type { Messages } from "../../ko/index.ts";
import { count } from "../plural.ts";

export const troubleshoot = {
  title: "Troubleshooting",
  intro: "Logs and diagnostics to use when reporting a problem. The app never sends them anywhere.",
  contentDebug: {
    title: "Content debug mode",
    unavailable: "Unavailable because logging couldn't be set up.",
    on: (until: string) => `On. Dictated text is written to a separate log file until ${until}.`,
    off: "Off. Dictated text isn't written to the logs.",
    oneHour: "Turn On for 1 Hour",
    oneDay: "Turn On for 24 Hours",
    turnOff: "Turn Off",
    aboutBefore: "While it's on, dictated text is written only to ",
    aboutFile: "logs/content-date.log",
    aboutAfter:
      " and the tray icon gets a red dot. It turns off by itself when the time is up, and the content log is deleted 24 hours after it turns off. Window titles, the clipboard and API keys are never logged, even when it's on.",
  },
  diagnostics: {
    title: "Export Diagnostics",
    intro: "Bundles logs, a copy of the settings and system info into one zip file. Nothing is sent anywhere.",
    showFiles: "Show Included Files",
    withheld: " (only the reason, instead of a settings copy)",
    excluded: (list: string) => `Not included: ${list}`,
    includeContent: "Also include content debug logs (they contain dictated text)",
    making: "Creating…",
    make: "Choose Location and Create",
    made: "Created: ",
    skipped: (n: number) => ` (${count(n, "file")} deleted in the meantime ${n === 1 ? "was" : "were"} left out)`,
  },
} satisfies Messages["troubleshoot"];
