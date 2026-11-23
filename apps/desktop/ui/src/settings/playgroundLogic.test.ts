// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { PlaygroundFields, PlaygroundVariantView } from "../bindings.ts";
import {
  type Experiment,
  callText,
  changedFields,
  counterText,
  dirtyStage,
  experimentCounts,
  experimentSummary,
  inputText,
  leaveAsk,
  mergeResult,
  needsAsk,
  resetAll,
  resetField,
  runPlan,
  stageDiff,
  variantsToRun,
} from "./playgroundLogic.ts";

const fields: PlaygroundFields = {
  stt_mode: null,
  stt_provider: null,
  language: { follows: true, value: null },
  llm_method: "follow",
  llm_chain: null,
  style: "casual",
  instructions: "반말 그대로",
  output_mode: "preview",
};

const start: Experiment = {
  profileId: "messenger",
  fields,
  common: { rules: "- 원래 지침", replacements_add: [] },
  weakDbfs: -60,
};

const withFields = (patch: Partial<PlaygroundFields>, base = start): Experiment => ({
  ...base,
  fields: { ...base.fields, ...patch },
});

test("실험 값은 시작값과 다른 칸이다 — 범위별로 센다", () => {
  assert.deepEqual(changedFields(start, start), []);
  const now: Experiment = {
    ...withFields({ style: "polished", instructions: "어미 그대로" }),
    common: { rules: "- 새 지침", replacements_add: [{ pattern: "쿼리", to: "Query" }] },
    weakDbfs: -50,
  };
  assert.deepEqual(changedFields(start, now), ["weak_dbfs", "replacements", "style", "instructions", "rules"]);
  assert.deepEqual(experimentCounts(changedFields(start, now)), { total: 5, profile: 2, common: 2, device: 1 });
  assert.equal(counterText(experimentCounts(changedFields(start, now))), "실험 값 5개 · 프로필 2 · 공통 2 · 기기 1");
  assert.equal(counterText(experimentCounts(["style"])), "실험 값 1개 · 프로필 1 · 공통 0");
  assert.equal(counterText(experimentCounts([])), "실험 값 없음");
  // 언어의 「따름」과 값은 함께 한 칸이다. 빈 치환 칸은 실험 값이 아니다.
  assert.deepEqual(changedFields(start, withFields({ language: { follows: false, value: null } })), ["language"]);
  assert.deepEqual(changedFields(start, { ...start, common: { ...start.common, replacements_add: [{ pattern: " ", to: "" }] } }), []);
});

test("칸 하나·모두를 시작값으로 되돌린다", () => {
  const now = { ...withFields({ style: "polished", stt_mode: "remote_only" }), weakDbfs: -40 };
  assert.deepEqual(changedFields(start, resetField(now, start, "style")), ["stt_mode", "weak_dbfs"]);
  assert.deepEqual(changedFields(start, resetField(now, start, "weak_dbfs")), ["stt_mode", "style"]);
  assert.deepEqual(resetAll(start), start);
  assert.notEqual(resetAll(start), start);
});

test("다시 돌릴 단계: 지난 실행 뒤 바뀐 칸 중 가장 앞 단계. 입력 방식은 결과를 바꾸지 않는다", () => {
  assert.equal(dirtyStage(null, start, false), 1);
  assert.equal(dirtyStage(start, start, false), null);
  assert.equal(dirtyStage(start, start, true), 1);
  assert.equal(dirtyStage(start, withFields({ style: "polished" }), false), 4);
  assert.equal(dirtyStage(start, { ...start, common: { ...start.common, rules: "x" } }), 4);
  assert.equal(
    dirtyStage(start, { ...withFields({ style: "polished" }), common: { ...start.common, replacements_add: [{ pattern: "a", to: "b" }] } }, false),
    3,
  );
  assert.equal(dirtyStage(start, withFields({ language: { follows: false, value: "en" } }), false), 2);
  assert.equal(dirtyStage(start, withFields({ output_mode: "auto" }), false), null);
  // 시작 프로필을 바꾸면 처음부터다.
  assert.equal(dirtyStage(start, { ...start, profileId: null }, false), 1);
});

test("STT 를 돌지 않는 입력에서는 ② 칸이 다시 돌리기의 시작점이 아니다", () => {
  const lang = withFields({ language: { follows: false, value: "en" } });
  assert.equal(dirtyStage(start, lang, false, "replace"), null);
  assert.equal(dirtyStage(start, { ...lang, weakDbfs: -50 }, false, "stt"), 2);
  assert.equal(dirtyStage(start, { ...withFields({ style: "x", stt_mode: "local" }) }, false, "replace"), 4);
});

const last = {
  sttText: "어 그 리액트 쿼리",
  replacedText: "어 그 React Query",
};

test("가장 앞 바뀐 단계부터 돈다: STT·사전 치환·LLM 시작점과 넘길 글", () => {
  const trace = { kind: "trace" as const, id: "01J", hasAudio: true };
  assert.deepEqual(runPlan(1, trace, null), { kind: "trace", id: "01J", from: "stt" });
  assert.deepEqual(runPlan(2, trace, last), { kind: "trace", id: "01J", from: "stt" });
  assert.deepEqual(runPlan(3, trace, last), { kind: "text", text: last.sttText, from: "replace", context: "01J" });
  assert.deepEqual(runPlan(4, trace, last), { kind: "text", text: last.replacedText, from: "llm", context: "01J" });
  // 앞 실행이 없으면 처음부터.
  assert.deepEqual(runPlan(4, trace, null), { kind: "trace", id: "01J", from: "stt" });

  const kept = { kind: "trace" as const, id: "01K", hasAudio: false };
  assert.deepEqual(runPlan(2, kept, last), { kind: "trace", id: "01K", from: "replace" });
  assert.deepEqual(runPlan(3, kept, last), { kind: "trace", id: "01K", from: "replace" });
  assert.deepEqual(runPlan(4, kept, last), { kind: "text", text: last.replacedText, from: "llm", context: "01K" });

  const text = { kind: "text" as const, text: "직접 쓴 글" };
  assert.deepEqual(runPlan(1, text, null), { kind: "text", text: "직접 쓴 글", from: "replace", context: null });
  assert.deepEqual(runPlan(3, text, last), { kind: "text", text: "직접 쓴 글", from: "replace", context: null });
  assert.deepEqual(runPlan(4, text, last), { kind: "text", text: last.replacedText, from: "llm", context: null });
  // 앞 단계 글이 없으면(STT 실패 등) 그 단계부터 돌 수 없어 처음부터다.
  assert.deepEqual(runPlan(4, trace, { sttText: null, replacedText: null }), { kind: "trace", id: "01J", from: "stt" });
});

test("「시작 프로필 그대로」는 (입력, 시작 프로필)마다 한 번만 돈다. 실험 값이 없으면 지금 결과를 함께 쓴다", () => {
  assert.deepEqual(variantsToRun({ startCached: false, hasExperiment: true }), ["start", "now"]);
  assert.deepEqual(variantsToRun({ startCached: false, hasExperiment: false }), ["now"]);
  assert.deepEqual(variantsToRun({ startCached: true, hasExperiment: true }), ["now"]);
});

test("호출 수 문구와 100회 넘으면 한 번 더 묻기", () => {
  const e = { llm_calls: 2, max_llm_calls: 4, stt_runs: 1, limit: 100, needs_confirmation: false };
  assert.equal(callText(e), "LLM 2회 · STT 1회");
  assert.equal(callText(null), "호출 수 계산 중");
  assert.equal(needsAsk(e), false);
  assert.equal(needsAsk({ ...e, llm_calls: 101, needs_confirmation: true }), true);
  assert.equal(needsAsk({ ...e, llm_calls: 100 }), false);
});

test("그 단계를 지난 글의 차이: 앞 단계 글에서 이번 글로", () => {
  assert.deepEqual(stageDiff("어 그 리액트", "어 그 React"), [
    { kind: "same", text: "어 그 " },
    { kind: "del", text: "리액트" },
    { kind: "ins", text: "React" },
  ]);
  assert.deepEqual(stageDiff(null, "새 글"), [{ kind: "same", text: "새 글" }]);
  assert.deepEqual(stageDiff("같음", "같음"), [{ kind: "same", text: "같음" }]);
});

test("① 받은 것", () => {
  const stt = { status: "complete", text: "", provider: null, model: null, chunks: 3, weak_chunks: 1, elapsed_ms: 620 };
  assert.equal(inputText({ kind: "trace", hasAudio: true, audioMs: 4200, stt }), "오디오 4.2초 · 조각 3개 (약한 조각 1개 버림)");
  assert.equal(inputText({ kind: "trace", hasAudio: true, audioMs: 4200, stt: { ...stt, weak_chunks: 0 } }), "오디오 4.2초 · 조각 3개");
  assert.equal(inputText({ kind: "trace", hasAudio: true, audioMs: 4200, stt: null }), "오디오 4.2초");
  assert.equal(inputText({ kind: "trace", hasAudio: false, audioMs: 2100, stt: null }), "기록의 받아쓴 글(보관한 오디오 없음)");
  assert.equal(inputText({ kind: "text", length: 12 }), "텍스트 12자");
});

test("실험 목록 한 줄: 바꾼 칸과 그때의 결과", () => {
  const view = { final_text: "할게요." } as PlaygroundVariantView;
  assert.equal(experimentSummary([], view), "시작값 → 할게요.");
  assert.equal(experimentSummary(["style", "instructions", "rules"], view), "스타일 · 지시문 · 공통 지침 → 할게요.");
  assert.equal(experimentSummary(["style"], { final_text: null } as PlaygroundVariantView), "스타일 → (결과 없음)");
});

test("실험 값이 있을 때 화면을 떠나면 묻는다 — 플레이그라운드 안에서 옮기는 것은 묻지 않는다", () => {
  assert.equal(leaveAsk(true, "playground", "history"), true);
  assert.equal(leaveAsk(false, "playground", "history"), false);
  assert.equal(leaveAsk(true, "playground", "playground"), false);
  assert.equal(leaveAsk(true, "history", "home"), false);
});

test("앞 단계부터 다시 돈 결과는 그보다 앞 노드의 값을 지난 결과에서 잇는다", () => {
  const stt = { status: "complete", text: "받아쓴 글", provider: "local", model: "m", chunks: 2, weak_chunks: 0, elapsed_ms: 500 };
  const replace = { text: "바꾼 글", hits: [], elapsed_ms: 1 };
  const prev = { name: "now", stt, replace, llm: { outcome: "llm" }, final_text: "옛 결과" } as unknown as PlaygroundVariantView;
  const fromLlm = { name: "now", stt: null, replace: null, llm: { outcome: "llm" }, final_text: "새 결과" } as unknown as PlaygroundVariantView;
  const merged = mergeResult(prev, fromLlm, 4);
  assert.equal(merged.stt, stt);
  assert.equal(merged.replace, replace);
  assert.equal(merged.final_text, "새 결과");
  const fromReplace = { ...fromLlm, replace: { ...replace, text: "새로 바꾼 글" } };
  const m3 = mergeResult(prev, fromReplace, 3);
  assert.equal(m3.stt, stt);
  assert.equal(m3.replace?.text, "새로 바꾼 글");
  // 처음부터 돈 결과는 그대로다(STT 를 돌지 않은 입력이면 ②는 비어 있다).
  assert.equal(mergeResult(prev, fromLlm, 1).stt, null);
  assert.equal(mergeResult(null, fromLlm, 4).stt, null);
});
