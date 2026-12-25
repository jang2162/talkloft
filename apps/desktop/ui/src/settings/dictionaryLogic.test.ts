// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { ReplacementView } from "../bindings.ts";
import {
  addRuleEdit,
  addTermEdit,
  filterRules,
  hitsLabel,
  hitsOf,
  ruleChips,
  ruleEditSession,
  ruleFieldEdit,
  sameRule,
} from "./dictionaryLogic.ts";

const rule = (over: Partial<ReplacementView> = {}): ReplacementView => ({
  match: "리액트",
  to: "React",
  regex: false,
  particles: true,
  ...over,
});

test("방식은 기본값과 다른 것만 칩으로 보인다", () => {
  assert.deepEqual(ruleChips(rule()), []);
  assert.deepEqual(ruleChips(rule({ regex: true })), ["정규식"]);
  assert.deepEqual(ruleChips(rule({ particles: false })), ["조사 유지 안 함"]);
  assert.deepEqual(ruleChips(rule({ regex: true, particles: false })), ["정규식", "조사 유지 안 함"]);
});

test("규칙 찾기는 찾을 말과 바꿀 말에서 대소문자 없이 거르고, 빈 검색어는 다 보인다", () => {
  const rules = [rule(), rule({ match: "깃허브", to: "GitHub" }), rule({ match: "피알", to: "PR" })];
  assert.equal(filterRules(rules, "").length, 3);
  assert.equal(filterRules(rules, "   ").length, 3);
  assert.deepEqual(
    filterRules(rules, "github").map((r) => r.match),
    ["깃허브"],
  );
  assert.deepEqual(
    filterRules(rules, " 피 ").map((r) => r.match),
    ["피알"],
  );
  assert.deepEqual(filterRules(rules, "없는 말"), []);
});

test("횟수는 읽기 전이면 비우고, 0회는 「30일간 0회」로 흐리게", () => {
  const hits = hitsOf([
    { match: "리액트", hits: 42 },
    { match: "피알", hits: 0 },
  ]);
  assert.deepEqual(hitsLabel(hits, "리액트"), { text: "42회", dim: false });
  assert.deepEqual(hitsLabel(hits, "피알"), { text: "30일간 0회", dim: true });
  // 방금 더해 목록에 아직 없는 규칙은 맞은 적이 없다.
  assert.deepEqual(hitsLabel(hits, "새 규칙"), { text: "30일간 0회", dim: true });
  assert.equal(hitsLabel(null, "리액트"), null, "횟수를 못 읽었으면 아무것도 보이지 않는다");
});

test("용어 더하기는 빈 칸이면 쓰지 않는다", () => {
  assert.equal(addTermEdit("  "), null);
  assert.deepEqual(addTermEdit("Tauri"), { kind: "add_term", term: "Tauri" });
});

test("규칙 더하기는 찾을 말이 비면 쓰지 않고, 기본 방식으로 더한다", () => {
  assert.equal(addRuleEdit(" ", "x"), null);
  assert.deepEqual(addRuleEdit("타우리", "Tauri"), {
    kind: "put_replacement",
    replacement: { match: "타우리", to: "Tauri", regex: false, particles: true },
  });
});

test("행 안 고치기는 바뀐 것만, 그 규칙의 자리에서(edit_replacement) 쓴다", () => {
  const r = rule({ regex: true });
  assert.equal(ruleFieldEdit(r, { match: "리액트" }), null, "손대지 않고 떠나면 쓰지 않는다");
  assert.equal(ruleFieldEdit(r, { match: "  " }), null, "빈 찾을 말은 쓰지 않는다");
  assert.deepEqual(ruleFieldEdit(r, { match: "리액트JS" }), {
    kind: "edit_replacement",
    from: "리액트",
    replacement: { match: "리액트JS", to: "React", regex: true, particles: true },
  });
  assert.deepEqual(ruleFieldEdit(r, { to: "" }), {
    kind: "edit_replacement",
    from: "리액트",
    replacement: { match: "리액트", to: "", regex: true, particles: true },
  });
  assert.deepEqual(ruleFieldEdit(r, { particles: false }), {
    kind: "edit_replacement",
    from: "리액트",
    replacement: { match: "리액트", to: "React", regex: true, particles: false },
  });
});

test("더할 찾을 말이 이미 있는 규칙인지", () => {
  const rules = [rule(), rule({ match: "깃허브" })];
  assert.equal(sameRule(rules, "깃허브")?.match, "깃허브");
  assert.equal(sameRule(rules, "깃허"), undefined);
  assert.equal(sameRule(rules, ""), undefined);
});

test("행 안 고치기의 다음 편집은 저장을 기다리지 않고 마지막으로 보낸 값 위에 얹는다", () => {
  const session = ruleEditSession(rule());
  // 「바꿀 말」을 떠나며 저장이 나가고, 돌아오기 전에 스위치를 누른다.
  const first = session.edit({ to: "React2" });
  const second = session.edit({ regex: true });
  assert.deepEqual(first, {
    kind: "edit_replacement",
    from: "리액트",
    replacement: { match: "리액트", to: "React2", regex: false, particles: true },
  });
  assert.deepEqual(second, {
    kind: "edit_replacement",
    from: "리액트",
    replacement: { match: "리액트", to: "React2", regex: true, particles: true },
  });
});

test("찾을 말을 바꾼 직후의 편집은 새 찾을 말을 from 으로 쓴다", () => {
  const session = ruleEditSession(rule());
  session.edit({ match: "리액트JS" });
  const next = session.edit({ particles: false });
  assert.equal(next?.kind === "edit_replacement" && next.from, "리액트JS");
});

test("거절된 편집은 기준을 그 편집 앞의 값으로 되돌리고, 바뀐 것 없는 칸은 줄에 들지 않는다", () => {
  const session = ruleEditSession(rule());
  assert.equal(session.edit({ to: "React" }), null);
  session.edit({ match: "깃허브" });
  session.settle(false);
  assert.deepEqual(session.base(), rule());
  const next = session.edit({ to: "React!" });
  assert.equal(next?.kind === "edit_replacement" && next.from, "리액트");
});

test("저장된 값이 바뀌면(다른 곳에서 고침) 기다리는 저장이 없을 때만 따라간다", () => {
  const session = ruleEditSession(rule());
  session.edit({ to: "React2" });
  session.follow(rule({ to: "다른 곳" }));
  assert.equal(session.base().to, "React2", "보낸 값이 아직 돌아오지 않았다");
  session.settle(true);
  session.follow(rule({ to: "다른 곳" }));
  assert.equal(session.base().to, "다른 곳");
});
