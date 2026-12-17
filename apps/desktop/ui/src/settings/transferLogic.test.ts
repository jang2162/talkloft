// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { ImportPreview } from "../bindings.ts";
import { importCleared, importModeChanged, importPrepared, importStart, importToken } from "./transferLogic.ts";

const preview = (token: number) => ({ status: "ready", token, parts: [], warnings: [] }) as unknown as ImportPreview;

test("가져오기: 바꾸기로 미리보기를 만든 뒤 합치기로 바꾸면 미리보기와 토큰을 버리고 다시 고르게 한다", () => {
  const ready = importPrepared(importStart, preview(7), false, false);
  assert.equal(importToken(ready), 7);

  const switched = importModeChanged(ready, true);
  assert.equal(switched.merge, true);
  assert.equal(switched.preview, null);
  assert.equal(importToken(switched), null, "옛 방식의 토큰으로 적용할 길이 없다");
  assert.deepEqual(switched.repick, { folder: false });

  // 다시 바꿔 처음 방식으로 돌아와도 버린 토큰은 살아나지 않는다.
  assert.equal(importToken(importModeChanged(switched, false)), null);
});

test("가져오기: 폴더로 골랐으면 다시 고르기도 폴더다", () => {
  const ready = importPrepared(importStart, preview(3), false, true);
  assert.deepEqual(importModeChanged(ready, true).repick, { folder: true });
});

test("가져오기: 같은 방식을 다시 누르면 미리보기를 그대로 둔다", () => {
  const ready = importPrepared({ ...importStart, merge: true }, preview(5), true, false);
  assert.equal(importModeChanged(ready, true), ready);
  assert.equal(importToken(ready), 5);
});

test("가져오기: 고르는 동안 방식을 바꿨으면 돌아온 미리보기를 버린다", () => {
  // 바꾸기로 대화상자를 연 뒤 합치기를 누르고, 그 뒤 바꾸기 방식의 미리보기가 돌아온다.
  const picking = importModeChanged(importCleared(importStart), true);
  const back = importPrepared(picking, preview(9), false, false);
  assert.equal(back.preview, null);
  assert.equal(importToken(back), null);
  assert.deepEqual(back.repick, { folder: false });
});

test("가져오기: 미리보기가 없을 때 방식을 바꾸면 다시 고르라고 하지 않는다", () => {
  assert.equal(importModeChanged(importStart, true).repick, null);
});
