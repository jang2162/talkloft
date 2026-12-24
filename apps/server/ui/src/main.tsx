import { UIProvider } from "@develma/ui";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { startLang } from "./i18n/react";
import "./styles.css";

const root = document.getElementById("root");
if (!root) {
  throw new Error("#root element is missing from index.html");
}

startLang();
createRoot(root).render(
  <StrictMode>
    {/* 묻는 단추를 두 번 두드린 둘째 누름이 확인 창의 단추까지 누르지 않게 한다. 토스트는 쓰지 않는다. */}
    <UIProvider toastRegion={false}>
      <App />
    </UIProvider>
  </StrictMode>,
);
