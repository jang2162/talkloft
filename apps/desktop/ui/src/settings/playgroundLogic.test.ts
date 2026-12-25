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
  RECORDED,
  changesResult,
  contextStart,
  entryRestore,
  lateResult,
  parseWeak,
  resetAll,
  resetField,
  runInputs,
  runPlan,
  entryOf,
  recordButtonText,
  recordElapsedText,
  recordingEndText,
  sourceOptions,
  stageDiff,
  sumEstimates,
  usableResult,
  variantInput,
  variantsToRun,
} from "./playgroundLogic.ts";
import { objectParticle } from "../i18n/ko/particle.ts";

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
  context: RECORDED,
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
  assert.deepEqual(experimentCounts(changedFields(start, now)), { total: 5, profile: 2, common: 2, device: 1, run: 0 });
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
  assert.deepEqual(runPlan(1, trace, null), { kind: "trace", id: "01J", from: "stt", context: true });
  assert.deepEqual(runPlan(2, trace, last), { kind: "trace", id: "01J", from: "stt", context: true });
  assert.deepEqual(runPlan(3, trace, last), { kind: "text", text: last.sttText, from: "replace", context: "01J" });
  assert.deepEqual(runPlan(4, trace, last), { kind: "text", text: last.replacedText, from: "llm", context: "01J" });
  // 앞 실행이 없으면 처음부터.
  assert.deepEqual(runPlan(4, trace, null), { kind: "trace", id: "01J", from: "stt", context: true });

  const kept = { kind: "trace" as const, id: "01K", hasAudio: false };
  assert.deepEqual(runPlan(2, kept, last), { kind: "trace", id: "01K", from: "replace", context: true });
  assert.deepEqual(runPlan(3, kept, last), { kind: "trace", id: "01K", from: "replace", context: true });
  assert.deepEqual(runPlan(4, kept, last), { kind: "text", text: last.replacedText, from: "llm", context: "01K" });

  const text = { kind: "text" as const, text: "직접 쓴 글" };
  assert.deepEqual(runPlan(1, text, null), { kind: "text", text: "직접 쓴 글", from: "replace", context: null });
  assert.deepEqual(runPlan(3, text, last), { kind: "text", text: "직접 쓴 글", from: "replace", context: null });
  assert.deepEqual(runPlan(4, text, last), { kind: "text", text: last.replacedText, from: "llm", context: null });
  // 앞 단계 글이 없으면(STT 실패 등) 그 단계부터 돌 수 없어 처음부터다.
  assert.deepEqual(runPlan(4, trace, { sttText: null, replacedText: null }), { kind: "trace", id: "01J", from: "stt", context: true });
});

test("「시작 프로필 그대로」는 (입력, 시작 프로필)마다 한 번만 돈다. 실험 값이 없으면 지금 결과를 함께 쓴다", () => {
  assert.deepEqual(variantsToRun({ startCached: false, hasExperiment: true }), ["start", "now"]);
  assert.deepEqual(variantsToRun({ startCached: false, hasExperiment: false }), ["now"]);
  assert.deepEqual(variantsToRun({ startCached: true, hasExperiment: true }), ["now"]);
});

test("호출 수 문구와 100회 넘으면 한 번 더 묻기", () => {
  const e = { llm_calls: 2, max_llm_calls: 4, stt_runs: 1, limit: 100, needs_confirmation: false };
  assert.equal(callText(e), "LLM 2회 · 음성 인식 1회");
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
  assert.equal(inputText({ kind: "trace", hasAudio: true, audioMs: 4200, stt }), "오디오 4.2초 · 구간 3개 (조용한 구간 1개 제외)");
  assert.equal(inputText({ kind: "trace", hasAudio: true, audioMs: 4200, stt: { ...stt, weak_chunks: 0 } }), "오디오 4.2초 · 구간 3개");
  assert.equal(inputText({ kind: "trace", hasAudio: true, audioMs: 4200, stt: null }), "오디오 4.2초");
  assert.equal(inputText({ kind: "trace", hasAudio: false, audioMs: 2100, stt: null }), "기록의 받아쓴 내용(보관한 오디오 없음)");
  assert.equal(inputText({ kind: "text", length: 12 }), "텍스트 12자");
});

test("실험 목록 한 줄: 바꾼 칸과 그때의 결과", () => {
  const view = { final_text: "할게요." } as PlaygroundVariantView;
  assert.equal(experimentSummary([], view), "초깃값 → 할게요.");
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
  const stt = { status: "complete", text: "받아쓴 내용", provider: "local", model: "m", chunks: 2, weak_chunks: 0, elapsed_ms: 500 };
  const replace = { text: "치환한 내용", hits: [], elapsed_ms: 1 };
  const prev = { name: "now", stt, replace, llm: { outcome: "llm" }, final_text: "옛 결과" } as unknown as PlaygroundVariantView;
  const fromLlm = { name: "now", stt: null, replace: null, llm: { outcome: "llm" }, final_text: "새 결과" } as unknown as PlaygroundVariantView;
  const merged = mergeResult(prev, fromLlm, 4);
  assert.equal(merged.stt, stt);
  assert.equal(merged.replace, replace);
  assert.equal(merged.final_text, "새 결과");
  const fromReplace = { ...fromLlm, replace: { ...replace, text: "새로 치환한 내용" } };
  const m3 = mergeResult(prev, fromReplace, 3);
  assert.equal(m3.stt, stt);
  assert.equal(m3.replace?.text, "새로 치환한 내용");
  // 처음부터 돈 결과는 그대로다(STT 를 돌지 않은 입력이면 ②는 비어 있다).
  assert.equal(mergeResult(prev, fromLlm, 1).stt, null);
  assert.equal(mergeResult(null, fromLlm, 4).stt, null);
});

test("① 맥락 칸: 지난 발화는 기록된 맥락을 켜고 끄고, 텍스트는 맥락을 가져올 지난 발화를 고른다 — 바꾸면 ③부터", () => {
  assert.equal(contextStart("trace"), RECORDED);
  assert.equal(contextStart("text"), null);
  const off: Experiment = { ...start, context: null };
  assert.deepEqual(changedFields(start, off), ["context"]);
  assert.deepEqual(experimentCounts(["context"]), { total: 1, profile: 0, common: 0, device: 0, run: 1 });
  assert.equal(counterText(experimentCounts(["context", "style"])), "실험 값 2개 · 프로필 1 · 공통 0 · 이번 실행만 1");
  assert.deepEqual(resetField(off, start, "context"), start);
  assert.equal(dirtyStage(start, off, false), 3);
  assert.equal(dirtyStage(start, { ...withFields({ language: { follows: false, value: "en" } }), context: null }, false), 2);

  const trace = { kind: "trace" as const, id: "01J", hasAudio: true };
  assert.deepEqual(runPlan(1, trace, null, null), { kind: "trace", id: "01J", from: "stt", context: false });
  assert.deepEqual(runPlan(3, trace, last, null), { kind: "text", text: last.sttText, from: "replace", context: null });
  assert.deepEqual(runPlan(4, trace, last, null), { kind: "text", text: last.replacedText, from: "llm", context: null });
  const text = { kind: "text" as const, text: "직접 쓴 글" };
  assert.deepEqual(runPlan(1, text, null, "01Z"), { kind: "text", text: "직접 쓴 글", from: "replace", context: "01Z" });
  assert.deepEqual(runPlan(4, text, last, "01Z"), { kind: "text", text: last.replacedText, from: "llm", context: "01Z" });
});

test("약한 조각 문턱은 변형마다다 — 「시작 프로필 그대로」는 늘 내장값", () => {
  const now = { ...start, weakDbfs: -40 };
  assert.equal(variantInput("start", now).weak_dbfs, null);
  assert.equal(variantInput("now", now).weak_dbfs, -40);
  const trace = { kind: "trace" as const, id: "01J", hasAudio: true };
  const [only] = runInputs({ start, now, stage: 1, source: trace, last: null, startCached: false });
  assert.deepEqual(
    only.variants.map((v) => [v.name, v.weak_dbfs]),
    [
      ["start", null],
      ["now", -40],
    ],
  );
});

test("결과를 바꾸지 않는 칸만 바뀌면 「지금」을 따로 돌리지 않는다", () => {
  assert.equal(changesResult(["output_mode"]), false);
  assert.equal(changesResult(["output_mode", "style"]), true);
  const trace = { kind: "trace" as const, id: "01J", hasAudio: false };
  const now = withFields({ output_mode: "auto" });
  const inputs = runInputs({ start, now, stage: 1, source: trace, last: null, startCached: false });
  assert.deepEqual(
    inputs.map((i) => i.variants.map((v) => v.name)),
    [["now"]],
  );
});

test("맥락을 바꾼 「지금」과 「시작 프로필 그대로」는 입력이 갈려 나눠 부르고, 호출 수는 더한다", () => {
  const trace = { kind: "trace" as const, id: "01J", hasAudio: false };
  const now = { ...start, context: null };
  const inputs = runInputs({ start, now, stage: 1, source: trace, last: null, startCached: false });
  assert.deepEqual(
    inputs.map((i) => [i.variants.map((v) => v.name), i.source]),
    [
      [["start"], { kind: "trace", id: "01J", from: "replace", context: true }],
      [["now"], { kind: "trace", id: "01J", from: "replace", context: false }],
    ],
  );
  const e = { llm_calls: 60, max_llm_calls: 60, stt_runs: 0, limit: 100, needs_confirmation: false };
  assert.deepEqual(sumEstimates([e, e]), { ...e, llm_calls: 120, max_llm_calls: 120, needs_confirmation: true });
  assert.equal(sumEstimates([e, null]), null);
  assert.equal(sumEstimates([]), null);
});

test("멈춘·실패한 결과는 「지난 실행」·「시작 결과」로 쓰지 않는다", () => {
  const view = (stt: string | null, outcome: string) =>
    ({ name: "now", stt: stt && { status: stt }, llm: { outcome } }) as unknown as PlaygroundVariantView;
  assert.equal(usableResult(view("complete", "llm")), true);
  assert.equal(usableResult(view(null, "raw")), true);
  assert.equal(usableResult(view("cancelled", "skipped")), false);
  assert.equal(usableResult(view("failed", "skipped")), false);
  assert.equal(usableResult(view(null, "cancelled")), false);
  // 쓰지 않은 결과 뒤에는 ①부터다(지난 실행이 없다).
  assert.equal(dirtyStage(null, start, false), 1);
});

test("늦게 온 결과는 누른 때의 입력·시작 프로필이 지금과 같을 때만 쓴다", () => {
  const a = { sourceKey: "t:1", startKey: "t:1|messenger" };
  assert.equal(lateResult(a, a), false);
  assert.equal(lateResult(a, { ...a, startKey: "t:1|" }), true);
  assert.equal(lateResult(a, { ...a, sourceKey: "t:2" }), true);
});

test("실험 목록 줄: 입력 소스가 같으면 값과 결과를, 다르면 값만 되돌린다", () => {
  assert.equal(entryRestore("t:1", "t:1"), "values_and_result");
  assert.equal(entryRestore("t:1", "x:글"), "values");
});

test("약한 조각 칸: 빈 값은 무시하고 범위를 넘으면 오류다", () => {
  assert.deepEqual(parseWeak(""), { kind: "empty" });
  assert.deepEqual(parseWeak("-"), { kind: "empty" });
  assert.deepEqual(parseWeak("-45"), { kind: "value", value: -45 });
  assert.deepEqual(parseWeak("0"), { kind: "value", value: 0 });
  assert.equal(parseWeak("5").kind, "error");
  assert.equal(parseWeak("-121").kind, "error");
  assert.equal(parseWeak("abc").kind, "error");
});

test("되돌리기 이름의 을/를은 받침으로 고른다", () => {
  for (const [word, particle] of [
    ["언어", "를"],
    ["스타일", "을"],
    ["모델", "을"],
    ["조용한 구간", "을"],
    ["정리 방식", "을"],
    ["공통 지침", "을"],
    ["선택 텍스트", "를"],
    ["프로필 지시문", "을"],
    ["STT", "를"],
  ] as const) {
    assert.equal(objectParticle(word), particle, word);
  }
});

test("녹음은 늘 음성 인식부터 돌고, ③·④부터는 앞 단계의 지금 글을 넘긴다", () => {
  const rec = { kind: "recording" as const, id: "7", audioMs: 2300, capped: false };
  assert.deepEqual(runPlan(1, rec, null), { kind: "recording", id: "7", context: null });
  assert.deepEqual(runPlan(2, rec, last), { kind: "recording", id: "7", context: null });
  assert.deepEqual(runPlan(3, rec, last), { kind: "text", text: last.sttText, from: "replace", context: null });
  assert.deepEqual(runPlan(4, rec, last), { kind: "text", text: last.replacedText, from: "llm", context: null });
  assert.deepEqual(runPlan(3, rec, null), { kind: "recording", id: "7", context: null });
  // 맥락을 가져올 지난 발화를 고르면 그 발화를 싣는다(텍스트와 같다).
  assert.deepEqual(runPlan(1, rec, null, "01J"), { kind: "recording", id: "7", context: "01J" });
  assert.deepEqual(runPlan(3, rec, last, "01J"), { kind: "text", text: last.sttText, from: "replace", context: "01J" });
  assert.equal(contextStart("recording"), null);
});

test("① 받은 것: 녹음", () => {
  const stt = { status: "complete", text: "", provider: null, model: null, chunks: 3, weak_chunks: 1, elapsed_ms: 620 };
  assert.equal(inputText({ kind: "recording", audioMs: null, capped: false, stt: null }), "녹음하지 않았습니다");
  assert.equal(inputText({ kind: "recording", audioMs: 2300, capped: false, stt: null }), "녹음 2.3초");
  assert.equal(inputText({ kind: "recording", audioMs: 2300, capped: false, stt }), "녹음 2.3초 · 구간 3개 (조용한 구간 1개 제외)");
  assert.equal(
    inputText({ kind: "recording", audioMs: 300000, capped: true, stt: { ...stt, weak_chunks: 0 } }),
    "녹음 300.0초 · 구간 3개 · 최대 5분을 넘어 녹음을 중지했습니다",
  );
});

test("녹음 단추와 녹음이 먼저 끝난 까닭", () => {
  assert.equal(recordButtonText(false), "녹음 후 실행");
  assert.equal(recordButtonText(true), "녹음 종료 후 실행");
  assert.equal(recordElapsedText(0), "0:00");
  assert.equal(recordElapsedText(72.6), "1:12");
  assert.equal(recordingEndText("taken_over"), "받아쓰기를 시작해 녹음을 중지하고 삭제했습니다");
  assert.equal(recordingEndText("level_preview"), "음량 확인을 시작해 녹음을 중지하고 삭제했습니다");
  assert.equal(recordingEndText("limit"), "최대 5분을 넘어 녹음을 중지했습니다");
});

test("녹음 중에는 ① 분할 단추의 다른 칸을 막고, 끝내면 다시 바꿀 수 있다", () => {
  const during = sourceOptions(true);
  assert.deepEqual(
    during.map((o) => [o.value, o.disabled != null]),
    [
      ["recording", false],
      ["trace", true],
      ["text", true],
    ],
  );
  assert.equal(during[1]?.disabled, "녹음을 종료한 뒤 변경할 수 있습니다");
  assert.ok(sourceOptions(false).every((o) => o.disabled == null));
});

test("② 칸이 결과를 바꾸는 입력인가: 녹음은 아직 녹음이 없어도 음성 인식부터다", () => {
  assert.equal(entryOf("recording", null), "stt");
  assert.equal(entryOf("recording", { kind: "recording", id: "1", audioMs: 1000, capped: false }), "stt");
  assert.equal(entryOf("trace", { kind: "trace", id: "01J", hasAudio: true }), "stt");
  assert.equal(entryOf("trace", { kind: "trace", id: "01J", hasAudio: false }), "replace");
  assert.equal(entryOf("trace", null), "replace");
  assert.equal(entryOf("text", { kind: "text", text: "글" }), "replace");
});
