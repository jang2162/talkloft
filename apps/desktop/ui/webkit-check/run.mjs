// 미리보기 에디터(src/preview/editor)를 앱과 같은 엔진(WebKit)과 같은 CSP 에서 확인한다. 화면 없이 돈다.
//
//   pnpm --filter talkloft-ui exec playwright install webkit   # 처음 한 번
//   pnpm --filter talkloft-ui webkit-check [캡처를 둘 폴더]
//
// 앱의 index.html 에서 들머리 스크립트만 page.tsx 로 바꿔 빌드하고, Tauri 가 출시 빌드에서 하는 대로(`<style>` 마다 nonce,
// CSP 헤더의 style-src 에 같은 nonce) 내보낸다. 조합은 이벤트와 DOM 변경을 흉내 낸 것이라 진짜 한글 입력기는 사람이 본다.
import assert from "node:assert/strict";
import { randomInt } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join } from "node:path";
import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import { webkit } from "playwright";
import { build } from "vite";

const ui = fileURLToPath(new URL("..", import.meta.url));
const captures = process.argv[2];
const dist = mkdtempSync(join(tmpdir(), "talkloft-webkit-check-"));
const CSP = JSON.parse(readFileSync(join(ui, "../src-tauri/tauri.conf.json"), "utf8")).app.security.csp;
assert.equal(CSP, "default-src 'self'", "tauri.conf.json 의 CSP 가 바뀌었다. 아래 헤더 만들기를 Tauri 와 다시 맞춘다");

await build({
  root: ui,
  configFile: false,
  logLevel: "warn",
  plugins: [
    react(),
    {
      name: "check-page",
      transformIndexHtml: {
        order: "pre",
        handler(html) {
          assert.ok(html.includes("/src/main.tsx"));
          return html.replace("/src/main.tsx", "/webkit-check/page.tsx");
        },
      },
    },
  ],
  build: { outDir: dist, emptyOutDir: true, chunkSizeWarningLimit: 2000 },
});

// `/no-nonce` 는 nonce 를 빼고 내보낸다. CSP 가 실제로 막는지 보는 대조군이다.
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml" };
const server = createServer((req, res) => {
  const { pathname } = new URL(req.url, "http://localhost");
  const page = pathname === "/" || pathname === "/no-nonce";
  try {
    let body = readFileSync(join(dist, page ? "index.html" : pathname));
    res.setHeader("content-type", TYPES[extname(page ? ".html" : pathname) || ".html"] ?? "application/octet-stream");
    if (page) {
      const nonces = [];
      const html = body.toString().replace(/<style(?![^>]*\snonce)/g, (tag) => {
        if (pathname !== "/") return tag;
        nonces.push(String(randomInt(2 ** 47)));
        return `${tag} nonce="${nonces.at(-1)}"`;
      });
      body = html;
      const style = nonces.length ? `; style-src 'self' ${nonces.map((n) => `'nonce-${n}'`).join(" ")}` : "";
      res.setHeader("content-security-policy", CSP + style);
    }
    res.end(body);
  } catch {
    res.writeHead(404).end();
  }
});
await new Promise((done) => server.listen(0, "127.0.0.1", done));
const origin = `http://127.0.0.1:${server.address().port}`;

const browser = await webkit.launch({ headless: true });
console.log(`WebKit ${browser.version()}, ${origin}, pid ${process.pid}`);

/** 브라우저 안에서 쓰는 도우미. 조합은 WebKit 이 하는 순서(이벤트, DOM 변경, `input`)로 흉내 낸다. */
function helpers() {
  window.violations = [];
  addEventListener("securitypolicyviolation", (e) => window.violations.push(`${e.violatedDirective} ${e.blockedURI}`));
  const view = () => window.check.editor().view();
  const settle = () => new Promise((done) => setTimeout(() => requestAnimationFrame(() => setTimeout(done, 20)), 0));
  let marked = null;
  const write = (text) => {
    const sel = getSelection();
    let { anchorNode: node, anchorOffset: at } = sel;
    if (node.nodeType !== Node.TEXT_NODE) {
      const line = node.nodeType === Node.ELEMENT_NODE && node.closest(".cm-line") ? node : view().contentDOM.lastChild;
      const found = document.createTextNode("");
      line.insertBefore(found, line.childNodes[at] ?? null);
      if (line.lastChild.nodeName === "BR") line.lastChild.remove();
      [node, at] = [found, 0];
    }
    const from = marked !== null ? at - marked : at;
    node.replaceData(from, marked ?? 0, text);
    sel.collapse(node, from + text.length);
    marked = text.length;
  };
  const fire = (type, data) => view().contentDOM.dispatchEvent(new CompositionEvent(type, { data, bubbles: true }));
  const input = (type, data) =>
    view().contentDOM.dispatchEvent(new InputEvent(type, { data, inputType: "insertCompositionText", isComposing: true, bubbles: true }));
  window.h = {
    view,
    settle,
    text: () => view().state.doc.toString(),
    /** 화면에 그려진 글. 에디터가 쥔 글과 달라지면 글자가 겹치거나 빠진 것이다. */
    shown: () => [...view().contentDOM.querySelectorAll(".cm-line")].map((l) => l.textContent).join("\n"),
    lock: (on) => view().dispatch(window.check.setLocked(on)),
    start: () => {
      marked = null;
      fire("compositionstart", "");
    },
    async update(text) {
      fire("compositionupdate", text);
      input("beforeinput", text);
      write(text);
      input("input", text);
      await Promise.resolve();
    },
    end: (text) => {
      fire("compositionend", text);
      marked = null;
    },
    /** 선택한 글을 브라우저가 잰 자리. 줄을 나누는 요소의 상자를 빼려고 글 노드마다 잰다. */
    measured() {
      const { from, to } = view().state.selection.main;
      const boxes = [];
      const walk = document.createTreeWalker(view().contentDOM, NodeFilter.SHOW_TEXT);
      for (let n = walk.nextNode(); n; n = walk.nextNode()) {
        const start = view().posAtDOM(n, 0);
        const a = Math.max(from, start) - start;
        const b = Math.min(to, start + n.length) - start;
        if (a >= b) continue;
        const r = document.createRange();
        r.setStart(n, a);
        r.setEnd(n, b);
        boxes.push(...r.getClientRects());
      }
      const pick = (f, k) => Math.round(f(...boxes.map((x) => x[k])));
      return { left: pick(Math.min, "left"), top: pick(Math.min, "top"), right: pick(Math.max, "right"), bottom: pick(Math.max, "bottom") };
    },
    rect() {
      const r = window.check.editor().selectionRect();
      return r && { left: Math.round(r.left), top: Math.round(r.top), right: Math.round(r.right), bottom: Math.round(r.bottom) };
    },
    select(anchor, head) {
      view().dispatch({ selection: { anchor, head }, scrollIntoView: true });
      return settle();
    },
  };
}

async function open(text, { path = "/", dark = false } = {}) {
  const page = await browser.newPage({
    viewport: { width: 560, height: 360 },
    deviceScaleFactor: 2,
    colorScheme: dark ? "dark" : "light",
  });
  page.errors = [];
  page.on("pageerror", (e) => page.errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && page.errors.push(m.text()));
  await page.addInitScript(helpers);
  await page.goto(`${origin}${path}?text=${encodeURIComponent(text)}`);
  await page.waitForSelector(".cm-content");
  await page.evaluate(async () => {
    window.check.editor().focus();
    await window.h.settle();
  });
  return page;
}

const clean = async (page) => {
  assert.deepEqual(await page.evaluate(() => window.violations), []);
  assert.deepEqual(page.errors, []);
};
const shot = async (page, name) => {
  if (!captures) return;
  mkdirSync(captures, { recursive: true });
  // Playwright 는 캡처할 때 페이지에 `<style>` 을 넣는다(에디터가 없는 페이지도 같다). 그 위반만 지운다.
  await clean(page);
  await page.screenshot({ path: join(captures, `${name}.png`) });
  await page.evaluate(() => window.violations.splice(0));
  page.errors.length = 0;
};
const near = (a, b, what) => {
  for (const k of Object.keys(b)) assert.ok(Math.abs(a[k] - b[k]) <= 2, `${what}: ${k} ${JSON.stringify(a)} ≠ ${JSON.stringify(b)}`);
};

let failed = 0;
let ran = 0;
async function check(name, text, body, options) {
  ran += 1;
  const page = await open(text, options);
  try {
    await body(page);
    // 어떤 조작을 해도 CSP 위반과 오류가 없고, 화면과 에디터의 글이 같다.
    if (options?.path !== "/no-nonce") {
      await clean(page);
      if (!options?.long) assert.equal(await page.evaluate(() => window.h.shown()), await page.evaluate(() => window.h.text()));
    }
    console.log(`ok   ${name}`);
  } catch (e) {
    failed += 1;
    console.log(`FAIL ${name}\n     ${e.message.replaceAll("\n", "\n     ")}`);
  } finally {
    await page.close();
  }
}

const styleOf = (page) =>
  page.evaluate(() => {
    const css = (s) => getComputedStyle(document.querySelector(s));
    const { borderLeftWidth } = css(".cm-cursor");
    return {
      scroller: css(".cm-scroller").display,
      layer: css(".cm-selectionLayer").position,
      wrap: css(".cm-content").whiteSpace,
      select: css(".cm-content").webkitUserSelect,
      font: css(".cm-scroller").fontFamily === css("body").fontFamily,
      caret: borderLeftWidth,
      blink: css(".cm-cursorLayer").animationName.startsWith("cm-blink"),
    };
  });

const THREE = "첫 줄은 리액트 훅으로 바꿔 주세요.\n둘째 줄 👩‍💻😀 이모지가 있어요.\n셋째 줄이에요.";

try {
  await check("대조군: nonce 가 없으면 CSP 가 에디터 모양을 막는다", "글", async (page) => {
    assert.ok((await page.evaluate(() => window.violations)).some((v) => v.startsWith("style-src")));
    assert.notEqual((await styleOf(page)).layer, "absolute");
  }, { path: "/no-nonce" });

  await check("nonce 로 에디터 모양이 적용된다", "글", async (page) => {
    assert.deepEqual(await styleOf(page), {
      scroller: "flex", layer: "absolute", wrap: "break-spaces", select: "text", font: true, caret: "1.5px", blink: true,
    });
  });

  await check("처음 글: 커서는 끝이고 입력·Enter·되돌리기·다시 하기가 듣는다", "가나", async (page) => {
    await page.keyboard.type("ab");
    await page.keyboard.press("Enter");
    await page.keyboard.type("c");
    assert.equal(await page.evaluate(() => window.h.text()), "가나ab\nc");
    const last = await page.evaluate(() => window.check.changes.at(-1));
    assert.deepEqual(last, { text: "가나ab\nc", selection: { from: 6, to: 6, head: 6 }, meta: { result: 0, ops: ["edit"] } });
    for (let i = 0; i < 4; i += 1) await page.keyboard.press("Meta+z");
    assert.equal(await page.evaluate(() => window.h.text()), "가나");
    assert.deepEqual((await page.evaluate(() => window.check.changes.at(-1))).meta, { result: 0, ops: [] });
    for (let i = 0; i < 4; i += 1) await page.keyboard.press("Meta+Shift+z");
    assert.equal(await page.evaluate(() => window.h.text()), "가나ab\nc");
  });

  await check("selectionRect: 한 줄 안의 한글과 이모지", THREE, async (page) => {
    const emoji = THREE.indexOf("👩‍💻");
    for (const [from, to] of [[5, 8], [emoji, emoji + 7], [emoji + 5, emoji + 7]]) {
      await page.evaluate(([a, b]) => window.h.select(a, b), [from, to]);
      near(await page.evaluate(() => window.h.rect()), await page.evaluate(() => window.h.measured()), `${from}~${to}`);
    }
    await page.evaluate(([a, b]) => window.h.select(a, b), [emoji, emoji + 7]);
    await shot(page, "1-emoji-selection");
  });

  await check("selectionRect: 여러 줄은 첫 줄 위부터 마지막 줄 아래까지", THREE, async (page) => {
    // 거꾸로 골라도 같다.
    await page.evaluate((end) => window.h.select(end, 5), THREE.indexOf("셋째") + 2);
    const [rect, measured] = await page.evaluate(() => [window.h.rect(), window.h.measured()]);
    near(rect, { top: measured.top, bottom: measured.bottom }, "세로");
    assert.ok(rect.left <= measured.left && rect.right >= measured.right && rect.left >= 0 && rect.right <= 560);
    await shot(page, "2-multi-line-selection");
  });

  await check("selectionRect: 세 번 눌러 고른 줄은 다음 줄을 넣지 않는다", THREE, async (page) => {
    await page.mouse.click(60, 22, { clickCount: 3 });
    await page.evaluate(() => window.h.settle());
    const [rect, range] = await page.evaluate(() => [window.h.rect(), window.check.selections.at(-1)]);
    assert.deepEqual(range, { from: 0, to: THREE.indexOf("\n") + 1 });
    near(rect, await page.evaluate(() => window.h.measured()), "줄");
  });

  const LONG = Array.from({ length: 200 }, (_, i) => `${i + 1}번째 줄이에요.`).join("\n");
  await check("selectionRect: 스크롤해서 보이지 않으면 null, 걸치면 보이는 만큼", LONG, async (page) => {
    const scroll = (top) => page.evaluate(async (y) => {
      window.h.view().scrollDOM.scrollTop = y;
      await window.h.settle();
      return window.h.rect();
    }, top);
    await page.evaluate(() => window.h.select(0, 5));
    assert.ok(await scroll(0));
    assert.equal(await scroll(3000), null);
    await page.evaluate((n) => window.h.select(0, n), LONG.length);
    const all = await scroll(1500);
    const box = await page.evaluate(() => window.h.view().scrollDOM.getBoundingClientRect().toJSON());
    near(all, { top: box.top, bottom: box.bottom }, "전체 선택");
    // 화면 아래쪽의 선택도 위로 스크롤하면 사라진다.
    await page.evaluate((n) => window.h.select(n - 4, n), LONG.length);
    assert.equal(await scroll(0), null);
  }, { long: true });

  await check("포커스를 잃어도 선택이 보인다", THREE, async (page) => {
    await page.evaluate(() => window.h.select(5, 12));
    const drawn = () => page.evaluate(() => {
      const marks = [...document.querySelectorAll(".cm-selectionBackground")];
      return { n: marks.length, width: marks[0]?.getBoundingClientRect().width, color: marks[0] && getComputedStyle(marks[0]).backgroundColor };
    });
    const focused = await drawn();
    await page.click("footer button");
    await page.evaluate(() => window.h.settle());
    assert.equal(await page.evaluate(() => window.h.view().hasFocus), false);
    const blurred = await drawn();
    assert.equal(blurred.n, 1);
    assert.equal(blurred.width, focused.width);
    assert.ok(blurred.width > 20);
    assert.equal(focused.color, "rgb(181, 219, 229)");
    assert.equal(blurred.color, "rgb(211, 221, 225)");
    await shot(page, "3-selection-without-focus");
  });

  await check("onSelectionDone: 드래그하는 동안에는 범위를 알리지 않는다", THREE, async (page) => {
    const told = () => page.evaluate(() => window.check.selections.splice(0));
    await page.mouse.move(20, 22);
    await page.mouse.down();
    await page.mouse.move(80, 22, { steps: 5 });
    await page.mouse.move(120, 45, { steps: 5 });
    assert.ok(await page.evaluate(() => !window.h.view().state.selection.main.empty));
    assert.deepEqual(await told(), []);
    await page.mouse.up();
    await page.evaluate(() => window.h.settle());
    const done = await told();
    assert.equal(done.length, 1);
    assert.deepEqual(done[0], await page.evaluate(() => {
      const { from, to } = window.h.view().state.selection.main;
      return { from, to };
    }));

    // 다시 드래그를 시작하면 앞 범위는 곧바로 풀린다.
    await page.mouse.move(20, 70);
    await page.mouse.down();
    await page.mouse.move(60, 70, { steps: 5 });
    assert.deepEqual(await told(), [null]);
    await page.mouse.up();
    await page.evaluate(() => window.h.settle());
    assert.equal((await told()).length, 1);

    // 키보드 선택은 바로 알리고, 글자를 치면 풀린다.
    await page.keyboard.press("Shift+ArrowLeft");
    assert.equal((await told()).length, 1);
    await page.keyboard.type("x");
    assert.deepEqual(await told(), [null]);
    await page.keyboard.type("y");
    assert.deepEqual(await told(), []);
  });

  await check("음성 수정 결과: 표시하고 ⌘Z 한 번에 돌아간다", THREE, async (page) => {
    await page.evaluate(() => {
      const view = window.h.view();
      view.dispatch(window.check.applyResult(view.state, { from: 0, to: 3, insert: "바뀐 줄 😀" }, "edit_selection", 0));
      return window.h.settle();
    });
    assert.equal(await page.evaluate(() => document.querySelector(".text-editor-changed").textContent), "바뀐 줄 😀");
    await shot(page, "4-changed-part");
    await page.keyboard.press("Meta+z");
    assert.equal(await page.evaluate(() => window.h.text()), THREE);
    assert.equal(await page.evaluate(() => document.querySelector(".text-editor-changed")), null);
  });

  await check("잠금: 키 입력·지우기·Enter·되돌리기·붙여넣기를 받지 않고 선택은 남는다", THREE, async (page) => {
    await page.keyboard.type("!");
    const before = await page.evaluate(() => window.h.text());
    await page.evaluate(async () => {
      await window.h.select(2, 6);
      window.h.lock(true);
    });
    for (const key of ["x", "Enter", "Backspace", "Delete", "Meta+z", "Meta+x", "Control+k"]) await page.keyboard.press(key);
    await page.evaluate(() => {
      const data = new DataTransfer();
      data.setData("text/plain", "붙임");
      window.h.view().contentDOM.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
      return window.h.settle();
    });
    assert.equal(await page.evaluate(() => window.h.text()), before);
    const state = await page.evaluate(() => {
      const { from, to } = window.h.view().state.selection.main;
      const { contentDOM } = window.h.view();
      return [from, to, contentDOM.getAttribute("aria-readonly"), contentDOM.getAttribute("aria-description")];
    });
    assert.deepEqual(state, [2, 6, "true", "음성 수정이 끝날 때까지 고칠 수 없어요"]);
    assert.equal(await page.locator(".cm-selectionBackground").count(), 1);
    await page.evaluate(() => window.h.lock(false));
    await page.keyboard.type("z");
    assert.equal(await page.evaluate(() => window.h.text()), `${before.slice(0, 2)}z${before.slice(6)}`);
  });

  for (const [where, text] of [["글 뒤", "가나"], ["빈 글", ""], ["둘째 줄", "가나\n다"]]) {
    await check(`조합 중 잠금(${where}): 글자가 빠지거나 겹치지 않고, 끝난 뒤 잠긴다`, text, async (page) => {
      const result = await page.evaluate(async () => {
        const { h } = window;
        h.start();
        await h.update("ㅎ");
        await h.update("하");
        h.lock(true);
        const during = h.view().state.readOnly;
        await h.settle();
        await h.update("한");
        // 이어 치면 앞 글자가 끝나자마자 다음 글자의 조합이 시작된다.
        h.end("한");
        h.start();
        await h.update("ㄱ");
        await h.settle();
        const between = h.view().state.readOnly;
        await h.update("글");
        h.end("글");
        await h.settle();
        return { during, between, after: h.view().state.readOnly, text: h.text(), shown: h.shown() };
      });
      assert.deepEqual(result, { during: false, between: false, after: true, text: `${text}한글`, shown: `${text}한글` });
      await page.keyboard.type("x");
      assert.equal(await page.evaluate(() => window.h.text()), `${text}한글`);
      // 잠긴 뒤 온 결과는 한 번에 들어가고 한 번에 돌아간다.
      await page.evaluate(() => {
        const view = window.h.view();
        view.dispatch(window.check.applyResult(view.state, { from: 0, to: view.state.doc.length, insert: "새 글" }, "edit_all", 0));
        window.h.lock(false);
      });
      assert.equal(await page.evaluate(() => window.h.text()), "새 글");
      await page.keyboard.press("Meta+z");
      assert.equal(await page.evaluate(() => window.h.text()), `${text}한글`);
    });
  }

  await check("조합이 끝난 바로 그 차례의 잠금: 마지막 글자가 남는다", "가나", async (page) => {
    const result = await page.evaluate(async () => {
      const { h } = window;
      h.start();
      await h.update("하");
      await h.update("한");
      h.end("한");
      h.lock(true);
      const at = h.view().state.readOnly;
      await h.settle();
      return [at, h.view().state.readOnly, h.text()];
    });
    assert.deepEqual(result, [true, true, "가나한"]);
  });

  await check("잠긴 뒤 시작한 조합은 들어가지 않고 화면도 그대로다", "가나", async (page) => {
    const result = await page.evaluate(async () => {
      const { h } = window;
      h.lock(true);
      h.start();
      await h.update("하");
      await h.settle();
      h.end("하");
      await h.settle();
      return [h.view().state.readOnly, h.text(), h.shown()];
    });
    assert.deepEqual(result, [true, "가나", "가나"]);
  });

  await check("조합 끝 이벤트 없이 포커스를 잃어도 잠긴다", "가나", async (page) => {
    await page.evaluate(async () => {
      window.h.start();
      await window.h.update("하");
      window.h.lock(true);
    });
    await page.click("footer button");
    await page.evaluate(() => window.h.settle());
    assert.deepEqual(await page.evaluate(() => [window.h.view().state.readOnly, window.h.text()]), [true, "가나하"]);
  });

  await check("어두운 모양", THREE, async (page) => {
    await page.evaluate(() => {
      const view = window.h.view();
      view.dispatch(window.check.applyResult(view.state, { from: 0, to: 3, insert: "바뀐 줄" }, "respeak", 0));
      return window.h.select(2, 24);
    });
    assert.equal(await page.evaluate(() => getComputedStyle(document.querySelector(".cm-selectionBackground")).backgroundColor), "rgb(31, 85, 99)");
    await shot(page, "5-dark");
  }, { dark: true });
} finally {
  await browser.close();
  await new Promise((done) => server.close(done));
  rmSync(dist, { recursive: true, force: true });
}
console.log(`${ran - failed}/${ran} 통과. 서버와 브라우저를 껐다.`);
process.exitCode = failed ? 1 : 0;
