// 서버의 CSP 가 허락한 해시가 지금 설치한 react-aria 의 것인지 본다. 어긋나면 iPhone 의 콘솔에만 드러난다.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

test("react-aria 가 창을 열 때 넣는 <style> 의 해시가 서버의 CSP 에 있다", () => {
  const source = read("../node_modules/react-aria/dist/private/overlays/usePreventScroll.mjs");
  const styles = [...source.matchAll(/style\.textContent = `([^`]*)`\.trim\(\)/g)].map(([, css]) => css.trim());
  assert.equal(styles.length, 1, "react-aria 가 <style> 을 넣는 방식이 바뀌었다. 허락할 것을 다시 본다");
  const hash = `'sha256-${createHash("sha256").update(styles[0]).digest("base64")}'`;
  assert.ok(read("../../src/admin/guard.rs").includes(`style-src 'self' ${hash};`), `CSP 의 해시를 바꾼다: ${hash}`);
});
