import { useSyncExternalStore } from "react";
import { commands, events } from "../bindings";
import { type Lang, lang, type Messages, setLang, subscribe, t } from "./index.ts";

/** 지금 화면 언어. 바뀌면 부른 컴포넌트가 다시 그린다. */
export function useLang(): Lang {
  return useSyncExternalStore(subscribe, lang, lang);
}

/** 지금 언어의 사전. 창의 뿌리(`Settings` 등)가 부르면 그 아래 전부가 언어가 바뀔 때 다시 그린다. */
export function useT(): Messages {
  useLang();
  return t();
}

/**
 * 셸이 정한 언어를 받아 둔다. `ui-language-changed` 구독을 먼저 걸고 그 뒤 지금 값을 읽는다 — 거꾸로 하면 읽은 뒤 구독이
 * 걸리기 전에 바뀐 언어를 놓친다. 읽지 못하면(셸이 아직 명령을 받지 않는 등) 원문인 한국어로 그린다. 창은 이것이 끝난 뒤
 * 처음 그린다(`main.tsx`).
 */
export async function startLanguageSync(): Promise<void> {
  // 이벤트가 명령 응답보다 먼저 오면 명령 응답(옛 값)이 덮지 않게, 이벤트를 받은 뒤의 응답은 버린다.
  let changed = false;
  await events.uiLanguageChanged
    .listen((e) => {
      changed = true;
      setLang(e.payload.language);
    })
    .catch(() => undefined);
  const current = await commands.uiLanguage().catch(() => null);
  if (current && !changed) setLang(current);
}
