import type { UILabels } from "@develma/ui";
import type { Lang } from "./index.ts";

// `@develma/ui` 의 부품이 스스로 적는 글(닫기, 불러오는 중 등). 기본값이 한국어라 영어만 준다. 이 앱이 쓰는 부품의 것만 있다.

const en: Partial<UILabels> = {
  close: "Close",
  confirm: "OK",
  cancel: "Cancel",
  actionFailed: "That didn't work. Try again in a moment.",
  undo: "Undo",
  notifications: "Notifications",
  loading: "Loading",
  remove: (name) => (name ? `Remove ${name}` : "Remove"),
  expand: "Expand",
  collapse: "Collapse",
  moreActions: (action) => `${action}, more`,
  clearSearch: "Clear search",
  increase: "Increase",
  decrease: "Decrease",
  dateIncomplete: "Enter the full date.",
  dateImpossible: "That date doesn't exist. Check it again.",
  saved: "Saved",
  changed: "Changed",
  reset: "Reset",
  mainMenu: "Main menu",
  steps: "Steps",
  previous: "Previous",
  next: "Next",
  trendUp: "Up",
  trendDown: "Down",
  trendFlat: "No change",
  meter: "Meter",
  progress: "Progress",
  opensInNewWindow: "opens in a new window",
};

export function uiLabels(lang: Lang): Partial<UILabels> | undefined {
  return lang === "en" ? en : undefined;
}
