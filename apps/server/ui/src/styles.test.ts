// 이 시험이 보는 것은 모두 어겨도 빌드가 되고 화면만 조용히 달라진다.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

test("레이어 밖의 태그 선택자는 ui 부품을 이기므로 body 말고는 쓰지 않는다", () => {
  const css = read("./styles.css").replace(/\/\*[\s\S]*?\*\//g, "").replace(/@import[^;]*;/g, "");
  const selectors = [...css.matchAll(/([^{}]+)\{/g)].flatMap(([, list]) => list.split(",").map((s) => s.trim()));
  assert.ok(selectors.length > 5);
  for (const selector of selectors) assert.match(selector, /^(body|\.[a-z-]+)$/, selector);
});

test("brand.css 는 `pnpm brand` 가 낸 그대로다", () => {
  const cwd = fileURLToPath(new URL("..", import.meta.url));
  const [, args] = /develma-ui (theme .*) > src\/brand\.css/.exec(JSON.parse(read("../package.json")).scripts.brand)!;
  const made = execFileSync("node_modules/.bin/develma-ui", args.replaceAll("'", "").split(" "), {
    cwd,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "ignore"],
  });
  assert.equal(read("./brand.css"), made);
});

test("react-aria 가 CSP 에 막힐 <style> 을 넣지 않게 하는 표시가 있다", () => {
  assert.match(read("../index.html"), /<meta id="react-aria-pressable-style" \/>/);
});

test("되돌릴 수 없는 확인 창의 입력에서 Enter 로 확인하게 켜지 않는다", () => {
  const source = read("./ConfirmDialog.tsx");
  assert.doesNotMatch(source, /confirmsOnEnter/);
  // `danger` 가 아니면 Enter 가 확인이 된다.
  assert.match(source, /tone=\{danger \? "danger" : "default"\}/);
});

test("두 번 두드린 둘째 누름을 거르는 UIProvider 가 뿌리에 있다", () => {
  assert.match(read("./main.tsx"), /<UIProvider toastRegion=\{false\}>\s*<App \/>/);
});
