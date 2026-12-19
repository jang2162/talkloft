// jsdom 이 없어 계산된 모양 대신 선택자를 본다.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const css = readFileSync(new URL("./styles.css", import.meta.url), "utf8");

test("네이티브 disabled 단추도 꺼진 모양이다", () => {
  assert.match(css, /button:disabled,\s*button\[aria-disabled="true"\] \{/);
  for (const state of ["hover", "active"])
    assert.ok(css.includes(`button:where(:${state}:not(:disabled, [aria-disabled="true"]))`), state);
});
