// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import { placeBar } from "./place.ts";

const area = { left: 0, top: 40, right: 560, bottom: 300 };
const bar = { width: 200, height: 36 };
const box = (left: number, top: number, right: number, bottom: number) => ({ left, top, right, bottom });

test("the_bar_goes_below_then_above_and_stays_inside", () => {
  assert.deepEqual(placeBar(box(200, 60, 300, 80), area, bar), { left: 150, top: 86, above: false });
  assert.deepEqual(placeBar(box(200, 260, 300, 280), area, bar), { left: 150, top: 218, above: true });
  const full = placeBar(box(0, 40, 560, 300), area, bar);
  assert.deepEqual(full, { left: 180, top: 258, above: false });
  assert.equal(placeBar(box(0, 60, 10, 80), area, bar)?.left, 8);
  assert.equal(placeBar(box(550, 60, 560, 80), area, bar)?.left, 352);
});

test("the_bar_hides_when_the_selection_scrolls_away", () => {
  assert.equal(placeBar(box(100, 10, 200, 40), area, bar), null);
  assert.equal(placeBar(box(100, 300, 200, 320), area, bar), null);
});
