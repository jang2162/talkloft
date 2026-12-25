// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { contrast, DEFAULT_COLOR, PILL_BG, PILL_FG } from "./pill/view.ts";

// 색 토큰의 대비(D-90). styles.css 의 값을 그대로 읽으므로 토큰만 고쳐도 여기서 걸린다.
const css = readFileSync(new URL("./styles.css", import.meta.url), "utf8");
const tokens = (block: string) =>
  Object.fromEntries([...block.matchAll(/--([\w-]+): (#[0-9a-f]{6});/g)].map((m) => [m[1], m[2]]));
const [light, dark] = [...css.matchAll(/:root \{([^}]*)\}/g)].map((m) => tokens(m[1]));
const THEMES = { light, dark: { ...light, ...dark } };

const SURFACES = ["bg", "side", "panel", "pill-bg"];
/** [글자나 선, 바탕들, 모자라면 안 되는 대비] */
const RULES: [string, string[], number][] = [
  ["fg", [...SURFACES, "accent-soft", "ins", "del", "sel", "sel-idle"], 4.5],
  ["muted", SURFACES, 4.5],
  ["accent", [...SURFACES, "accent-soft"], 4.5],
  ["accent-fg", ["accent", "accent-hover", "accent-active"], 4.5],
  ["error-fg", ["error"], 4.5],
  ...["ok", "info", "warn", "error"].map((t): [string, string[], number] => [t, [...SURFACES, `${t}-soft`], 4.5]),
  ["line-strong", SURFACES, 3],
  ["focus", [...SURFACES, "accent-soft"], 3],
  ["rec", ["pill-bg"], 3],
  ...[1, 2, 3, 4, 5, 6].map((n): [string, string[], number] => [`chart-${n}`, ["panel"], 3]),
];

for (const [theme, t] of Object.entries(THEMES)) {
  test(`${theme}: 토큰의 대비가 기준을 넘는다`, () => {
    const short = RULES.flatMap(([fg, bgs, min]) =>
      bgs
        .map((bg) => ({ pair: `${fg} on ${bg}`, ratio: contrast(t[fg], t[bg]), min }))
        .filter((r) => !(r.ratio >= r.min)),
    );
    assert.deepEqual(short, []);
  });

  test(`${theme}: 알약이 대비를 재는 바탕·글자색은 토큰과 같다`, () => {
    assert.equal(PILL_BG[theme], t["pill-bg"]);
    assert.equal(PILL_FG[theme], t.fg);
  });
}

test("기본 프로필 색은 밝은 모양의 차트 첫 색(로고 기본색)이다", () => {
  assert.equal(DEFAULT_COLOR, light["chart-1"]);
});

// `@layer legacy` 의 태그 규칙은 `@develma/ui` 의 부품(`ui:` 클래스)을 비켜 간다. 레이어만으로는 부품이 정하지 않은 속성이 샌다.
test("태그만 고르는 규칙은 @develma/ui 의 부품을 뺀다", () => {
  const TAGS = /^(h[1-6]|p|a|code|kbd|pre|button|textarea|input|select|table|th|td|ul|ol|li|label|svg|details|summary)\b(?![.#])/;
  const plain = css.replace(/\/\*[\s\S]*?\*\//g, "").matchAll(/([^{};]+)\{/g);
  const leaks = [...plain]
    .flatMap((m) => m[1].split(/,(?![^(]*\))/))
    .map((selector) => selector.trim())
    .filter((selector) => TAGS.test(selector) && !/[\s>+~]/.test(selector.replace(/\([^)]*\)/g, "")))
    .filter((selector) => !selector.includes(':where(:not([class*="ui:"]))'));
  assert.deepEqual(leaks, []);
});
