import type {
  DictationLanguageView,
  PackChoiceView,
  PackDictionaryView,
  PackItemStateView,
  PackItemView,
  PackNameView,
  PackNoticeView,
} from "../bindings";
import { lang, lookup, t } from "../i18n/index.ts";

// 받아쓰기 언어 팩(D-76 작업 C)의 상태 → 문구. 화면(`DictationLanguage.tsx`·`PackDictionary.tsx`)은 이 함수만 부른다.

/** 팩 표시 이름: 화면 언어로 `name.ko`·`name.en` 을 고른다(D-76 — 화면 언어가 팩에 닿는 곳은 이것 하나). */
export function packName(name: PackNameView): string {
  return lang() === "ko" ? name.ko : name.en;
}

/** 섞어 쓰는 언어 코드의 이름. 같은 `id` 의 팩이 있으면 그 이름, 없으면 화면 사전의 표, 거기도 없으면 코드 그대로. */
export function languageName(code: string, packs: PackChoiceView[]): string {
  const pack = packs.find((p) => p.id === code);
  if (pack) return packName(pack.name);
  return lookup(t().prefs.dictation.languageNames, code) ?? code;
}

/** 받아쓰기 언어 고르기의 항목: 이름 · rev N, 실험·가져온 팩 표시. */
export function packOptions(view: DictationLanguageView): { value: string; label: string }[] {
  const text = t().prefs.dictation;
  return view.packs.map((pack) => {
    const marks = [pack.experimental ? text.experimental : null, pack.origin === "imported" ? text.imported : null].filter(
      (mark): mark is string => mark != null,
    );
    const label = text.option(packName(pack.name), pack.revision);
    return { value: pack.id, label: marks.length ? `${label} (${marks.join(", ")})` : label };
  });
}

export function primaryPack(view: DictationLanguageView): PackChoiceView | undefined {
  return view.packs.find((p) => p.id === view.primary);
}

/**
 * 섞어 쓰는 언어 하나를 켜거나 끈 뒤의 목록(고른 순서). 상한을 넘으면 `null` — 저장하지 않고 칸 아래에 알린다. 켜는 것은 끝에
 * 더하고, 이미 있으면 그대로다.
 */
export function toggleMixed(current: string[], code: string, on: boolean, max: number): string[] | null {
  if (!on) return current.filter((c) => c !== code);
  if (current.includes(code)) return current;
  if (current.length >= max) return null;
  return [...current, code];
}

/** 가져온 팩에 붙는 안내 줄: 늘 「가져온 팩」, 내장 팩을 가리면 그 말, 앱에 더 새 판이 있으면 그 판. */
export function importedLines(pack: PackChoiceView): string[] {
  if (pack.origin !== "imported") return [];
  const text = t().prefs.dictation;
  const lines = [text.importedHint];
  if (pack.shadows_bundled) lines.push(text.shadowsBundled);
  if (pack.newer_bundled != null) lines.push(text.newerBundled(pack.newer_bundled));
  return lines;
}

/** 첫 열기 알림의 줄: 제목, 출처가 바뀌었으면 그 줄, 판마다의 `changelog`, 값이 달라진 항목 수. */
export function noticeLines(notice: PackNoticeView): { title: string; lines: string[] } {
  const text = t().prefs.dictation;
  const lines: string[] = [];
  if (notice.from_origin !== notice.to_origin) {
    lines.push(text.noticeSource(text.origins[notice.from_origin], text.origins[notice.to_origin]));
  }
  for (const line of notice.changelog) lines.push(`rev ${line.revision}: ${line.note}`);
  if (notice.changed > 0) lines.push(text.noticeChanged(notice.changed));
  return { title: text.noticeTitle(packName(notice.name), notice.from_revision, notice.to_revision), lines };
}

/** 「팩에서」 항목 상태의 이름과 색. */
export function itemStateText(state: PackItemStateView): { text: string; tone: "ok" | "muted" | "info" } {
  const text = t().dictionary.pack.states[state];
  return { text, tone: state === "active" ? "ok" : state === "overridden" ? "info" : "muted" };
}

/** 항목에 놓을 동작. 끈 항목은 「켜기」, 쓰는 항목은 「끄기」, 덮어쓰지 않은 항목만 「내 사전으로 복사」. 「팩 값이 바뀜」은 따로. */
export function itemActions(item: PackItemView): ("hide" | "unhide" | "copy")[] {
  const actions: ("hide" | "unhide" | "copy")[] = [item.hidden ? "unhide" : "hide"];
  if (item.state !== "overridden") actions.push("copy");
  return actions;
}

/** 묶음의 항목을 용어·치환으로 나눈다(순서는 합친 사전과 같다: 혼용 칸 → 바탕 칸). */
export function splitItems(group: PackDictionaryView): { terms: PackItemView[]; rules: PackItemView[] } {
  return {
    terms: group.items.filter((i) => i.kind === "vocabulary"),
    rules: group.items.filter((i) => i.kind === "replacements"),
  };
}

/** 항목 옆의 작은 글: 치환이면 `→ 바꿀 말`, 혼용 칸이면 그 언어. */
export function itemDetail(item: PackItemView, packs: PackChoiceView[]): string[] {
  const parts: string[] = [];
  if (item.replacement) parts.push(`→ ${item.replacement.to}`);
  if (item.mixed) parts.push(t().dictionary.pack.mixedChip(languageName(item.mixed, packs)));
  return parts;
}
