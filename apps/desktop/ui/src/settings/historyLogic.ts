import { type HistoryFilter, type HistoryShowChoice, type KeyChoice, ROUTES } from "../bindings.ts";
import type { Tone } from "../format.ts";
import type { IconName } from "../iconPaths.ts";
import { t } from "../i18n/index.ts";
import { type NamedProfile, profileName } from "../i18n/profileName.ts";

// 「기록」 화면의 순수 함수(storage.md 「수정을 어떻게 수집하나」, D-68 「기록」): 경로 필터, 드롭다운 값, 날짜 묶음, 상태
// 칩, 빈 목록 문구. `historyLogic.test.ts` 가 시험한다.

// --- 경로 --------------------------------------------------------------------------------

/** 빈 칸(`null`)을 경로에 적는 표시. */
const MISSING = "-";
/** 빈 문자열을 경로에 적는 표시(빈 경로 칸은 `parseRoute` 가 버린다). */
const EMPTY = "_";
/** 그 칸을 거르지 않음(통계의 「모든 앱」 등). */
const ANY = "*";

/**
 * 기록 화면의 앱·프로필 필터 경로(`#/history/filter/<앱>/<프로필>`). 둘 다 거르지 않으면 기록 화면 그대로다. 값 안의
 * `-`·`_`·`*` 는 이스케이프해 세 표시와 겹치지 않게 한다(`encodeURIComponent` 는 셋을 그대로 둔다).
 */
export function historyFilterRoute(app: KeyChoice, profile: KeyChoice): string {
  if (app.kind === "any" && profile.kind === "any") return ROUTES.history;
  const seg = (c: KeyChoice) =>
    c.kind === "any"
      ? ANY
      : c.kind === "missing"
        ? MISSING
        : c.value === ""
          ? EMPTY
          : encodeURIComponent(c.value).replace(/-/g, "%2D").replace(/_/g, "%5F").replace(/\*/g, "%2A");
  return `${ROUTES.history}/filter/${seg(app)}/${seg(profile)}`;
}

/** 통계 「앱·프로필별」 표 한 줄 → 그 앱·프로필의 기록. 빈 칸(`null`)은 그 열이 빈 발화다. */
export function historyRowRoute(app: string | null, profile: string | null): string {
  const choice = (v: string | null): KeyChoice => (v == null ? { kind: "missing" } : { kind: "is", value: v });
  return historyFilterRoute(choice(app), choice(profile));
}

/**
 * 통계 품질 묶음의 「기록에서 보기」. 통계의 프로필·앱 필터(빈 문자열 = 모두)가 있으면 넘긴다. 기간은 넘기지 않는다 —
 * 기록 화면에 기간 거르기가 없다(D-68 「통계」).
 */
export function statsToHistoryRoute(profile: string, app: string): string {
  const choice = (v: string): KeyChoice => (v === "" ? { kind: "any" } : { kind: "is", value: v });
  return historyFilterRoute(choice(app), choice(profile));
}

/** `historyFilterRoute` 의 꼬리(`filter/<앱>/<프로필>`)를 푼다. 아니면 `null`. */
export function parseHistoryFilter(rest: string[]): { app: KeyChoice; profile: KeyChoice } | null {
  if (rest[0] !== "filter" || rest.length < 3) return null;
  const val = (v: string): KeyChoice =>
    v === ANY
      ? { kind: "any" }
      : v === MISSING
        ? { kind: "missing" }
        : { kind: "is", value: v === EMPTY ? "" : decodeURIComponent(v) };
  try {
    return { app: val(rest[1]), profile: val(rest[2]) };
  } catch {
    return null;
  }
}

// --- 머리의 거르기 ------------------------------------------------------------------------

/** 드롭다운 `<select>` 의 값. 「모두」·「빈 칸」은 글자로 쓸 수 없는 앞 글자로 값과 갈린다. */
export function keyChoiceValue(choice: KeyChoice): string {
  return choice.kind === "any" ? "\u0000any" : choice.kind === "missing" ? "\u0000missing" : `=${choice.value}`;
}

export function keyChoiceOf(value: string): KeyChoice {
  if (value.startsWith("=")) return { kind: "is", value: value.slice(1) };
  return value === "\u0000missing" ? { kind: "missing" } : { kind: "any" };
}

/**
 * 드롭다운 목록: 「모두」, 기록에 있는 값(`null` 은 빈 칸), 그리고 목록에 없지만 고른 값(통계에서 넘어온 값). 고른 값이
 * 목록에서 빠지면 `<select>` 가 첫 칸을 보여 거르는 것과 보이는 것이 달라진다.
 */
export function keyOptions(
  keys: (string | null)[],
  current: KeyChoice,
  label: (value: string | null) => string,
  anyLabel: string,
): { choice: KeyChoice; label: string }[] {
  const options: { choice: KeyChoice; label: string }[] = [{ choice: { kind: "any" }, label: anyLabel }];
  const has = (c: KeyChoice) => options.some((o) => keyChoiceValue(o.choice) === keyChoiceValue(c));
  const add = (v: string | null) => {
    const choice: KeyChoice = v == null ? { kind: "missing" } : { kind: "is", value: v };
    if (!has(choice)) options.push({ choice, label: label(v) });
  };
  // 빈 칸을 「모두」 바로 아래에 둔다.
  if (keys.includes(null)) add(null);
  for (const k of keys) if (k != null) add(k);
  if (current.kind !== "any") add(current.kind === "missing" ? null : current.value);
  return options;
}

/** 명령에 보낼 필터. 검색어 앞뒤 공백은 지운다(빈 글이면 찾지 않는다). */
export function historyFilter(search: string, show: HistoryShowChoice, app: KeyChoice, profile: KeyChoice): HistoryFilter {
  return { search: search.trim(), show, app, profile };
}

/**
 * 필터 칩 「주의 필요 N」. 수는 내비 배지와 같은 값(`attention_count`)이다. 칩은 자리가 넉넉해 내비처럼 `99+` 로 줄이지
 * 않는다. 0 이거나 아직 못 읽었으면 수를 붙이지 않는다.
 */
export function attentionChipLabel(count: number | null): string {
  return count ? t().history.attentionCount(count) : t().history.attention;
}

/** 빈 목록의 문구. 거르기 때문에 비었으면 그렇다고 말하고 「필터 지우기」를 둔다. */
export function emptyText(filter: HistoryFilter): { title: string; body: string; canClear: boolean } {
  const text = t().history.empty;
  const filtered = filter.search !== "" || filter.show !== "all" || filter.app.kind !== "any" || filter.profile.kind !== "any";
  if (!filtered) return { title: text.none, body: text.noneBody, canClear: false };
  if (filter.show === "attention" && filter.search === "" && filter.app.kind === "any" && filter.profile.kind === "any") {
    return { title: text.attention, body: text.attentionBody, canClear: true };
  }
  return { title: text.filtered, body: text.filteredBody, canClear: true };
}

/** 한 번에 읽는 줄 수. 더 오래된 것은 검색어·필터로 좁혀 찾는다(명령의 상한은 500). */
export const HISTORY_LIMIT = 200;

/** 목록이 한도까지 찼을 때 목록 아래 한 줄. */
export function limitText(count: number): string | null {
  return count >= HISTORY_LIMIT ? t().history.limit(HISTORY_LIMIT) : null;
}

/** 앱 이벤트 하나(`bindings.ts` 의 `events.*`). */
type Listenable = { listen: (callback: () => void) => Promise<() => void> };

/**
 * 「주의 필요」 수를 다시 셀 때: 받아쓰기가 끝났을 때(`dictation-finished` 는 기록을 DB 에 쓴 뒤에 나간다)와 창이 다시
 * 포커스를 받을 때. 7일이 지나 저절로 빠지는 것은 알리는 이벤트가 없어, 열어 둔 창의 배지가 낡지 않게 돌아올 때 다시 센다.
 * 기록 목록도 같은 때 다시 읽는다 — 칩 수만 줄고 「주의 필요」 목록의 줄·바탕색이 그대로면 둘이 갈린다. 돌려주는 함수로
 * 모두 끊는다.
 */
export function listenForAttentionRefresh(
  sources: { dictationFinished: Listenable },
  win: { addEventListener: (name: "focus", cb: () => void) => void; removeEventListener: (name: "focus", cb: () => void) => void },
  read: () => void,
): () => void {
  const off = sources.dictationFinished.listen(() => read());
  const onFocus = () => read();
  win.addEventListener("focus", onFocus);
  return () => {
    void off.then((f) => f());
    win.removeEventListener("focus", onFocus);
  };
}

// --- 목록 --------------------------------------------------------------------------------

/** 로컬 날짜 키(`2026-11-23`). */
function dayKey(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** 시각이 없는 줄(명령이 시각을 읽지 못했을 때)의 묶음 키. 날짜 키와 겹치지 않는다. */
const NO_DAY = "none";

/**
 * 오늘 / 어제 / 날짜 묶음(사용자 시간대). 목록은 이미 새것부터라 순서를 그대로 둔다. 어제는 날짜를 함께 적고(시안 「어제 ·
 * 11월 22일」), 올해가 아니면 연도를 붙인다. 시각이 없는 줄은 「날짜 모름」 묶음에 둔다 — 거르면 줄이 말없이 빠진다.
 */
export function dayGroups<T extends { created_at_ms: number | null }>(
  items: T[],
  now: number,
): { key: string; title: string; items: T[] }[] {
  const today = new Date(now);
  const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
  const groups: { key: string; title: string; items: T[] }[] = [];
  for (const item of items) {
    const ms = item.created_at_ms;
    const key = ms == null ? NO_DAY : dayKey(ms);
    const same = groups.find((g) => g.key === key);
    if (same) {
      same.items.push(item);
      continue;
    }
    groups.push({ key, title: ms == null ? t().history.unknownDay : dayTitle(ms, now, yesterday.getTime()), items: [item] });
  }
  return groups;
}

function dayTitle(ms: number, now: number, yesterday: number): string {
  const at = new Date(ms);
  const when = t().errors.when;
  const date = when.date(at.getMonth() + 1, at.getDate());
  const key = dayKey(ms);
  if (key === dayKey(now)) return t().history.today;
  if (key === dayKey(yesterday)) return t().history.yesterday(date);
  return at.getFullYear() === new Date(now).getFullYear() ? date : when.withYear(at.getFullYear(), date);
}

/** 줄의 시각 「14:52」. 시도 두 자리로 맞춰 열이 흔들리지 않게 한다. */
export function clockText(ms: number): string {
  const at = new Date(ms);
  return `${String(at.getHours()).padStart(2, "0")}:${String(at.getMinutes()).padStart(2, "0")}`;
}

export type StatusChip = { tone: Tone; icon: IconName; text: string; attention: boolean };

/**
 * 줄의 상태 칩. 정상 발화(`inserted`)는 칩이 없고, 그 밖의 상태만 색 바탕 + 아이콘 + 문장 세 겹이다(D-68 「기록」).
 * `attention` 은 「주의 필요」 넷(`clipboard_only`·`insert_unconfirmed`·`insert_failed`·`failed`, D-78)이라 줄 바탕에도
 * 색이 든다.
 */
export function statusChip(status: string, mac: boolean): StatusChip | null {
  const text = t().history.chip;
  switch (status) {
    case "inserted":
      return null;
    case "clipboard_only":
      return {
        tone: "warn",
        icon: "clip",
        text: text.clipboardOnly(mac ? "⌘V" : "Ctrl+V"),
        attention: true,
      };
    case "insert_unconfirmed":
      return { tone: "warn", icon: "alert", text: text.insertUnconfirmed, attention: true };
    case "insert_failed":
      return { tone: "error", icon: "alert", text: text.insertFailed, attention: true };
    case "failed":
      return { tone: "error", icon: "alert", text: text.failed, attention: true };
    case "cancelled":
      return { tone: "info", icon: "x", text: text.cancelled, attention: false };
    case "empty":
      return { tone: "info", icon: "mic", text: text.empty, attention: false };
    default:
      return { tone: "info", icon: "info", text: status, attention: false };
  }
}

/** 「주의 필요」를 세는 기간(store `ATTENTION_WINDOW_MS`, 지금부터 168시간). */
export const ATTENTION_WINDOW_MS = 168 * 60 * 60 * 1000;

/**
 * 줄 바탕에 주의 색을 입히는가: 「주의 필요」 넷이고 최근 168시간 안(경계 포함)이다. 7일이 지난 줄은 칩(상태 문장)은 그대로
 * 두고 바탕색만 뺀다 — 칩 「주의 필요 N」과 내비 배지가 세지 않는 줄이 색으로 그 수에 든 것처럼 보이지 않게.
 */
export function highlighted(item: { status: string; created_at_ms: number | null }, now: number): boolean {
  if (item.created_at_ms == null) return false;
  return statusChip(item.status, false)?.attention === true && item.created_at_ms >= now - ATTENTION_WINDOW_MS;
}

/** 프로필 편집 화면의 기본 색과 같다(색을 정하지 않은 프로필). */
export const PROFILE_DEFAULT_COLOR = "#7c5cff";

/**
 * 줄의 프로필 색 점. 지금 설정에 있는 프로필이면 그 색(없으면 기본 색)과 이름, 지운 프로필이면 색 없이 id 다. 프로필이 없는
 * 발화는 점이 없다.
 */
export function profileDot(
  profileId: string | null,
  profiles: (NamedProfile & { color: string | null })[],
): { color: string | null; name: string } | null {
  if (profileId == null) return null;
  const profile = profiles.find((p) => p.id === profileId);
  if (!profile) return { color: null, name: profileId };
  return { color: profile.color ?? PROFILE_DEFAULT_COLOR, name: profileName(profile) };
}
