// 화면 언어. 처음에는 브라우저 언어를 따르고 사람이 고르면 그 값을 브라우저에 둔다. 화면은 `useLang()`(`react.ts`)으로
// 언어가 바뀌면 다시 그린다.
import { en } from "./en.ts";
import { type Key, ko } from "./ko.ts";

export type Lang = "ko" | "en";
export type { Key };

const DICTIONARIES: Record<Lang, Record<Key, string>> = { ko, en };

let current: Lang = "ko";
const listeners = new Set<() => void>();

export function lang(): Lang {
  return current;
}

export function setLang(next: Lang) {
  if (next === current) return;
  current = next;
  if (typeof document !== "undefined") document.documentElement.lang = next;
  for (const listener of listeners) listener();
}

export function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** 브라우저의 언어 목록에서 처음 나오는 한국어·영어. 둘 다 없으면 영어다. */
export function detectLang(languages: readonly string[]): Lang {
  const first = languages.map((l) => l.toLowerCase().split("-")[0]).find((l) => l === "ko" || l === "en");
  return (first as Lang | undefined) ?? "en";
}

export function t(key: Key, values: Record<string, string | number> = {}): string {
  return DICTIONARIES[current][key].replace(/\{(\w+)\}/g, (hole, name: string) => String(values[name] ?? hole));
}
