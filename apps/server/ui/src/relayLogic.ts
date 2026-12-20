// 릴레이 화면의 초안과 판단(순수 함수). 키·클라우드 확인의 규칙은 docs/guides/design/server.md 「화면」.
import type { DraftEntry, KeyChange, RelayEntry, RelaySave, RelayView } from "./types.ts";

export type Role = "stt" | "llm";
export const ROLES: readonly Role[] = ["stt", "llm"];

export type Settings = Record<string, unknown>;

export type Item = {
  /** 화면 안에서만 쓰는 이름. 순서를 바꾸거나 ID 를 고쳐도 그대로다. */
  uid: string;
  /** 지금 파일에서 이어받는 항목. 새 항목은 `null`. */
  previousId: string | null;
  id: string;
  settings: Settings;
  /** 사람이 「오디오와 글이 나간다」를 확인한 주소([`endpointOf`]). 지금 주소가 여기 있을 때만 `allow_cloud` 다. */
  confirmed: string[];
  /** 저장 전까지 여기에만 있는 새 키. */
  newKey: string;
  /** 저장한 키를 쓰지 않는다. */
  dropKey: boolean;
  /** 주소가 바뀌어 넣은 새 키를 버렸다. 새 키나 「쓰지 않음」을 정할 때까지 저장하지 않는다. */
  keyDiscarded: boolean;
  /** 버린 뒤 사람이 저장된 키를 그대로 쓰기로 골랐다. 주소가 바뀌거나 새 키를 치면 사라진다. */
  keptSaved: boolean;
  /** 종류를 바꾸며 비운 칸을 종류별로 둔다. 키는 두지 않는다. */
  stash: Record<string, Settings>;
};

export type Draft = { revision: string; stt: Item[]; llm: Item[] };

export const KINDS: Record<Role, readonly string[]> = {
  stt: ["openai_compatible", "deepgram", "elevenlabs"],
  llm: ["openai_compatible", "anthropic"],
};

const CLOUD_KINDS = ["deepgram", "elevenlabs", "anthropic"];

/** `base_url` 을 적지 않으면 서버가 쓰는 주소(`crates/config`, `crates/llm`). */
export const DEFAULT_URL: Record<string, string> = {
  deepgram: "https://api.deepgram.com/v1",
  elevenlabs: "https://api.elevenlabs.io/v1",
  anthropic: "https://api.anthropic.com/v1",
};

/** 종류를 바꾸면 비우는 칸. 앞 종류의 서버에만 맞는 값이다. 그 밖의 칸은 모르는 것까지 둔다. */
const KIND_FIELDS = [
  "base_url",
  "model",
  "model_path",
  "quant",
  "device",
  "language",
  "zero_retention",
  "effort",
  "reasoning_effort",
];

const text = (value: unknown) => (typeof value === "string" ? value : "");

export const kindOf = (settings: Settings) => text(settings.type);

export const isCloudKind = (settings: Settings) => CLOUD_KINDS.includes(kindOf(settings));

function addressOf(settings: Settings): string | null {
  const url = text(settings.base_url).trim() || DEFAULT_URL[kindOf(settings)];
  return url ? url.replace(/\/+$/, "") : null;
}

/** 키와 클라우드 확인이 묶이는 곳: 종류와 주소. 서버의 `endpoint_of` 와 같다. */
export function endpointOf(settings: Settings): string | null {
  const address = addressOf(settings);
  return address && `${kindOf(settings)} ${address}`;
}

export function hostOf(settings: Settings): string | null {
  const address = addressOf(settings);
  if (!address) return null;
  try {
    return new URL(address).host || null;
  } catch {
    return null;
  }
}

function hostnameOf(settings: Settings): string | null {
  try {
    return new URL(addressOf(settings) ?? "").hostname || null;
  } catch {
    return null;
  }
}

const isIp = (host: string) => host.startsWith("[") || /^\d+\.\d+\.\d+\.\d+$/.test(host);

/** 루프백·사설망·`localhost`. 서버의 `is_loopback_or_private` 와 같은 범위다. */
function isPrivate(host: string): boolean {
  if (host === "localhost" || host === "[::1]") return true;
  if (host.startsWith("[")) return (parseInt(host.slice(1).split(":")[0] || "0", 16) & 0xfe00) === 0xfc00;
  if (!isIp(host)) return false;
  const [a, b] = host.split(".").map(Number);
  return a === 127 || a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168) || (a === 100 && b >= 64 && b <= 127);
}

export function isCloud(settings: Settings): boolean {
  if (isCloudKind(settings)) return true;
  const host = hostnameOf(settings);
  return host !== null && !isPrivate(host);
}

/** 이름으로 적은 내 서버 종류. 서버는 클라우드로 보고 상태를 확인하지 않는다. */
export function isByName(settings: Settings): boolean {
  const host = hostnameOf(settings);
  return !isCloudKind(settings) && host !== null && host !== "localhost" && !isIp(host);
}

export function keyMustBeReentered(saved: RelayEntry, edited: Settings): boolean {
  const to = endpointOf(edited);
  return saved.key !== "none" && (to === null || to !== endpointOf(saved.settings));
}

let serial = 0;
const nextUid = () => `u${++serial}`;

function fromEntry(entry: RelayEntry): Item {
  const endpoint = endpointOf(entry.settings);
  return {
    uid: nextUid(),
    previousId: entry.id,
    id: entry.id,
    settings: { ...entry.settings },
    confirmed: entry.allow_cloud && endpoint ? [endpoint] : [],
    newKey: "",
    dropKey: false,
    keyDiscarded: false,
    keptSaved: false,
    stash: {},
  };
}

export function toDraft(view: RelayView): Draft {
  return { revision: view.revision, stt: view.stt.map(fromEntry), llm: view.llm.map(fromEntry) };
}

export function newItem(role: Role, draft: Draft): Item {
  const taken = new Set([...draft.stt, ...draft.llm].map((item) => item.id));
  let n = 1;
  while (taken.has(`${role}-${n}`)) n++;
  return {
    uid: nextUid(),
    previousId: null,
    id: `${role}-${n}`,
    settings: { type: "openai_compatible" },
    confirmed: [],
    newKey: "",
    dropKey: false,
    keyDiscarded: false,
    keptSaved: false,
    stash: {},
  };
}

export function savedOf(view: RelayView, role: Role, item: Item): RelayEntry | undefined {
  return item.previousId === null ? undefined : view[role].find((entry) => entry.id === item.previousId);
}

/** 주소가 달라지면 앞 주소에 넣은 키와 「쓰지 않음」을 버린다. */
function withSettings(item: Item, settings: Settings): Item {
  if (endpointOf(item.settings) === endpointOf(settings)) return { ...item, settings };
  const keyDiscarded = item.keyDiscarded || item.newKey.trim() !== "";
  return { ...item, settings, newKey: "", dropKey: false, keyDiscarded, keptSaved: false };
}

/** `undefined` 와 빈 글은 칸을 지운다. */
export function setField(item: Item, field: string, value: unknown): Item {
  const settings = { ...item.settings };
  if (value === undefined || value === "") delete settings[field];
  else settings[field] = value;
  return withSettings(item, settings);
}

const kindFields = (settings: Settings): Settings =>
  Object.fromEntries(KIND_FIELDS.filter((field) => field in settings).map((field) => [field, settings[field]]));

/** 앞서 그 종류에 두었던 값을, 없으면 저장된 종류의 저장된 값을 되살린다. 키는 되살리지 않는다. */
export function setType(item: Item, kind: string, saved?: RelayEntry): Item {
  const stash = { ...item.stash, [kindOf(item.settings)]: kindFields(item.settings) };
  const settings: Settings = { ...item.settings, type: kind };
  for (const field of KIND_FIELDS) delete settings[field];
  const stored = saved && kindOf(saved.settings) === kind ? kindFields(saved.settings) : {};
  return { ...withSettings(item, { ...settings, ...(stash[kind] ?? stored) }), stash };
}

export function isConfirmed(item: Item): boolean {
  const endpoint = endpointOf(item.settings);
  return endpoint !== null && item.confirmed.includes(endpoint);
}

export function confirmCloud(item: Item, on: boolean): Item {
  const endpoint = endpointOf(item.settings);
  if (endpoint === null) return item;
  const others = item.confirmed.filter((e) => e !== endpoint);
  return { ...item, confirmed: on ? [...others, endpoint] : others };
}

export type Issue = "reenterKey" | "confirmCloud";

/** 저장하기 전에 사람이 정해야 하는 것. */
export function issuesOf(saved: RelayEntry | undefined, item: Item): Issue[] {
  const issues: Issue[] = [];
  const lost = (item.keyDiscarded && !item.keptSaved) || (saved !== undefined && keyMustBeReentered(saved, item.settings));
  if (lost && !item.newKey.trim() && !item.dropKey) issues.push("reenterKey");
  if (isCloud(item.settings) && !isConfirmed(item)) issues.push("confirmCloud");
  return issues;
}

/** 새 키를 버린 항목이 저장된 종류·주소로 돌아왔고 저장된 키가 있다. */
export function canKeepSaved(saved: RelayEntry | undefined, item: Item): boolean {
  return (
    item.keyDiscarded &&
    !item.keptSaved &&
    !item.newKey.trim() &&
    saved !== undefined &&
    saved.key !== "none" &&
    !keyMustBeReentered(saved, item.settings)
  );
}

export const keepSaved = (item: Item): Item => ({ ...item, keptSaved: true, dropKey: false });

export const typeKey = (item: Item, value: string): Item => ({ ...item, newKey: value, dropKey: false, keptSaved: false });

export function issueText(saved: RelayEntry | undefined, item: Item, issue: Issue) {
  return issue === "reenterKey" && canKeepSaved(saved, item)
    ? ("relayScreen.issue.keyDiscarded" as const)
    : (`relayScreen.issue.${issue}` as const);
}

function keyOf(saved: RelayEntry | undefined, item: Item): KeyChange {
  if (item.newKey.trim()) return { action: "set", value: item.newKey };
  return saved && saved.key !== "none" && !item.dropKey ? { action: "keep" } : { action: "none" };
}

export function toEntry(saved: RelayEntry | undefined, item: Item): DraftEntry & { allow_cloud: boolean } {
  return {
    id: item.id,
    previous_id: item.previousId,
    settings: item.settings,
    allow_cloud: isConfirmed(item),
    key: keyOf(saved, item),
  };
}

export function toSave(view: RelayView, draft: Draft): RelaySave {
  const list = (role: Role) => draft[role].map((item) => toEntry(savedOf(view, role, item), item));
  return { revision: draft.revision, stt: list("stt"), llm: list("llm") };
}

/** 저장하면 달라지는 것만 견준다. 칸의 순서, 빈 칸, 끈 용어 싣기는 같다. 키 값은 싣지 않는다. */
function meaning(saved: RelayEntry | undefined, item: Item): string {
  const { previous_id, id, settings, allow_cloud, key } = toEntry(saved, item);
  const fields = Object.entries(settings)
    .filter(([name, value]) => value !== null && !(name === "vocabulary" && value === false))
    .sort(([a], [b]) => a.localeCompare(b));
  return JSON.stringify([previous_id, id, fields, allow_cloud, key.action]);
}

export function isUnchanged(saved: RelayEntry | undefined, item: Item): boolean {
  return saved !== undefined && meaning(saved, item) === meaning(saved, fromEntry(saved));
}

export function isDirty(view: RelayView, draft: Draft): boolean {
  return ROLES.some(
    (role) =>
      draft[role].length !== view[role].length ||
      draft[role].some((item, i) => item.previousId !== view[role][i].id || !isUnchanged(view[role][i], item)),
  );
}

/** 지금 파일의 그 항목 키를 서버가 읽지 못했는가. 키를 새로 정했으면 아니다. */
export function isUnreadable(view: RelayView, role: Role, item: Item): boolean {
  if (view.state !== "missing_keys" || item.newKey || item.dropKey) return false;
  const at = view[role].findIndex((entry) => entry.id === item.previousId);
  return at >= 0 && view.problems.some((line) => line.startsWith(`${role}[${at}]`));
}

/** 범위를 벗어나면 그대로다. */
export function move<T>(list: T[], from: number, to: number): T[] {
  if (from === to || from < 0 || to < 0 || from >= list.length || to >= list.length) return list;
  const next = [...list];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}
