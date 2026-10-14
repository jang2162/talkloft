import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { Pill } from "./pill/Pill";
import { Settings } from "./settings/Settings";
import "./styles.css";

const root = document.getElementById("root");
if (!root) {
  throw new Error("#root element is missing from index.html");
}

// 창 두 종류가 같은 페이지를 쓴다(workspace.md 「데스크톱 UI」). 창 라벨은 src-tauri 의 `pill::LABEL`, `windows::MAIN`.
const isPill = getCurrentWebviewWindow().label === "pill";
document.body.classList.add(isPill ? "pill-window" : "settings-window");

createRoot(root).render(<StrictMode>{isPill ? <Pill /> : <Settings />}</StrictMode>);
