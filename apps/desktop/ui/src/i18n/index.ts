import { en } from "./en/index.ts";
import { ko, type Messages } from "./ko/index.ts";

// 화면 언어와 사전(D-70 「번역 형식」). 셸이 정한 언어(`commands.uiLanguage`, `uiLanguageChanged`)를 `setLang` 으로 받고,
// 화면은 `useT()`(`i18n/react.ts`)로, 순수 함수(`*Logic.ts`·`screen.ts`)는 `t()` 로 지금 언어의 사전을 읽는다. 언어가
// 바뀌면 `useT()` 를 부른 창의 뿌리가 다시 그리고, 그 안의 순수 함수도 새 사전을 읽는다. 정하기 전(시험 포함)에는
// 원문인 한국어다.

export type Lang = "ko" | "en";
export type { Messages };

const DICTIONARIES: Record<Lang, Messages> = { ko, en };

let current: Lang = "ko";
const listeners = new Set<() => void>();

export function lang(): Lang {
  return current;
}

/** 지금 언어의 사전. */
export function t(): Messages {
  return DICTIONARIES[current];
}

/** 그 언어의 사전(시험과 언어 고르기 칸의 자기 이름 표시가 쓴다). */
export function messagesOf(language: Lang): Messages {
  return DICTIONARIES[language];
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

/** `Intl` 에 넘기는 지역. 숫자 묶음·날짜 순서를 화면 언어에 맞춘다. */
export function locale(): "ko-KR" | "en-US" {
  return current === "ko" ? "ko-KR" : "en-US";
}

export function formatNumber(value: number, options?: Intl.NumberFormatOptions): string {
  return new Intl.NumberFormat(locale(), options).format(value);
}

export function formatDateTime(value: number | Date, options?: Intl.DateTimeFormatOptions): string {
  return new Intl.DateTimeFormat(locale(), options).format(value);
}

/**
 * 코드 값(설정에 적힌 `hybrid` 등)으로 사전 표를 찾는다. 표는 `ko/` 에서 키를 고정한 객체라 `en/` 에 키가 빠지면 `tsc` 가
 * 잡는다 — 표에 `as Record<string, string>` 을 붙이면 그 검사가 빠지므로, 모르는 값을 받는 넓히기는 여기서만 한다. 표에
 * 없는 값(가져온 다른 값)이면 `undefined` 다. `toString` 같은 상속 이름은 표의 키가 아니다.
 */
export function lookup<T extends Record<string, string>>(table: T, key: string): string | undefined {
  return Object.hasOwn(table, key) ? table[key as keyof T] : undefined;
}
