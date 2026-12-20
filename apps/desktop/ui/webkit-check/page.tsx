import { StrictMode, useRef } from "react";
import { createRoot } from "react-dom/client";
import { applyResult, highlighted, metaOf, setLocked } from "../src/preview/editor/state";
import { TextEditor, type TextEditorHandle } from "../src/preview/editor/TextEditor";
import "../src/styles.css";

// 확인용 페이지(`run.mjs` 가 빌드해 띄운다). 앱 빌드에는 들어가지 않는다. 글은 주소의 `?text=` 로 받는다. `?panel` 이면
// 에디터만이 아니라 패널 전체를 띄운다.

const initial = new URLSearchParams(location.search).get("text") ?? "";
const changes: unknown[] = [];
const selections: unknown[] = [];

function Page() {
  const editor = useRef<TextEditorHandle>(null);
  Object.assign(window, {
    check: { editor: () => editor.current, changes, selections, applyResult, highlighted, metaOf, setLocked },
  });
  return (
    <div className="preview">
      <TextEditor
        ref={editor}
        initial={initial}
        onChange={(text, selection, meta) => changes.push({ text, selection, meta })}
        onSelectionDone={(range) => selections.push(range)}
      />
      <footer>
        <button type="button">밖</button>
      </footer>
    </div>
  );
}

document.body.classList.add("preview-window");
const root = document.getElementById("root");
if (root) {
  const Screen = new URLSearchParams(location.search).has("panel") ? (await import("./panel")).PanelPage : Page;
  createRoot(root).render(
    <StrictMode>
      <Screen />
    </StrictMode>,
  );
}
