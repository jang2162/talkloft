import { UIProvider } from "@develma/ui";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { startLanguageSync, useLang } from "./i18n/react";
import { uiLabels } from "./i18n/uiLabels";
import { Pill } from "./pill/Pill";
import { Preview } from "./preview/Preview";
import { Settings } from "./settings/Settings";
import "./styles.css";

const root = document.getElementById("root");
if (!root) {
  throw new Error("#root element is missing from index.html");
}

// 창 세 종류가 같은 페이지를 쓴다(workspace.md 「데스크톱 UI」). 창 라벨은 src-tauri 의 `pill::LABEL`,
// `preview_panel::LABEL`, `windows::MAIN`.
const label = getCurrentWebviewWindow().label;
const kind = label === "pill" ? "pill" : label === "preview" ? "preview" : "settings";
document.body.classList.add(`${kind}-window`);
if (kind === "settings") document.body.classList.add("ui-root");

/** 설정 창만 `@develma/ui` 의 부품을 쓴다. 부품의 글은 화면 언어를 따른다. */
function SettingsWindow() {
  return (
    <UIProvider labels={uiLabels(useLang())}>
      <Settings />
    </UIProvider>
  );
}

const screen = kind === "pill" ? <Pill /> : kind === "preview" ? <Preview /> : <SettingsWindow />;
// 셸이 정한 화면 언어를 받은 뒤 처음 그린다(D-70) — 한국어로 그렸다가 영어로 바뀌는 깜박임을 피한다.
void startLanguageSync().then(() => createRoot(root).render(<StrictMode>{screen}</StrictMode>));
