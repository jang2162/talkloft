// 이 시험이 보는 것은 모두 어겨도 빌드가 되고 화면만 조용히 달라진다.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

test("레이어 밖의 태그 선택자는 ui 부품을 이기므로 앱이 직접 그리는 것에만 쓴다", () => {
  const css = read("./styles.css").replace(/\/\*[\s\S]*?\*\//g, "").replace(/@import[^;]*;/g, "");
  const selectors = [...css.matchAll(/([^{}]+)\{/g)].flatMap(([, list]) => list.split(",").map((s) => s.trim()));
  assert.ok(selectors.length > 10);
  for (const selector of selectors) {
    if (selector === "body") continue;
    assert.match(selector, /^\./, selector);
    const tags = selector.replace(/\[[^\]]*\]|:[a-z-]+|\.[a-z-]+/g, " ").match(/[a-z]\w*/g) ?? [];
    for (const tag of tags) assert.ok(["a", "li"].includes(tag), selector);
  }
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
