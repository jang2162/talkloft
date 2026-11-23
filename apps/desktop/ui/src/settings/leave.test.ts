// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import { undoStep } from "./leave.ts";

test("멈춘 이동은 기록에서 한 칸 되돌린다 — 새로 쌓인 항목·앞으로 가기는 뒤로, 뒤로 가기는 앞으로", () => {
  assert.equal(undoStep(3, null), -1);
  assert.equal(undoStep(3, 2), 1);
  assert.equal(undoStep(3, 4), -1);
});
