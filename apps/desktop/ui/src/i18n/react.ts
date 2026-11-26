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
 * 셸이 정한 언어를 받아 둔다. 창이 처음 그리기 전에 한 번 읽고(`ready`), 그 뒤 `ui-language-changed` 를 따른다. 읽지
 * 못하면(셸이 아직 명령을 받지 않는 등) 원문인 한국어로 그린다.
 */
export function startLanguageSync(): Promise<void> {
  void events.uiLanguageChanged.listen((e) => setLang(e.payload.language));
  return commands.uiLanguage().then(setLang, () => undefined);
}
