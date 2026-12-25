// 미리보기 에디터(src/preview/editor)와 패널 전체(src/preview, 가짜 명령)를 앱과 같은 엔진(WebKit)과 같은 CSP 에서 확인한다. 화면 없이 돈다.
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
  // 앱이 가로채는 누름([`swallow`]). 패널은 `window` 에서 듣는다. 패널보다 먼저 달아야 감출 수 있다.
  window.swallowed = [];
  addEventListener("keydown", (e) => window.swallowed.includes(e.code) && e.stopImmediatePropagation(), true);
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

async function open(text, { path = "/", dark = false, panel = null, lang = "ko" } = {}) {
  const page = await browser.newPage({
    viewport: { width: 560, height: 360 },
    deviceScaleFactor: 2,
    colorScheme: dark ? "dark" : "light",
  });
  page.errors = [];
  page.on("pageerror", (e) => page.errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && page.errors.push(m.text()));
  await page.addInitScript(helpers);
  const query = new URLSearchParams({ text, ...(panel && { panel: "", lang, view: JSON.stringify(panel) }) });
  await page.goto(`${origin}${path}?${query}`);
  await page.waitForSelector(".cm-content");
  await page.evaluate(async () => {
    window.h.view().focus();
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

  await check("처음 글: 커서는 끝이고 입력·Enter·실행 취소·다시 실행이 듣는다", "가나", async (page) => {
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

  await check("잠금: 키 입력·지우기·Enter·실행 취소·붙여넣기를 받지 않고 선택은 남는다", THREE, async (page) => {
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
    assert.deepEqual(state, [2, 6, "true", "음성 수정이 끝날 때까지 수정할 수 없습니다"]);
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
  // --- 패널 전체 ---

  const calls = (page, ...names) =>
    page.evaluate((list) => window.fake.calls.filter((c) => list.includes(c.cmd)), names);
  const lastSync = (page) => page.evaluate(() => window.fake.syncs.at(-1));
  const set = (page, patch) =>
    page.evaluate(async (p) => {
      await window.fake.set(p);
      await window.h.settle();
    }, patch);
  const finish = (page, outcome, patch) =>
    page.evaluate(async ([o, p]) => {
      await window.fake.finish(o, p);
      await window.h.settle();
    }, [outcome, patch]);
  const focused = (page) => page.evaluate(() => window.h.view().hasFocus);
  const box = (page, selector) => page.evaluate((s) => document.querySelector(s)?.getBoundingClientRect().toJSON() ?? null, selector);
  /** 넘치거나 잘린 줄이 없고, 패널이 창을 꼭 채운다. */
  const fits = async (page) => {
    const { x, y, width, height } = await box(page, ".preview");
    assert.deepEqual([x, y, width, height], [0, 0, 560, 360]);
    const over = await page.evaluate(() =>
      [".preview-head", ".preview-keys", ".preview-voice", ".preview-actions", ".preview-failed", ".preview-bar"].filter((s) => {
        const el = document.querySelector(s);
        return el && el.scrollWidth > el.clientWidth;
      }));
    assert.deepEqual(over, []);
    const keys = await box(page, ".preview-keys");
    assert.ok(keys.bottom <= 360 && (await box(page, ".text-editor")).height >= 60);
  };
  const recording = (purpose) => ({
    busy: { kind: "voice", purpose, stage: { kind: "recording", started_at_ms: Date.now() - 4200, finish_key: "enter", held: false } },
  });
  const stage = (purpose, kind) => ({ busy: { kind: "voice", purpose, stage: { kind, loading_model: false } } });
  const levels = (page) =>
    page.evaluate(async () => {
      await window.fake.emit("audio-levels", [0.1, 0.3, 0.5, 0.2, 0.6, 0.4, 0.2, 0.1, 0.3, 0.5, 0.3, 0.2, 0.1, 0.05]);
      // 막대 높이가 움직여 간다.
      await new Promise((done) => setTimeout(done, 120));
    });
  /** 뜬 것이 선택한 글의 가로 가운데에 있거나, 패널 끝에 걸려 그쪽으로 붙었다. 글이 두 줄에 걸치면 글 칸의 가운데다. */
  const besideSelection = async (page, what = ".preview-voice") => {
    assert.equal(await page.locator(".preview .floating").count(), 1, "글 옆에는 하나만 뜬다");
    const bar = await box(page, `${what}.floating`);
    const [sel, lines] = [await page.evaluate(() => window.h.measured()), await box(page, ".text-editor")];
    assert.ok(bar.top >= sel.bottom || bar.bottom <= sel.top, "선택을 덮지 않는다");
    assert.ok(bar.left >= 8 && bar.right <= 552 && bar.top >= lines.top && bar.bottom <= lines.bottom);
    const oneLine = sel.bottom - sel.top < 30;
    const [left, right] = oneLine ? [sel.left, sel.right] : [lines.left, lines.right];
    const wanted = Math.max(8, Math.min((left + right) / 2 - bar.width / 2, 552 - bar.width));
    assert.ok(Math.abs(bar.left - wanted) <= 6, `가로 자리 ${bar.left} ≠ ${wanted}`);
  };
  const pick = (page, word) =>
    page.evaluate((w) => {
      const from = window.h.text().indexOf(w);
      return window.h.select(from, from + w.length);
    }, word);
  const NOTE = "내일 오후 회의 전에 자료를 정리해서 공유해 주세요.\n로그인 화면은 리액트 훅으로 바꾸고, 테스트 코드도 추가해 주세요.";

  await check("패널: 창을 꼭 채우고, 열면 에디터가 키를 받고 커서는 끝이다", NOTE, async (page) => {
    await fits(page);
    assert.equal(await focused(page), true);
    await shot(page, "10-panel");
    await page.keyboard.type("x");
    await page.keyboard.press("Enter");
    await page.evaluate(() => window.h.settle());
    const sync = await lastSync(page);
    assert.equal(sync.text, `${NOTE}x\n`);
    assert.deepEqual([sync.ops, sync.locked], [["edit"], false]);
    assert.deepEqual(await calls(page, "preview_submit", "preview_cancel"), []);
  }, { panel: {} });

  await check("패널: 빠르게 치고 바로 ⌘Enter, ⌘⇧Enter 는 전송까지", "가나", async (page) => {
    await page.keyboard.type("abc");
    await page.keyboard.press("Meta+Enter");
    await page.keyboard.press("Meta+Enter");
    await page.evaluate(() => window.h.settle());
    const sent = await calls(page, "preview_submit");
    assert.equal(sent.length, 1);
    assert.deepEqual([sent[0].args.sync.text, sent[0].args.enter, sent[0].args.target], ["가나abc", false, null]);
    const syncs = await page.evaluate(() => window.fake.syncs);
    assert.ok(syncs.every((s) => s.revision !== sent[0].args.sync.revision));
    // 답을 받은 뒤 닫히기 전에 친 글자는 들어가지 않는다.
    await page.keyboard.type("z");
    assert.equal(await page.evaluate(() => window.h.text()), "가나abc");
  }, { panel: {} });

  await check("패널: 조합 중의 ⌘⇧Enter 는 마지막 글자까지 싣는다", "가나", async (page) => {
    await page.evaluate(async () => {
      window.h.start();
      await window.h.update("하");
    });
    await page.keyboard.press("Meta+Shift+Enter");
    assert.deepEqual(await calls(page, "preview_submit"), []);
    await page.evaluate(async () => {
      await window.h.update("한");
      window.h.end("한");
      await window.h.settle();
    });
    const sent = await calls(page, "preview_submit");
    assert.deepEqual([sent.length, sent[0].args.sync.text, sent[0].args.enter], [1, "가나한", true]);
  }, { panel: {} });

  await check("패널: 녹음을 시작해도 조합이 끝나지 않으면 스스로 끝내고 잠근 글을 보낸다", "가나", async (page) => {
    await page.evaluate(async () => {
      window.h.start();
      await window.h.update("하");
    });
    await set(page, recording("append"));
    assert.equal(await page.evaluate(() => window.h.view().state.readOnly), false);
    await page.waitForFunction(() => window.fake.syncs.at(-1)?.locked === true, null, { timeout: 2000 });
    assert.equal((await lastSync(page)).text, "가나하");
    await page.evaluate(() => window.h.settle());
    assert.equal(await focused(page), true);
    await finish(page, { from: 3, to: 3, insert: " 추가" });
    assert.equal(await page.evaluate(() => window.h.text()), "가나하 추가");
    // 갇힌 조합이 뒤의 Esc 를 삼키지 않는다.
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => window.fake.calls.some((c) => c.cmd === "preview_cancel"), null, { timeout: 2000 });
  }, { panel: {} });

  await check("패널: 커서 위치에 추가는 아래쪽 줄에, 다시 녹음은 선택 옆에 상태를 보인다", NOTE, async (page) => {
    await set(page, recording("append"));
    await levels(page);
    await fits(page);
    assert.equal(await page.locator(".preview-voice.floating").count(), 0);
    await shot(page, "11-recording-append");
    await page.click(".preview-voice button");
    assert.equal((await calls(page, "preview_voice_stop")).length, 1);
    assert.equal(await focused(page), true);
    await set(page, stage("append", "cleaning"));
    await fits(page);
    await shot(page, "12-cleaning-append");
    await finish(page, { from: 0, to: 0, insert: "그리고 " });

    await pick(page, "테스트 코드");
    await set(page, recording("respeak"));
    await levels(page);
    await besideSelection(page);
    assert.equal(await page.locator(".cm-selectionBackground").count() > 0, true);
    await shot(page, "13-recording-respeak");
    await set(page, stage("respeak", "transcribing"));
    await besideSelection(page);
    await shot(page, "14-transcribing-respeak");
  }, { panel: {} });

  await check("패널: 스크롤해서 선택이 사라지면 상태는 아래쪽에 남는다", LONG, async (page) => {
    await page.evaluate(() => window.h.select(0, 5));
    await set(page, recording("respeak"));
    assert.equal(await page.locator(".preview-voice.floating").count(), 1);
    await page.evaluate(async () => {
      window.h.view().scrollDOM.scrollTop = 3000;
      await window.h.settle();
    });
    assert.equal(await page.locator(".preview-voice").count(), 1);
    assert.equal(await page.locator(".preview-voice.floating").count(), 0);
    await fits(page);
    await shot(page, "15-long-text");
    // 다시 보이면 선택 옆으로 돌아온다.
    await page.evaluate(async () => {
      window.h.view().scrollDOM.scrollTop = 0;
      await window.h.settle();
    });
    await besideSelection(page);
  }, { panel: {}, long: true });

  await check("패널: Esc 는 한 번에 하나씩 닫는다", NOTE, async (page) => {
    const esc = async () => {
      await page.keyboard.press("Escape");
      await page.waitForTimeout(160);
    };
    const cancels = async () => (await calls(page, "preview_cancel")).length;
    const stops = async () => (await calls(page, "preview_stop")).length;
    await set(page, stage("append", "transcribing"));
    await esc();
    assert.deepEqual([await stops(), await cancels()], [1, 0], "작업을 멈춘다");
    await set(page, { busy: null });
    await page.click(".preview-help-toggle");
    assert.equal(await focused(page), true);
    await shot(page, "16-all-keys");
    await esc();
    assert.equal(await page.locator(".preview-help").count(), 0);
    assert.deepEqual([await stops(), await cancels()], [1, 0], "겹침만 닫는다");

    await page.evaluate(() => (window.fake.submit = { kind: "ask_target", original_app: "com.tinyspeck.slackmacgap", current_app: "com.apple.Safari" }));
    await page.keyboard.press("Meta+Enter");
    await page.waitForSelector(".preview-ask");
    await fits(page);
    await shot(page, "17-ask-target");
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("Enter");
    await page.evaluate(() => window.h.settle());
    assert.deepEqual((await calls(page, "preview_submit")).map((c) => c.args.target), [null, "current"]);
    await page.keyboard.press("Escape");
    await page.evaluate(() => window.h.settle());
    assert.equal(await page.locator(".preview-ask").count(), 0);
    assert.deepEqual([await stops(), await cancels()], [1, 0], "묻는 안내만 닫는다");
    assert.equal(await focused(page), true);
    await page.keyboard.type("!");
    assert.equal(await page.evaluate(() => window.h.text()), `${NOTE}!`);
    await esc();
    assert.deepEqual([await stops(), await cancels()], [1, 1], "패널을 취소한다");
  }, { panel: {} });

  // Playwright 는 떼지 않고 다시 누른 키를 되풀이(`repeat`)로 보낸다.
  const hold = async (page, name, times = 3) => {
    for (let i = 0; i < times; i += 1) {
      await page.keyboard.down(name);
      await page.waitForTimeout(160);
    }
  };

  await check("패널: 누르고 있는 Esc 는 한 단계만 닫는다", NOTE, async (page) => {
    await set(page, stage("append", "cleaning"));
    await page.keyboard.down("Escape");
    await page.waitForFunction(() => window.fake.calls.some((c) => c.cmd === "preview_stop"), null, { timeout: 2000 });
    await set(page, { busy: null });
    await hold(page, "Escape");
    assert.equal((await calls(page, "preview_stop")).length, 1);
    assert.deepEqual(await calls(page, "preview_cancel"), []);
    // 떼었다 다시 누르면 다음 단계다.
    await page.keyboard.up("Escape");
    await hold(page, "Escape", 1);
    assert.equal((await calls(page, "preview_cancel")).length, 1);
  }, { panel: {} });

  await check("패널: 누르고 있는 번호 키와 ⌘Enter 는 한 번만 하고, 편집 키는 되풀이된다", NOTE, async (page) => {
    await page.keyboard.down("Meta");
    await page.keyboard.down("2");
    await page.waitForSelector(".preview-busy");
    await set(page, { busy: null });
    await hold(page, "2");
    await page.keyboard.up("2");
    assert.equal((await calls(page, "preview_reclean")).length, 1);
    // 누르는 사이 안내가 떠도 저절로 고르지 않는다. `⌘` 만 먼저 떼도 같다.
    await page.evaluate(() => (window.fake.submit = { kind: "ask_target", original_app: "com.tinyspeck.slackmacgap", current_app: "com.apple.Safari" }));
    await page.keyboard.down("Enter");
    await page.waitForSelector(".preview-ask");
    await hold(page, "Enter", 2);
    await page.keyboard.up("Meta");
    await hold(page, "Enter", 2);
    await page.keyboard.up("Enter");
    assert.equal((await calls(page, "preview_submit")).length, 1);
    await page.keyboard.press("Escape");
    await page.waitForSelector(".preview-ask", { state: "detached" });
    await hold(page, "Backspace");
    await page.keyboard.up("Backspace");
    assert.equal(await page.evaluate(() => window.h.text()), NOTE.slice(0, -3));
  }, { panel: {} });

  await check("패널: 작업을 멈추려던 Esc 가 그사이 끝난 작업 대신 패널을 닫지 않는다", NOTE, async (page) => {
    await set(page, stage("append", "cleaning"));
    await page.keyboard.press("Escape");
    await finish(page, { from: 0, to: 0, insert: "앞 " });
    await page.waitForTimeout(160);
    assert.deepEqual(await calls(page, "preview_stop", "preview_cancel"), []);
  }, { panel: {} });

  await check("패널: 다시 정리 전에 잠긴 글을 보내고, 되돌리면 앞 결과로 돌아간다", NOTE, async (page) => {
    await page.keyboard.type("!");
    await page.keyboard.press("Meta+2");
    await page.waitForSelector(".preview-busy");
    const order = (await calls(page, "preview_sync", "preview_reclean")).map((c) => (c.cmd === "preview_sync" ? c.args.sync.locked : "reclean"));
    assert.ok(order.indexOf("reclean") > order.indexOf(true) && order.includes(true), JSON.stringify(order));
    assert.deepEqual((await calls(page, "preview_reclean"))[0].args, { number: 2 });
    await page.keyboard.type("x");
    await fits(page);
    await shot(page, "18-recleaning");
    await finish(page, { kind: "reclean", from: 0, to: NOTE.length + 1, insert: "새로 정리한 글", result: 1 }, {
      result: 1,
      note: { kind: "discarded_edits", count: 1 },
    });
    assert.equal(await page.evaluate(() => window.h.text()), "새로 정리한 글");
    assert.deepEqual((({ result, ops }) => ({ result, ops }))(await lastSync(page)), { result: 1, ops: [] });
    await page.keyboard.press("Meta+z");
    await page.evaluate(() => window.h.settle());
    assert.equal(await page.evaluate(() => window.h.text()), `${NOTE}!`);
    assert.deepEqual((({ result, ops }) => ({ result, ops }))(await lastSync(page)), { result: 0, ops: ["edit"] });
  }, { panel: {} });

  await check("패널: 단추와 빈 곳을 눌러도 에디터가 키를 받는다", NOTE, async (page) => {
    for (const at of [".preview-info", ".preview-summary", ".preview-help-toggle", ".preview-help", ".preview-head-text"]) {
      await page.click(at);
      assert.equal(await focused(page), true, at);
    }
    await page.click(".preview-help-toggle");
    await shot(page, "19-info");
  }, { panel: {} });

  await check("패널: 실패 알림과 뒤에서 끝난 받아쓰기의 알림이 안에 보인다", NOTE, async (page) => {
    await set(page, {
      note: { kind: "notice", notice: { kind: "not_ready", reason: { kind: "no_microphone" } } },
      behind: [{ kind: "transcription_failed" }, { kind: "nothing_heard" }],
      waiting: 2,
    });
    await fits(page);
    assert.equal(await page.locator(".preview-note").count(), 4);
    await shot(page, "20-failure-notices");
    await set(page, { note: null, behind: [], waiting: 0 });
    await set(page, stage("append", "cleaning"));
    await finish(page, { from: 0, to: 0, insert: "들은 그대로 ", raw: true });
    assert.match(await page.locator(".preview-notes").innerText(), /받아쓴 그대로/);
    await page.keyboard.type("a");
    await page.evaluate(() => window.h.settle());
    assert.equal(await page.locator(".preview-notes").innerText(), "");
  }, { panel: {} });

  const command = { selected_text: "로그인 화면을 리액트 훅으로 바꾸고\n테스트도 넣어 줘", replaceable: true };
  await check("패널: 명령 방식은 원래 선택과 에디터를 나란히 두고, 다시 정리가 없다", NOTE, async (page) => {
    await fits(page);
    assert.equal(await page.locator(".preview-profile").count(), 0);
    const [left, right] = [await box(page, ".preview-compare-original"), await box(page, ".text-editor")];
    assert.ok(right.left >= left.right - 1 && right.width > 250);
    await shot(page, "21-command");
    await page.keyboard.press("Meta+1");
    await page.keyboard.type("!");
    await pick(page, "테스트 코드");
    await set(page, recording("respeak"));
    await levels(page);
    await fits(page);
    await besideSelection(page);
    await shot(page, "22-command-recording");
    assert.deepEqual(await calls(page, "preview_reclean"), []);
  }, { panel: { command, profiles: [] } });

  await check("패널: 바꿀 수 없는 곳의 명령 방식은 클립보드에 남긴다고 말한다", NOTE, async (page) => {
    await fits(page);
    assert.match(await page.locator(".preview-keys").innerText(), /클립보드에 남기기/);
    await shot(page, "23-command-clipboard");
  }, { panel: { command: { ...command, replaceable: false }, profiles: [] } });

  await check("패널: 닫히면 사라지고, 다음 발화는 새 에디터로 열린다", NOTE, async (page) => {
    await page.keyboard.type("앞 글에 친 것");
    await page.evaluate(async () => {
      await window.fake.emit("preview-panel-state", { state: "closed" });
      await window.h.settle();
    });
    assert.equal(await page.locator(".preview").count(), 0);
    await page.evaluate(async () => {
      Object.assign(window.fake.view, { utterance_id: "b", text: "다음 글", revision: 0 });
      await window.fake.emit("preview-panel-state", { state: "open", utterance_id: "b" });
      await window.h.settle();
    });
    assert.equal(await page.evaluate(() => window.h.text()), "다음 글");
    assert.equal(await focused(page), true);
    await page.keyboard.press("Meta+z");
    assert.equal(await page.evaluate(() => window.h.text()), "다음 글");
    await page.keyboard.type("!");
    await page.evaluate(() => window.h.settle());
    const sync = await lastSync(page);
    assert.deepEqual([sync.utterance_id, sync.text], ["b", "다음 글!"]);
  }, { panel: {} });

  const barShown = (page) =>
    page.evaluate(() => {
      const bar = document.querySelector(".preview-bar");
      return bar !== null && getComputedStyle(bar).visibility === "visible";
    });
  const escape = async (page) => {
    await page.keyboard.press("Escape");
    await page.waitForTimeout(160);
  };
  const failure = (over = {}) => ({
    note: {
      kind: "voice_failed", turn: 1, purpose: "edit_selection", reason: "timeout", heard: "이 부분 영어 단어로 바꿔 줘",
      purposes: ["edit_all", "edit_selection", "respeak"], ...over,
    },
    busy: null,
  });

  await check("선택 단추: 마우스를 떼거나 키보드로 고르면 뜨고, 드래그 중과 글자를 친 뒤에는 없다", NOTE, async (page) => {
    await page.mouse.move(60, 62);
    await page.mouse.down();
    await page.mouse.move(130, 62, { steps: 6 });
    await page.evaluate(() => window.h.settle());
    assert.ok(await page.evaluate(() => !window.h.view().state.selection.main.empty));
    assert.equal(await barShown(page), false, "드래그 중");
    await page.mouse.up();
    await page.evaluate(() => window.h.settle());
    assert.equal(await barShown(page), true);
    await besideSelection(page, ".preview-bar");
    await fits(page);
    await shot(page, "27-selection-bar");
    // 키는 에디터가 받는다: 떠 있어도 치면 고른 글이 바뀌고 단추가 사라진다.
    assert.equal(await focused(page), true);
    await page.keyboard.type("가");
    await page.evaluate(() => window.h.settle());
    assert.equal(await barShown(page), false);
    await page.keyboard.press("Shift+ArrowLeft");
    await page.evaluate(() => window.h.settle());
    assert.equal(await barShown(page), true, "키보드 선택");
    await besideSelection(page, ".preview-bar");
    await page.keyboard.press("ArrowRight");
    await page.evaluate(() => window.h.settle());
    assert.equal(await barShown(page), false, "선택을 풀면");
  }, { panel: {} });

  await check("선택 단추: 패널 끝과 맨 아래 줄, 여러 줄에서도 잘리지 않고, 스크롤하면 따라가거나 숨는다", LONG, async (page) => {
    const inside = async () => {
      const [bar, lines] = [await box(page, ".preview-bar"), await box(page, ".text-editor")];
      assert.ok(bar.left >= 8 && bar.right <= 552 && bar.top >= lines.top && bar.bottom <= lines.bottom, JSON.stringify(bar));
    };
    await page.evaluate(() => window.h.select(0, 1));
    await besideSelection(page, ".preview-bar");
    await shot(page, "28-small-selection");
    await page.evaluate((n) => window.h.select(n - 1, n), LONG.length);
    await inside();
    const sel = await page.evaluate(() => window.h.measured());
    assert.ok((await box(page, ".preview-bar")).bottom <= sel.top, "아래에 자리가 없으면 위");
    await page.evaluate((n) => window.h.select(0, n), LONG.length);
    await inside();
    const scroll = (top) => page.evaluate(async (y) => {
      window.h.view().scrollDOM.scrollTop = y;
      await window.h.settle();
    }, top);
    await scroll(0);
    await page.evaluate(() => window.h.select(0, 5));
    const before = await box(page, ".preview-bar");
    await scroll(3000);
    assert.equal(await barShown(page), false);
    // 보이지 않는 단추가 Esc 를 먹지 않는다.
    await escape(page);
    assert.equal((await calls(page, "preview_cancel")).length, 1);
    await scroll(0);
    assert.deepEqual(await box(page, ".preview-bar"), before);
  }, { panel: {}, long: true });

  await check("선택 단추: Esc 는 단추만 닫고 선택을 남긴다. 그다음이 패널이다", NOTE, async (page) => {
    await pick(page, "테스트 코드");
    await escape(page);
    assert.equal(await barShown(page), false);
    assert.equal(await page.evaluate(() => window.h.view().state.selection.main.empty), false);
    assert.deepEqual(await calls(page, "preview_cancel"), []);
    // 닫아도 단축키는 듣고, 녹음 중의 Esc 는 녹음만 멈춘다.
    await page.keyboard.press("Meta+j");
    await page.waitForSelector(".preview-voice.floating");
    await escape(page);
    assert.equal((await calls(page, "preview_stop")).length, 1);
    await set(page, { busy: null });
    assert.equal(await page.locator(".preview").count(), 1);
    assert.deepEqual(await calls(page, "preview_cancel"), []);
    await escape(page);
    assert.equal((await calls(page, "preview_cancel")).length, 1, "패널");
    // 다시 고르면 다시 뜬다.
    await pick(page, "리액트 훅");
    assert.equal(await barShown(page), true);
  }, { panel: {} });

  await check("말로 고치기: 단추와 키가 잠긴 글을 보낸 뒤 시작하고, 같은 키를 다시 누르면 끝난다", NOTE, async (page) => {
    await pick(page, "테스트 코드");
    await page.click(".preview-bar button:first-child");
    await page.waitForSelector(".preview-voice.floating");
    assert.equal(await focused(page), true);
    const from = NOTE.indexOf("테스트 코드");
    const order = await calls(page, "preview_sync", "preview_voice_start");
    const at = order.findIndex((c) => c.cmd === "preview_voice_start");
    assert.deepEqual(order[at].args, { purpose: "edit_selection" });
    const { text, locked, from: a, to: b } = order[at - 1].args.sync;
    assert.deepEqual([text, locked, a, b], [NOTE, true, from, from + 6]);
    await levels(page);
    await besideSelection(page);
    await fits(page);
    await shot(page, "29-recording-edit-selection");
    const { x, y } = await box(page, ".preview-actions");
    await page.keyboard.press("Meta+k");
    assert.deepEqual(await calls(page, "preview_voice_stop"), [], "다른 목적의 키");
    await page.keyboard.press("Meta+j");
    assert.equal((await calls(page, "preview_voice_stop")).length, 1);
    await finish(page, { kind: "edit_selection", from, to: from + 6, insert: "test code" });
    assert.equal(await page.evaluate(() => window.h.text()), NOTE.replace("테스트 코드", "test code"));
    assert.equal(await page.evaluate(() => window.h.view().state.readOnly), false);

    // 길게 눌러 되풀이된 키는 시작한 녹음을 끝내지 않는다.
    await page.keyboard.down("Meta");
    await page.keyboard.down("k");
    await page.waitForSelector(".preview-voice");
    await page.keyboard.down("k");
    await page.keyboard.up("k");
    await page.keyboard.up("Meta");
    assert.equal((await calls(page, "preview_voice_stop")).length, 1);
    assert.equal(await page.locator(".preview-voice.floating").count(), 0, "전체 내용 수정은 아래쪽이다");
    const bottom = await box(page, ".preview-voice");
    assert.deepEqual([bottom.x, bottom.y], [x, y], "줄이 바뀌어도 에디터가 움직이지 않는다");
    await levels(page);
    await fits(page);
    await shot(page, "30-recording-edit-all");
    assert.deepEqual((await calls(page, "preview_voice_start")).map((c) => c.args.purpose), ["edit_selection", "edit_all"]);
  }, { panel: {} });

  await check("말로 고치기: 조합 중의 ⌘K 는 조합이 끝나기를 기다리지 않고 시작하고 글자가 빠지지 않는다", "가나", async (page) => {
    await page.evaluate(async () => {
      window.h.start();
      await window.h.update("하");
    });
    await page.keyboard.press("Meta+k");
    await page.waitForFunction(() => window.fake.syncs.at(-1)?.locked === true, null, { timeout: 2000 });
    const order = await calls(page, "preview_sync", "preview_voice_start");
    const started = order.findIndex((c) => c.cmd === "preview_voice_start");
    assert.ok(started >= 0 && started < order.findIndex((c) => c.args.sync?.locked), "잠긴 글보다 먼저 시작한다");
    assert.equal((await lastSync(page)).text, "가나하");
    await page.evaluate(() => window.h.end("하"));
    await finish(page, { kind: "edit_all", from: 0, to: 3, insert: "새 글" });
    assert.equal(await page.evaluate(() => window.h.text()), "새 글");
    await page.keyboard.press("Meta+z");
    assert.equal(await page.evaluate(() => window.h.text()), "가나하");
  }, { panel: {} });

  // --- 수정 키만 쓴 녹음 단축키와 함께 누른 키 ---

  /** 앱이 가로채는 녹음 단축키의 누름은 웹뷰에 오지 않는다. 뒤이은 키에 수정 키가 실려 올 뿐이다. */
  const swallow = (page) => page.evaluate(() => (window.swallowed = ["MetaRight", "AltRight"]));
  const chorded = async (page, modifier, key, { after = 0, shift = false } = {}) => {
    await page.keyboard.down(modifier);
    await page.evaluate(async (ms) => {
      await window.fake.press(ms);
      await window.h.settle();
    }, after);
    assert.equal(await page.evaluate(() => window.h.view().state.readOnly), false, "누르고 있는 동안에는 잠그지 않는다");
    if (shift) await page.keyboard.down("Shift");
    await page.keyboard.press(key);
    if (shift) await page.keyboard.up("Shift");
    await page.keyboard.up(modifier);
  };
  const ACTIONS = ["preview_chord", "preview_submit", "preview_reclean", "preview_voice_start", "preview_voice_stop", "preview_stop", "preview_cancel"];
  const did = async (page) =>
    (await calls(page, ...ACTIONS)).map(({ cmd, args }) => [cmd, Object.fromEntries(Object.entries(args).filter(([name]) => name !== "sync"))]);
  const chordOn = (keys, intercepted = true) => ["preview_chord", { held: [{ keys, intercepted }] }];
  const CHORD = chordOn("right_cmd");

  for (const [name, key, shift, wanted] of [
    ["⌘Enter", "Enter", false, ["preview_submit", { enter: false, target: null }]],
    ["⌘⇧Enter", "Enter", true, ["preview_submit", { enter: true, target: null }]],
    ["⌘K", "k", false, ["preview_voice_start", { purpose: "edit_all" }]],
    ["⌘J", "j", false, ["preview_voice_start", { purpose: "edit_selection" }]],
    ["⌘R", "r", false, ["preview_voice_start", { purpose: "respeak" }]],
    ["⌘1", "1", false, ["preview_reclean", { number: 1 }]],
    ["⌘9", "9", false, ["preview_reclean", { number: 9 }]],
  ]) {
    await check(`녹음 단축키와 함께: 오른쪽 ${name} 은 녹음을 버리고 한 번 한다`, NOTE, async (page) => {
      await swallow(page);
      await pick(page, "테스트 코드");
      await chorded(page, "MetaRight", key, { after: 120, shift });
      assert.deepEqual(await did(page), [CHORD], "녹음을 버릴 때까지 기다린다");
      await page.waitForFunction((cmd) => window.fake.calls.some((c) => c.cmd === cmd), wanted[0], { timeout: 2000 });
      await page.evaluate(() => window.h.settle());
      assert.deepEqual(await did(page), [CHORD, wanted]);
      const order = await calls(page, "preview_sync", wanted[0]);
      const sync = order.at(-1).args.sync ?? order[order.findIndex((c) => c.cmd === wanted[0]) - 1].args.sync;
      const from = NOTE.indexOf("테스트 코드");
      assert.deepEqual([sync.text, sync.locked, sync.from, sync.to], [NOTE, true, from, from + 6]);
    }, { panel: {} });
  }

  await check("녹음 단축키와 함께: 에디터의 편집 키는 기다리지 않고 듣고, 잠긴 채 남지 않는다", "가나 다라", async (page) => {
    await swallow(page);
    const text = () => page.evaluate(() => window.h.text());
    const selection = () => page.evaluate(() => [window.h.view().state.selection.main.from, window.h.view().state.selection.main.to]);
    const edit = async (modifier, key, options) => {
      await chorded(page, modifier, key, { after: 80, ...options });
      const now = [await text(), await selection()];
      await page.waitForFunction(() => document.querySelector(".preview-voice") === null, null, { timeout: 2000 });
      assert.deepEqual([await text(), await selection()], now, "버린 뒤에도 그대로다");
      return now;
    };
    assert.deepEqual(await edit("AltRight", "Backspace"), ["가나 ", [3, 3]]);
    assert.deepEqual(await edit("MetaRight", "z"), ["가나 다라", [5, 5]]);
    assert.deepEqual(await edit("MetaRight", "z", { shift: true }), ["가나 ", [3, 3]]);
    assert.deepEqual(await edit("MetaRight", "z"), ["가나 다라", [5, 5]]);
    assert.deepEqual(await edit("AltRight", "ArrowLeft"), ["가나 다라", [3, 3]]);
    assert.deepEqual(await edit("MetaRight", "a"), ["가나 다라", [0, 5]]);
    for (const key of ["c", "v", "x"]) await chorded(page, "MetaRight", key);
    const chords = await did(page);
    const edits = ["right_alt", "right_cmd", "right_cmd", "right_cmd", "right_alt", "right_cmd", "right_cmd", "right_cmd", "right_cmd"];
    assert.deepEqual(chords, edits.map((keys) => chordOn(keys)));
    await page.evaluate(() => window.h.settle());
    await page.evaluate(() => window.h.select(0, window.h.text().length));
    await page.keyboard.type("첫 글자부터");
    assert.equal(await text(), "첫 글자부터");
    await page.evaluate(() => window.h.settle());
    assert.deepEqual([(await lastSync(page)).text, (await lastSync(page)).locked], ["첫 글자부터", false]);
  }, { panel: {} });

  for (const [name, key, cmd] of [["⌘Enter", "Enter", "preview_submit"], ["⌘K", "k", "preview_voice_start"]]) {
    await check(`녹음 단축키와 함께: 조합 중의 오른쪽 ${name} 도 마지막 글자가 빠지거나 겹치지 않는다`, "가나", async (page) => {
      await swallow(page);
      await page.evaluate(async () => {
        window.h.start();
        await window.h.update("하");
      });
      await chorded(page, "MetaRight", key, { after: 60 });
      await page.waitForFunction((c) => window.fake.calls.some((x) => x.cmd === c), cmd, { timeout: 2000 });
      await page.waitForFunction(() => window.h.view().state.readOnly, null, { timeout: 2000 });
      await page.evaluate(() => window.h.settle());
      assert.equal((await calls(page, cmd)).length, 1);
      const sync = cmd === "preview_submit" ? (await calls(page, cmd))[0].args.sync : await lastSync(page);
      assert.deepEqual([sync.text, sync.locked], ["가나하", true]);
    }, { panel: {} });
  }

  const readOnly = (page) => page.evaluate(() => window.h.view().state.readOnly);
  const unlocked = (page, timeout = 2000) => page.waitForFunction(() => !window.h.view().state.readOnly, null, { timeout });
  const commanded = (page, cmd) => page.waitForFunction((c) => window.fake.calls.some((x) => x.cmd === c), cmd, { timeout: 2000 });

  for (const [name, key, cmd] of [["⌘Enter", "Enter", "preview_submit"], ["⌘K", "k", "preview_voice_start"], ["⌘1", "1", "preview_reclean"]]) {
    await check(`녹음 단축키와 함께: 오른쪽 ${name} 도 왼쪽처럼 누른 순간부터 글을 더 받지 않는다`, "가나", async (page) => {
      await swallow(page);
      await chorded(page, "MetaRight", key, { after: 400 });
      assert.equal(await readOnly(page), true);
      await page.keyboard.type("xyz");
      assert.deepEqual(await did(page), [CHORD], "아직 답이 오지 않았다");
      await commanded(page, cmd);
      await page.evaluate(() => window.h.settle());
      const sync = cmd === "preview_submit" ? (await calls(page, cmd))[0].args.sync : await lastSync(page);
      assert.deepEqual([sync.text, sync.locked], ["가나", true]);
      // 버린 녹음이 잠긴 글을 가져갔다. 명령보다 먼저 다시 보내야 Rust 가 글을 기다리지 않는다.
      if (cmd !== "preview_submit") {
        const order = (await calls(page, "preview_sync", cmd)).map((c) => (c.args.sync?.locked ? "locked" : c.cmd));
        assert.ok(order.slice(0, order.indexOf(cmd)).filter((c) => c === "locked").length >= 2, String(order));
      }
    }, { panel: {} });
  }

  await check("녹음 단축키와 함께: 조작이 거절되면 잠금이 풀린다", "가나", async (page) => {
    await swallow(page);
    const type = async (letter) => {
      const before = await page.evaluate(() => window.h.text());
      await page.keyboard.type(letter);
      assert.equal(await page.evaluate(() => window.h.text()), before + letter);
    };
    // 그 누름이 녹음을 끝냈다.
    for (const [answer, patch] of [["ended", stage("append", "transcribing")], ["none", stage("append", "transcribing")], ["discarded", { busy: null }]]) {
      await page.evaluate(([a, p]) => {
        window.fake.chord = { answer: a, patch: p, after: 80 };
        window.fake.submit = null;
      }, [answer, patch]);
      await page.keyboard.press("MetaRight+Enter");
      assert.equal(await readOnly(page), true, answer);
      await page.waitForTimeout(160);
      if (patch.busy) {
        assert.equal(await readOnly(page), true, "작업이 돈다");
        await set(page, { busy: null });
      } else {
        // 입력 명령이 실패했다.
        assert.equal((await calls(page, "preview_submit")).length, 1);
      }
      await unlocked(page);
      await type("x");
    }
    assert.equal((await calls(page, "preview_submit")).length, 1);
    assert.equal((await lastSync(page)).locked, false);
  }, { panel: {} });

  await check("녹음 단축키와 함께: 답이 오지 않으면 잠금이 풀리고, 늦은 답은 조작하지 않는다", "가나", async (page) => {
    await swallow(page);
    await page.evaluate(() => (window.fake.chord = { answer: "discarded", patch: {}, after: 4600 }));
    await page.keyboard.press("MetaRight+Enter");
    assert.equal(await readOnly(page), true);
    await unlocked(page, 4500);
    await page.keyboard.type("x");
    await page.waitForTimeout(900);
    assert.deepEqual(await did(page), [CHORD]);
    assert.equal(await page.evaluate(() => window.h.text()), "가나x");
    await page.keyboard.press("MetaRight+Enter");
    await commanded(page, "preview_submit");
    assert.equal((await calls(page, "preview_submit"))[0].args.sync.text, "가나x");
  }, { panel: {} });

  await check("녹음 단축키와 함께: 조합 중에 눌러 잠긴 글은 답이 늦거나 거절돼도 빠지거나 겹치지 않는다", "가나", async (page) => {
    await swallow(page);
    const compose = (syllable) => page.evaluate(async (s) => {
      window.h.start();
      await window.h.update(s);
    }, syllable);
    await compose("하");
    await page.evaluate((patch) => (window.fake.chord = { answer: "none", patch, after: 60 }), stage("append", "transcribing"));
    await page.keyboard.press("MetaRight+Enter");
    await page.waitForFunction(() => window.h.view().state.readOnly, null, { timeout: 2000 });
    await set(page, { busy: null });
    await unlocked(page);
    assert.equal(await page.evaluate(() => window.h.text()), "가나하");
    assert.deepEqual(await calls(page, "preview_submit"), []);
    // 잠기기 전에 거절되면 조합은 이어진다.
    await compose("다");
    await page.evaluate(() => (window.fake.chord = { answer: "ended", patch: {}, after: 60 }));
    await page.keyboard.press("MetaRight+Enter");
    await page.waitForTimeout(700);
    await page.evaluate(async () => {
      await window.h.update("단");
      window.h.end("단");
      await window.h.settle();
    });
    assert.equal(await page.evaluate(() => window.h.text()), "가나하단");
    // 답이 잠긴 뒤에 온다.
    await compose("라");
    await chorded(page, "MetaRight", "Enter", { after: 800 });
    await commanded(page, "preview_submit");
    assert.equal((await calls(page, "preview_submit"))[0].args.sync.text, "가나하단라");
  }, { panel: {} });

  await check("녹음 단축키와 함께: 편집 키의 조합은 답을 기다리는 동안에도 잠그지 않는다", "가나 다라", async (page) => {
    await swallow(page);
    await chorded(page, "AltRight", "Backspace", { after: 400 });
    assert.equal(await readOnly(page), false);
    await page.keyboard.type("마");
    assert.equal(await page.evaluate(() => window.h.text()), "가나 마");
  }, { panel: {} });

  await check("녹음 단축키와 함께: 말한 직후 Shift 를 먼저 누른 ⌘⇧Enter 는 작업을 기다린다", NOTE, async (page) => {
    // 단축키로 듣지 않은 `⌘` 은 웹뷰에 온다. 누름을 감추지 않는다.
    await set(page, recording("append"));
    await page.keyboard.down("Shift");
    await page.keyboard.down("MetaRight");
    await page.evaluate((patch) => (window.fake.chord = { answer: "none", patch, after: 30 }), stage("append", "transcribing"));
    await page.keyboard.press("Enter");
    await page.keyboard.up("MetaRight");
    await page.keyboard.up("Shift");
    await page.waitForTimeout(160);
    assert.deepEqual(await did(page), [chordOn("right_cmd", false)]);
    assert.equal(await readOnly(page), true);
    await finish(page, { from: 0, to: 0, insert: "" });
    assert.equal(await readOnly(page), false);
  }, { panel: {} });

  await check("녹음 단축키와 함께: 누를 때 돌던 작업이 답보다 먼저 끝나도 고치기 전 글이나 보지 못한 글을 넣지 않는다", NOTE, async (page) => {
    await swallow(page);
    // 화면은 작업이 도는 것을 이미 안다. 그 작업이 실패하고, 또는 결과를 내놓고 끝난다.
    const outcome = { seq: 1, revision: 1e6, kind: "append", from: 0, to: 0, insert: "그리고 ", result: 0, raw: false };
    for (const [answer, shown, patch] of [
      ["none", stage("append", "transcribing"), { busy: null }],
      ["none", stage("append", "transcribing"), { busy: null, outcome }],
      // 화면은 아직 모르고 앱만 안다.
      ["busy", { busy: null }, { busy: null }],
    ]) {
      await set(page, shown);
      await page.evaluate(([a, p]) => (window.fake.chord = { answer: a, patch: p, after: 60 }), [answer, patch]);
      await page.keyboard.press("MetaRight+Shift+Enter");
      await page.waitForTimeout(160);
      await unlocked(page);
    }
    assert.deepEqual(await calls(page, "preview_submit"), []);
    await page.keyboard.press("MetaRight+Enter");
    await commanded(page, "preview_submit");
    assert.equal((await calls(page, "preview_submit"))[0].args.sync.text, `그리고 ${NOTE}`);
  }, { panel: {} });

  await check("녹음 단축키와 함께: 앞 조합이 버릴 녹음이 화면에 남아 있어도 다음 조합의 조작을 한다", NOTE, async (page) => {
    await swallow(page);
    await page.evaluate(() => (window.fake.lag = 1000));
    await chorded(page, "MetaRight", "c", { after: 120 });
    // 뗌이 먼저 닿아 조합이 아닌 녹음으로 보인다.
    await set(page, recording("append"));
    await page.keyboard.press("MetaRight+Enter");
    await commanded(page, "preview_submit");
    assert.deepEqual(await did(page), [CHORD, CHORD, ["preview_submit", { enter: false, target: null }]]);
  }, { panel: {} });

  await check("녹음 단축키와 함께: 앞 조합의 녹음이 사라진 것을 화면이 아직 몰라도 다음 조합의 조작을 한다", NOTE, async (page) => {
    await swallow(page);
    await page.evaluate(() => (window.fake.lag = 1000));
    await chorded(page, "MetaRight", "c");
    // 둘째 누름이 끝낼 녹음은 이미 없었다.
    await page.keyboard.press("MetaRight+Enter");
    await commanded(page, "preview_submit");
    assert.deepEqual(await did(page), [CHORD, CHORD, ["preview_submit", { enter: false, target: null }]]);
  }, { panel: {} });

  await check("녹음 단축키와 함께: 그 누름이 녹음을 끝냈으면 이어 온 ⌘K·⌘Enter 는 아무것도 하지 않는다", NOTE, async (page) => {
    await swallow(page);
    for (const key of ["k", "Enter", "2"]) {
      await set(page, recording("edit_all"));
      await page.keyboard.down("MetaRight");
      await page.evaluate(() => (window.fake.chord = { answer: "ended", patch: {}, after: 30 }));
      await set(page, stage("edit_all", "transcribing"));
      await page.keyboard.press(key);
      await page.keyboard.up("MetaRight");
      // 받아쓰기가 답보다 먼저 끝나도 같다.
      await finish(page, { kind: "edit_all", from: 0, to: 0, insert: "" });
      await page.waitForTimeout(60);
    }
    assert.deepEqual(await did(page), [CHORD, CHORD, CHORD]);
    // 누름이 한 일이 없었으면(`double_tap`) 같은 키가 녹음을 끝낸다.
    await set(page, recording("edit_all"));
    await page.keyboard.press("MetaRight+j");
    await page.keyboard.press("MetaRight+k");
    await page.evaluate(() => window.h.settle());
    assert.deepEqual((await did(page)).slice(3), [CHORD, CHORD, ["preview_voice_stop", {}]]);
  }, { panel: {} });

  await check("녹음 단축키만: 누르는 동안은 잠그지 않고, 떼면 잠근 글을 보낸다", NOTE, async (page) => {
    await swallow(page);
    for (const released of [recording("append"), stage("append", "transcribing")]) {
      await page.keyboard.down("AltRight");
      await page.evaluate(() => window.fake.press());
      await page.waitForSelector(".preview-voice");
      await page.evaluate(() => window.h.settle());
      assert.equal((await lastSync(page))?.locked ?? false, false);
      await page.keyboard.up("AltRight");
      await set(page, released);
      assert.equal((await lastSync(page)).locked, true);
      await finish(page, { from: 0, to: 0, insert: "" });
      assert.equal((await lastSync(page)).locked, false);
    }
    assert.deepEqual(await did(page), []);
    // 왼쪽 ⌘ 은 녹음 단축키가 아니다.
    await page.keyboard.press("MetaLeft+k");
    await page.evaluate(() => window.h.settle());
    assert.deepEqual(await did(page), [["preview_voice_start", { purpose: "edit_all" }]]);
  }, { panel: {} });

  await check("녹음 단축키와 함께: 떠 있던 알림과 묻는 안내가 남는다", NOTE, async (page) => {
    await swallow(page);
    await finish(page, { kind: "edit_all", from: 0, to: 2, insert: "모레" });
    assert.equal(await page.locator(".preview-applied").count(), 1);
    await chorded(page, "MetaRight", "c");
    await page.waitForSelector(".preview-applied", { timeout: 2000 });
    await page.evaluate(() => (window.fake.submit = { kind: "ask_target", original_app: "com.tinyspeck.slackmacgap", current_app: "com.apple.Safari" }));
    await chorded(page, "MetaRight", "Enter");
    await page.waitForSelector(".preview-ask");
    await page.keyboard.down("AltRight");
    await page.evaluate(() => window.fake.press());
    await page.waitForSelector(".preview-voice");
    await fits(page);
    await page.evaluate(() => (window.fake.chord.after = 120));
    await page.keyboard.press("ArrowRight");
    await page.keyboard.up("AltRight");
    // 뗀 것이 조합이라는 답보다 먼저 닿아도 같다.
    await set(page, recording("append"));
    await page.waitForSelector(".preview-ask");
    await page.keyboard.press("Enter");
    await page.evaluate(() => window.h.settle());
    assert.deepEqual((await calls(page, "preview_submit")).map((c) => c.args.target), [null, "current"]);
  }, { panel: {} });

  await check("녹음 단축키와 함께: 뗌이 답보다 먼저 닿아도 떠 있던 것이 남고, 조합이 아니었으면 지운다", NOTE, async (page) => {
    await swallow(page);
    const applied = () => page.locator(".preview-applied").count();
    const shown = async () => {
      await finish(page, { kind: "edit_all", from: 0, to: 2, insert: "모레" });
      assert.equal(await applied(), 1);
    };
    await shown();
    await chorded(page, "MetaRight", "c", { after: 120 });
    await set(page, recording("append"));
    await page.waitForSelector(".preview-applied", { timeout: 2000 });
    await page.evaluate(() => window.h.settle());
    assert.equal(await applied(), 1);

    // 상태가 바뀌었다는 알림이 더 오지 않아도 지운다.
    await page.evaluate(() => {
      window.fake.lag = 60_000;
      window.fake.chord = { answer: "none", patch: {}, after: 120 };
    });
    await page.keyboard.press("MetaRight+c");
    await set(page, recording("append"));
    await page.waitForTimeout(200);
    await set(page, { busy: null });
    assert.equal(await applied(), 0);
  }, { panel: {} });

  await check("말로 고치기: 성공하면 바뀐 부분 옆에 목적과 실행 취소가 있고, 한 번에 돌아간다", NOTE, async (page) => {
    const from = NOTE.indexOf("테스트 코드");
    const edited = NOTE.replace("테스트 코드", "test code");
    const run = async () => {
      await pick(page, "테스트 코드");
      await set(page, stage("edit_selection", "cleaning"));
      await finish(page, { kind: "edit_selection", from, to: from + 6, insert: "test code" });
      assert.equal(await page.evaluate(() => window.h.text()), edited);
    };
    await run();
    assert.equal(await page.locator(".text-editor-changed").innerText(), "test code");
    assert.equal(await page.locator(".preview-applied.floating").innerText(), "적용: 선택영역 수정\n실행 취소");
    const [note, mark] = [await box(page, ".preview-applied"), await box(page, ".text-editor-changed")];
    assert.ok(note.top >= mark.bottom && note.top - mark.bottom < 16, "바로 아래");
    await fits(page);
    await shot(page, "31-applied");
    await page.click(".preview-applied button");
    await page.evaluate(() => window.h.settle());
    assert.equal(await page.evaluate(() => window.h.text()), NOTE);
    assert.equal(await page.locator(".preview-applied").count(), 0);
    assert.equal(await focused(page), true);
    assert.deepEqual((await lastSync(page)).ops, []);

    await run();
    await page.keyboard.type("!");
    await page.evaluate(() => window.h.settle());
    assert.equal(await page.locator(".preview-applied").count(), 0, "치면 사라진다");

    await set(page, stage("edit_all", "cleaning"));
    await finish(page, { kind: "edit_all", from: 0, to: (await lastSync(page)).text.length, insert: "- 자료 정리\n- 테스트 코드" });
    assert.equal(await page.locator(".preview-applied.floating").count(), 0);
    assert.match(await page.locator(".preview-actions").innerText(), /적용: 전체 내용 수정/);
    await fits(page);
    await shot(page, "32-applied-all");
    // 되돌리기 전에 새로 고르면 선택 단추가 뜬다.
    await pick(page, "자료");
    assert.equal(await barShown(page), true);
  }, { panel: {} });

  await check("말로 고치기: 실패하면 글은 그대로이고, 인식한 말로 다시 실행한다", NOTE, async (page) => {
    await pick(page, "테스트 코드");
    await set(page, stage("edit_selection", "cleaning"));
    await set(page, failure());
    await besideSelection(page, ".preview-failed");
    await fits(page);
    await shot(page, "33-failed-selection");
    assert.equal(await page.evaluate(() => window.h.text()), NOTE);
    assert.deepEqual(await page.locator(".preview-failed button").allInnerTexts(), ["다시 시도", "전체 내용 수정", "선택 부분을 이 말로 변경"]);
    await page.click(".preview-failed button:first-child");
    await page.waitForSelector(".preview-voice");
    assert.deepEqual((await calls(page, "preview_voice_retry")).map((c) => c.args), [{ purpose: "edit_selection" }]);
    assert.deepEqual(await calls(page, "preview_voice_start"), [], "다시 녹음하지 않는다");
    await set(page, failure({ turn: 2, reason: "bad_answer", heard: "마크다운으로 바꿔 줘. ".repeat(12) }));
    await besideSelection(page, ".preview-failed");
    await fits(page);
    await shot(page, "34-failed-long");
    await escape(page);
    assert.equal(await page.locator(".preview-failed").count(), 0);
    assert.deepEqual(await calls(page, "preview_cancel"), [], "알림만 닫는다");
    assert.equal(await barShown(page), false);
    // 같은 실패가 다시 읽혀도 되살아나지 않고, 새 실패는 보인다.
    await set(page, { waiting: 1 });
    assert.equal(await page.locator(".preview-failed").count(), 0);
    await set(page, { waiting: 0, ...failure({ turn: 3, purpose: "edit_all", reason: "no_key" }) });
    assert.equal(await page.locator(".preview-failed:not(.floating)").count(), 1);
    await fits(page);
    await shot(page, "35-failed-all");
    assert.equal(await page.evaluate(() => window.h.text()), NOTE);
  }, { panel: {} });

  await check("말로 고치기: 할 수 없으면 녹음하지 않고 까닭을 보인다", NOTE, async (page) => {
    await page.evaluate(() => (window.fake.refuse = { kind: "needs_selection" }));
    await page.keyboard.press("Meta+r");
    await page.waitForFunction(() => document.querySelector(".preview-notes").innerText !== "");
    assert.match(await page.locator(".preview-notes").innerText(), /수정할 부분을 먼저 선택하세요/);
    await fits(page);
    await shot(page, "36-needs-selection");
    await page.keyboard.type("!");
    assert.equal(await page.evaluate(() => window.h.text()), `${NOTE}!`, "잠금이 풀렸다");
  }, { panel: {} });

  await check("프로필이 LLM 을 껐으면 지시 둘을 누를 수 없고 까닭이 보인다", NOTE, async (page) => {
    await pick(page, "테스트 코드");
    const disabled = await page.locator(".preview-actions button, .preview-bar button").evaluateAll((all) =>
      all.map((b) => [b.firstChild.textContent, b.disabled]));
    assert.deepEqual(disabled.sort(), [["다시 녹음", false], ["수정", true], ["전체 내용 수정", true]]);
    assert.match(await page.locator(".preview-actions").innerText(), /LLM 정리가 꺼져 있어/);
    await fits(page);
    await shot(page, "37-llm-off");
    await page.mouse.click(...(await box(page, ".preview-actions button").then((b) => [b.x + 10, b.y + 10])));
    assert.equal(await focused(page), true, "누를 수 없는 단추를 눌러도 포커스가 남는다");
    assert.deepEqual(await calls(page, "preview_voice_start"), []);
  }, { panel: { llm_off: true } });

  await check("바꾼 단축키: 에디터의 같은 키가 글을 고치지 않고, 없앤 키는 듣지 않는다", "가나다", async (page) => {
    await page.evaluate(() => window.h.select(1, 1));
    await page.keyboard.press("Control+k");
    await page.waitForSelector(".preview-voice");
    assert.equal(await page.evaluate(() => window.h.text()), "가나다");
    await set(page, { busy: null });
    await page.keyboard.press("Meta+k");
    await page.keyboard.press("Meta+r");
    assert.equal((await calls(page, "preview_voice_start")).length, 1);
    assert.match(await page.locator(".preview-actions button").innerText(), /⌃K/);
    await page.click(".preview-help-toggle");
    const help = await page.locator(".preview-help").innerText();
    assert.ok(help.includes("⌃K") && !help.includes("선택영역 수정") && !help.includes("자동"), help);
  }, { panel: { keys: { edit_all: "ctrl+k", edit_selection: null, respeak: null, record: [] } } });

  await check("명령 방식: 좁은 에디터에서도 선택 단추가 잘리지 않고 말로 고친다", NOTE, async (page) => {
    await pick(page, "리액트 훅");
    const bar = await box(page, ".preview-bar");
    assert.ok(bar.left >= 8 && bar.right <= 552);
    await fits(page);
    await shot(page, "38-command-bar");
    await page.keyboard.press("Meta+j");
    await page.waitForSelector(".preview-voice.floating");
    assert.deepEqual((await calls(page, "preview_voice_start")).map((c) => c.args.purpose), ["edit_selection"]);
  }, { panel: { command, profiles: [] } });

  for (const [name, dark, lang] of [["24-english", false, "en"], ["25-dark", true, "ko"], ["26-dark-english", true, "en"]]) {
    await check(`패널: ${name.slice(3)} 모양에서 잘리는 줄이 없다`, NOTE, async (page) => {
      await fits(page);
      await shot(page, name);
      await pick(page, "테스트 코드");
      await set(page, { ...recording("respeak"), behind: [{ kind: "transcription_failed" }] });
      await levels(page);
      await fits(page);
      await besideSelection(page);
      await shot(page, `${name}-recording`);
      await set(page, { behind: [], busy: null });
      await besideSelection(page, ".preview-bar");
      await shot(page, `${name}-bar`);
      await set(page, failure());
      await fits(page);
      await besideSelection(page, ".preview-failed");
      await shot(page, `${name}-failed`);
      await set(page, { ...stage("edit_selection", "cleaning"), note: null });
      const at = NOTE.indexOf("테스트 코드");
      await finish(page, { kind: "edit_selection", from: at, to: at + 6, insert: "test code" });
      await fits(page);
      await shot(page, `${name}-applied`);
      if (lang === "en") assert.doesNotMatch(await page.locator(".preview-applied, .preview-actions").first().innerText(), /\p{Script=Hangul}/u);
    }, { panel: { header: { profile: null, app_id: "com.tinyspeck.slackmacgap", llm_provider: null, llm_note: "fallback_timeout" } }, dark, lang });
  }
} finally {
  await browser.close();
  await new Promise((done) => server.close(done));
  rmSync(dist, { recursive: true, force: true });
}
console.log(`${ran - failed}/${ran} 통과. 서버와 브라우저를 껐다.`);
process.exitCode = failed ? 1 : 0;
