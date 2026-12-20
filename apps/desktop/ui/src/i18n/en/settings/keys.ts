import type { Messages } from "../../ko/index.ts";

export const keys = {
  title: "API Keys",
  intro: "Keys for LLM cleanup and remote speech recognition. They're kept only in the OS secure storage.",
  emptyTitle: "No provider uses a key",
  emptyBefore: "Add ",
  emptyCode: "api_key: keychain:name",
  emptyAfter: " to a provider's settings, import them, and it shows up here.",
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
    otherServer: "Other server",
    otherServerProviders: (names: string) => `(Affected providers: ${names})`,
    envPresent: (name: string) => `Read from environment variable ${name}`,
    envMissing: (name: string) => `Environment variable ${name} is not set`,
    envUnreadable: (name: string) => `Couldn't read environment variable ${name}`,
  },
} satisfies Messages["keys"];
