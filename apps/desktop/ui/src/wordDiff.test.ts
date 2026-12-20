// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import { wordDiff } from "./wordDiff.ts";

const diff = (original, text) => wordDiff(original, text).map((p) => (p.kind === "same" ? p.text : `${p.kind === "del" ? "-" : "+"}[${p.text}]`)).join("");

test("문장 안 차이: 지운 낱말과 넣은 낱말, 공백은 그대로", () => {
  assert.equal(
    diff("어 스테이징은 그 오늘 저녁에 좀 확인 부탁드릴게요", "스테이징은 오늘 저녁에 확인 부탁드려요."),
    "-[어 ]스테이징은 -[그 ]오늘 저녁에 -[좀 ]확인 부탁드-[릴게요]+[려요.]",
  );
  assert.equal(diff("확인해 봐요", "확인해 봐."), "확인해 봐-[요]+[.]");
});

test("문장 안 차이: 한국어·영어 섞인 문장은 영어 낱말을 반으로 가르지 않는다", () => {
  assert.equal(diff("main 에 rebase 하고 배포", "main에 리베이스하고 deploy"), "main-[ ]에 -[rebase ]+[리베이스]하고 -[배포]+[deploy]");
  assert.equal(diff("cat 을 봤어", "car 를 봤어"), "-[cat 을]+[car 를] 봤어");
  assert.equal(diff("React 훅", "리액트 훅"), "-[React]+[리액트] 훅");
});

test("문장 안 차이: 바뀐 곳 사이의 영어 낱말은 지우고 다시 넣은 것으로 보이지 않는다", () => {
  const parts = wordDiff("음 그 rebase 하고 push 해 줘", "rebase하고 push해 줘.");
  assert.ok(
    parts.some((p) => p.kind === "same" && p.text.includes("rebase")),
    diff("음 그 rebase 하고 push 해 줘", "rebase하고 push해 줘."),
  );
  assert.ok(!parts.some((p) => p.kind !== "same" && /rebase|push/.test(p.text)));
  // 글자 하나는 그대로 합친다.
  assert.equal(diff("확인 부탁드릴게요", "확인 부탁드려요."), "확인 부탁드-[릴게요]+[려요.]");
});

test("문장 안 차이: 조사 경계는 낱말 뒤 조사를 공통으로 남긴다", () => {
  assert.equal(diff("깃헙에 올렸어", "GitHub에 올렸어"), "-[깃헙]+[GitHub]에 올렸어");
  assert.equal(diff("PR 확인", "PR을 확인"), "PR+[을] 확인");
});

test("문장 안 차이: 빈 문장과 같은 문장", () => {
  assert.deepEqual(wordDiff("", ""), []);
  assert.deepEqual(wordDiff("같아요", "같아요"), [{ kind: "same", text: "같아요" }]);
  assert.equal(diff("", "새로 넣음"), "+[새로 넣음]");
  assert.equal(diff("다 지움", ""), "-[다 지움]");
});

test("문장 안 차이: 앞뒤 공통 부분은 비교 전에 떼어 긴 문장도 끝만 바뀐 것으로 본다", () => {
  const long = Array.from({ length: 400 }, (_, i) => `w${i}`).join(" ");
  assert.deepEqual(wordDiff(long, `${long} 끝`), [
    { kind: "same", text: long },
    { kind: "ins", text: " 끝" },
  ]);
});

test("문장 안 차이: 아주 긴 문장이 통째로 다르면 낱말 비교를 건너뛰고 통째로 바꾼다", () => {
  // 사이사이 두 글자 넘는 공통 조각(「같은말」)이 있어, 낱말 비교를 하면 그것이 그대로 남는다 — 상한이 있어야 통째다.
  const a = Array.from({ length: 400 }, (_, i) => `w${i} 같은말`).join(" ");
  const b = Array.from({ length: 400 }, (_, i) => `v${i} 같은말`).join(" ");
  // 끝의 공통 「 같은말」만 떼고 가운데는 통째다.
  const tail = " 같은말";
  assert.deepEqual(wordDiff(a, b), [
    { kind: "del", text: a.slice(0, -tail.length) },
    { kind: "ins", text: b.slice(0, -tail.length) },
    { kind: "same", text: tail },
  ]);
});
