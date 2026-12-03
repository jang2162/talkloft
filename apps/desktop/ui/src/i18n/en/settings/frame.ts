import type { Messages } from "../../ko/index.ts";
import { count } from "../plural.ts";

export const frame = {
  navLabel: "Settings",
  nav: {
    home: "Home",
    dictation: "Dictation",
    settings: "General",
    profiles: "Profiles",
    dictionary: "Dictionary",
    playground: "Playground",
    activity: "Activity",
    history: "History",
    stats: "Stats",
    manage: "Manage",
    apiKeys: "API Keys",
    sync: "Sync",
    relay: "Relay",
    transfer: "Import & Export",
    troubleshoot: "Troubleshooting",
    about: "About",
  },
  attention: "Needs attention",
  record: "Record",
  readiness: {
    checking: "Checking",
    ready: "Ready",
    todos: (n: number) => count(n, "thing to do", "things to do"),
  },
  toast: {
    notApplied: "The changed settings have errors, so they weren't applied. Talkloft keeps using the last working settings.",
    applied: "Applied the changed settings.",
  },
  startupError: {
    title: "Talkloft couldn't start",
    lede: "Fix the reason below, then restart the app.",
    restart: "Restart app",
  },
  unreadable: {
    title: "Couldn't read the settings, so dictation didn't start",
    lede: (reason: string) =>
      `Reason: ${reason}. Your history, models, and logs are untouched. Choose one of the three options below.`,
    resetTitle: "Reset to defaults",
    resetBefore: "The current settings file isn't deleted. It's moved aside as ",
    resetFileName: "settings.db.unreadable-<date>-<time>",
    resetMiddle: ", then new default settings are created and the app restarts. You can get the saved values out with ",
    resetCommand: "talkloft settings export --db <moved file>",
    resetAfter: ".",
    reset: "Reset to defaults",
    importTitle: "Import YAML",
    importBefore: "Pick exported settings files (",
    importAfter:
      ", etc.) and they're checked first. If they pass, the current settings file is moved aside and new settings are created from your files. Parts you didn't pick get the defaults. If the check fails, nothing changes.",
    pickFile: "Choose Files",
    pickFolder: "Choose Folder",
    unchanged: "Nothing changed.",
  },
} satisfies Messages["frame"];
