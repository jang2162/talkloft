import { useSyncExternalStore } from "react";
import { detectLang, type Lang, lang, setLang, subscribe } from "./index.ts";

const STORE = "talkloft.console.lang";

/** 지금 화면 언어. 바뀌면 부른 컴포넌트가 다시 그린다. */
export function useLang(): Lang {
  return useSyncExternalStore(subscribe, lang, lang);
}

/** 저장해 둔 언어, 없으면 브라우저 언어. 저장소를 막은 브라우저에서도 화면은 뜬다. */
export function startLang() {
  let saved: string | null = null;
  try {
    saved = localStorage.getItem(STORE);
  } catch {
    // 저장한 값이 없는 것과 같다.
  }
  const first = saved === "ko" || saved === "en" ? saved : detectLang(navigator.languages);
  setLang(first);
  document.documentElement.lang = first;
}

export function chooseLang(next: Lang) {
  setLang(next);
  try {
    localStorage.setItem(STORE, next);
  } catch {
    // 이번 화면에서만 바뀐다.
  }
}
