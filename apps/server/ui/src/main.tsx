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
    <App />
  </StrictMode>,
);
