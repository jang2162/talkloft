import type { Messages } from "../../ko/index.ts";

export const keys = {
  title: "API Keys",
  intro: "Keys for LLM cleanup and remote speech recognition servers. They go only into the OS secure storage, never into the screen, logs or settings files.",
  emptyTitle: "No provider uses a key",
  emptyBefore: "Add ",
  emptyCode: "api_key: keychain:name",
  emptyAfter: " to a provider's settings and it shows up here.",
  reason: (reason: string) => `Reason: ${reason}`,
  details: "Details",
  reference: "Reference in settings: ",
  replace: "Replace with a new key",
  paste: "Paste key",
  save: "Save",
  delete: "Delete",
  deleteConfirm: (title: string) => `Delete the ${title} key from the secure store? A deleted key can't be recovered.`,
  input: (title: string) => `${title} key`,
  state: {
    present: "Stored",
    missing: "Not set",
    unreadable: "Couldn't read",
    envPresent: (name: string) => `Read from environment variable ${name}`,
    envMissing: (name: string) => `Environment variable ${name} is not set`,
    envUnreadable: (name: string) => `Couldn't read environment variable ${name}`,
  },
} satisfies Messages["keys"];
