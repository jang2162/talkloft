import type { CommandError, InstalledAppView, ProfileView, Saved } from "../bindings.ts";
import { keyLabel } from "../format.ts";
import { t } from "../i18n/index.ts";
import { objectParticle } from "../i18n/ko/particle.ts";
import type { NamedProfile } from "../i18n/profileName.ts";
import { appLabel, fieldErrorMessage, fieldErrorText, profileName, savedMessage } from "./screen.ts";

type SaveResult = Saved | { status: "error"; error: CommandError };

// 「프로필」 화면(config.md 「설정 화면: 프로필」, D-68 「프로필」)의 판단 로직. `profilesLogic.test.ts` 가 시험한다.

/** 목록 줄에 이름으로 보일 앱 수. 넘으면 「외 N」(작성자 판단 — 왼쪽 목록 폭에 두 이름이 들어간다). */
const LIST_APPS = 2;

export { objectParticle };

/** 이 기기에서 쓰는 전용 단축키: 이 기기 덮어쓰기(`hotkeys.profiles.<id>`)가 있으면 그것(`null` 이면 끔), 없으면 프로필 값. */
export function effectiveHotkey(profile: Pick<ProfileView, "hotkey" | "hotkey_override">): string | null {
  return profile.hotkey_override ? profile.hotkey_override.keys : profile.hotkey;
}

/** 대상 앱의 표시 이름(설치된 앱 목록에 없으면 번들 ID 그대로). 같은 이름은 한 번만. */
function appNames(profile: ProfileView, installed: InstalledAppView[]): string[] {
  const names: string[] = [];
  for (const bundle of profile.macos_bundle) {
    const name = appLabel(bundle, installed);
    if (!names.includes(name)) names.push(name);
  }
  return names;
}

/**
 * 왼쪽 목록 행의 둘째 줄(D-68 「프로필」): 「Slack, Discord · ⌥1」. 꺼졌으면 「꺼짐」, 기본 프로필이면 「기본 프로필」만
 * 보인다(시안). 창 제목 조건은 「창 제목」으로만 알린다(정규식은 길다).
 */
export function profileListLine(profile: ProfileView, installed: InstalledAppView[], mac: boolean): string {
  const text = t().profiles.list;
  if (!profile.enabled) return text.off;
  if (profile.is_default) return text.default;
  const names = appNames(profile, installed);
  const parts: string[] = [];
  if (names.length > 0) {
    const shown = names.length > LIST_APPS + 1 ? names.slice(0, LIST_APPS) : names;
    const rest = names.length - shown.length;
    parts.push(shown.join(", ") + (rest > 0 ? text.more(rest) : ""));
  }
  if (profile.window_title.length > 0) parts.push(text.windowTitle);
  const keys = effectiveHotkey(profile);
  if (keys) parts.push(keyLabel(keys, mac));
  return parts.length > 0 ? parts.join(" · ") : text.noTarget;
}

export type SummaryPiece = { kind: "text" | "apps" | "keys"; text: string };

/**
 * 머리 아래 한 줄 요약(config.md 「설정 화면: 프로필」): 「<앱>·<앱> 에서 말하거나 <단축키> 를 누르면 이 프로필로
 * 받아써요」. 앱 이름과 키는 조각을 나눠 화면이 굵게·키캡으로 그린다. 자동 선택 규칙(창 제목만이면 모든 앱, 다른 OS 앱
 * 목록만 있으면 이 기기에서는 고르지 않음)은 config.md 「profiles.yaml」을 따른다. 이 화면은 macOS 앱 목록만 고친다.
 */
export function profileSummary(profile: ProfileView, installed: InstalledAppView[], mac: boolean): SummaryPiece[] {
  const words = t().profiles.summary;
  const text = (value: string): SummaryPiece => ({ kind: "text", text: value });
  if (!profile.enabled) return [text(words.off)];
  const names = appNames(profile, installed);
  const titles = profile.window_title.length > 0;
  const otherOsOnly = names.length === 0 && (profile.windows_exe.length > 0 || profile.android_package.length > 0);
  const keys = effectiveHotkey(profile);
  const keyText = keys ? keyLabel(keys, mac) : null;

  const pieces: SummaryPiece[] = [];
  if (names.length > 0) {
    if (words.appsBefore) pieces.push(text(words.appsBefore));
    pieces.push({ kind: "apps", text: names.join("·") });
    if (words.appsAfter(titles)) pieces.push(text(words.appsAfter(titles)));
  } else if (titles && !otherOsOnly) {
    pieces.push(text(words.titlesOnly));
  }
  if (keyText) {
    const afterApps = pieces.length > 0;
    pieces.push(text(words.keysBefore(afterApps)), { kind: "keys", text: keyText }, text(words.keysAfter(keyText, afterApps)));
  } else if (pieces.length > 0) {
    pieces.push(text(words.end));
  }
  if (pieces.length === 0) {
    return [
      text(profile.is_default ? words.defaultOnly : words.unused),
    ];
  }
  if (profile.is_default) pieces.push(text(words.alsoDefault));
  // 이어진 글 조각은 하나로 붙인다(화면은 조각마다 요소를 그린다).
  return pieces.reduce<SummaryPiece[]>((out, piece) => {
    const last = out.at(-1);
    if (last?.kind === "text" && piece.kind === "text") last.text += piece.text;
    else out.push({ ...piece });
    return out;
  }, []);
}

export const summaryText = (pieces: SummaryPiece[]) => pieces.map((p) => p.text).join("");

/** `id` 프로필의 대상 앱 가운데 위의 프로필 `id`(목록 자리 `index`)가 먼저 가져가는 것(번들 ID, 이 프로필의 표기). */
export type Shadow = { id: string; index: number; apps: string[] };

/**
 * 위의 프로필에 가려 이 프로필로 오지 않는 대상 앱(hotkeys-profiles.md 「어떤 프로필을 쓰나」: 목록 순서상 처음 맞는
 * 프로필). 매칭 규칙은 core `Rule::matches` 를 따른다. 위의 프로필이 켜져 있고, 창 제목 조건이 없고, 같은 번들 ID 를
 * 가지면(대소문자 무시) 그 앱의 모든 창을 먼저 가져간다. 위 프로필에 창 제목 조건이 있으면 그 창에서만 맞아 실제로 가리는지
 * 정적으로 알 수 없으므로 알리지 않는다(거짓 경고를 내지 않는 쪽을 골랐다). 이 화면은 macOS 앱 목록만 본다.
 */
export function shadowedBy(profiles: ProfileView[], id: string): Shadow[] {
  const at = profiles.findIndex((p) => p.id === id);
  const mine = profiles[at];
  if (!mine || !mine.enabled) return [];
  const shadows: Shadow[] = [];
  const left = new Set(mine.macos_bundle);
  profiles.slice(0, at).forEach((above, index) => {
    if (!above.enabled || above.window_title.length > 0) return;
    const taken = new Set(above.macos_bundle.map((b) => b.toLowerCase()));
    const apps = [...left].filter((b) => taken.has(b.toLowerCase()));
    if (apps.length === 0) return;
    for (const app of apps) left.delete(app);
    shadows.push({ id: above.id, index, apps });
  });
  return shadows;
}

/**
 * 가림 경고 한 줄: 「Slack 에서는 위에 있는 「메신저」 프로필이 먼저 맞아 이 프로필이 쓰이지 않아요.」. `profile` 이 이 기기에서
 * 전용 단축키를 가지면 그 단축키로 고르면 앱보다 먼저 쓰이므로(core `ProfileRules::choose` 가 `forced` 를 먼저 본다) 「앱으로는」
 * 가려진다고만 말한다.
 */
export function shadowText(
  shadow: Shadow,
  profile: Pick<ProfileView, "hotkey" | "hotkey_override">,
  profiles: ProfileView[],
  installed: InstalledAppView[],
): string {
  const above = profiles.find((p) => p.id === shadow.id);
  const apps = shadow.apps.map((b) => appLabel(b, installed)).join(", ");
  const name = above ? profileName(above) : shadow.id;
  const target = t().profiles.target;
  return effectiveHotkey(profile) ? target.shadowedByApp(apps, name) : target.shadowed(apps, name);
}

/** 끌기: 포인터 높이 `y` 가 놓일 틈(0 = 맨 위 앞, n = 맨 끝 뒤). `mids` 는 행마다의 세로 가운데(위에서부터). */
export function dropSlot(y: number, mids: number[]): number {
  return mids.filter((mid) => mid < y).length;
}

/** 틈 `slot` 에 놓으면 `from` 행이 옮겨 갈 자리(자기를 뺀 목록에서의 자리). 자기 앞뒤 틈이면 제자리다. */
export function dropTarget(from: number, slot: number): number {
  return slot > from ? slot - 1 : slot;
}

/** 끄는 동안 화면에만 보이는 순서. 놓기 전에는 저장하지 않는다(놓을 때 한 번, `move_to`). */
export function previewOrder<T>(items: T[], from: number, to: number): T[] {
  const next = items.slice();
  const [moved] = next.splice(from, 1);
  next.splice(to, 0, moved);
  return next;
}

/** `⌥↑`·`⌥↓`(D-68 「프로필」). 끝에서 더 못 가면 `null` 이라 쓰지 않는다. */
export function altArrowMove(e: { key: string; altKey: boolean }, index: number, length: number): "up" | "down" | null {
  if (!e.altKey) return null;
  if (e.key === "ArrowUp") return index > 0 ? "up" : null;
  if (e.key === "ArrowDown") return index < length - 1 ? "down" : null;
  return null;
}

/** 순서를 바꾼 뒤 화면 읽기 프로그램에 읽힐 문장. `to` 는 0부터다. */
export function moveAnnouncement(name: string, to: number, total: number): string {
  return t().profiles.list.moved(name, to + 1, total);
}

/**
 * 프로필을 지운 뒤 고를 프로필(포커스도 그 행으로 간다): 지운 자리의 다음 것, 끝이었으면 앞의 것. 남은 것이 없으면 `null`
 * (포커스는 「새로」로). `ids` 는 지우기 전 목록이다.
 */
export function selectionAfterDelete(ids: string[], deleted: string): string | null {
  const at = ids.indexOf(deleted);
  const rest = ids.filter((id) => id !== deleted);
  if (rest.length === 0) return null;
  return rest[Math.min(Math.max(at, 0), rest.length - 1)];
}

/** 프로필을 지운 뒤 화면 읽기 프로그램에 읽힐 문장. */
export function deleteAnnouncement(name: string): string {
  return t().profiles.list.deleted(name);
}

/** 복제 작은 창의 처음 이름(작성자 판단). */
export function copyName(profile: NamedProfile): string {
  return t().profiles.dialog.copyName(profileName(profile));
}

/**
 * 프로필 글칸(이름·추가 지시문·붙여넣기 키·아이콘)을 떠날 때 쓸 값. 저장된 값과 같으면 `null`(쓰지 않는다), 비우면 `""` —
 * 이 칸들은 비우면 키를 지운다(기본 설정의 `commitText` 와 다른 점).
 */
export function profileTextCommit(draft: string, stored: string | null): string | null {
  const value = draft.trim();
  return value === (stored ?? "").trim() ? null : value;
}

/** 「LLM 건너뛸 단어 수」 칸을 떠날 때. 0 이상 정수가 아니면 칸 아래 오류이고 쓰지 않는다. */
export function wordsCommit(draft: string, stored: number): { words: number } | { error: string } | null {
  const text = draft.trim();
  if (!/^\d+$/.test(text)) return { error: t().profiles.cleanup.skipInvalid };
  const words = Number(text);
  return words === stored ? null : { words };
}

/** 「새로」·복제가 저장된 뒤 목록에 새로 생긴 `id`(이름에서 만든 `id` 는 화면이 미리 알지 못한다). */
export function createdId(before: string[], after: string[]): string | null {
  return after.find((id) => !before.includes(id)) ?? null;
}

/** 작은 창의 저장 결과를 칸 옆 오류(이름·`id`)와 그 밖의 진단 줄로 나눈다. */
export function dialogErrors(result: SaveResult): { name: string | null; id: string | null; other: string[] } {
  const out = { name: null as string | null, id: null as string | null, other: [] as string[] };
  if (result.status === "saved") return out;
  if (result.status === "error") return { ...out, other: [savedMessage(result).text] };
  for (const error of result.errors) {
    if (error.part === "profiles" && (error.path === "name" || error.path === "id")) out[error.path] ??= fieldErrorMessage(error);
    else out.other.push(fieldErrorText(error));
  }
  return out;
}

/**
 * 프로필 이름 칸을 떠날 때 쓸 값. 칸에는 보이는 이름(기본 이름 그대로면 화면 언어의 이름, `profileName`)을 보이므로, 그대로
 * 떠나면 쓰지 않는다 — 영어 화면에서 칸을 지나기만 해도 「Messenger」가 저장되면 사용자 모르게 값이 바뀐다(D-27, D-70).
 */
export function profileNameCommit(draft: string, profile: NamedProfile): string | null {
  if (draft.trim() === profileName(profile).trim()) return null;
  return profileTextCommit(draft, profile.name);
}
