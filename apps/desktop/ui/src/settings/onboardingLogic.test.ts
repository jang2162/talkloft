// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { ModelStatus, Readiness, Todo, TodoItem } from "../bindings.ts";
import { downloadThenNext, modelNextAction, nextOutcome, stepMark, tryElsewhereResult } from "./onboardingLogic.ts";

const todo = (item: TodoItem, step: Todo["step"]): Todo => ({ item, step, route: null });
const ready: Readiness = { ready: true, todos: [] };
const noAccessibility: Readiness = { ready: false, todos: [todo({ kind: "accessibility_missing" }, "permissions")] };
const noModel: Readiness = { ready: false, todos: [todo({ kind: "model_missing", model: "qwen3-asr-1.7b" }, "model")] };
const downloading: Readiness = { ready: false, todos: [todo({ kind: "model_downloading", percent: 40 }, "model")] };

test("아무것도 안 하고 「다음」: 권한·모델·마이크·연습·해 보기는 건너뜀으로 남는다", () => {
  assert.equal(nextOutcome("permissions", { recorded: null, readiness: noAccessibility, succeeded: false }), "skipped");
  assert.equal(nextOutcome("model", { recorded: null, readiness: noModel, succeeded: false }), "skipped");
  assert.equal(nextOutcome("microphone", { recorded: null, readiness: ready, succeeded: false }), "skipped");
  assert.equal(nextOutcome("practice", { recorded: null, readiness: ready, succeeded: false }), "skipped");
  assert.equal(nextOutcome("try_elsewhere", { recorded: null, readiness: ready, succeeded: false }), "skipped");
});

test("준비 상태를 모르면 권한·모델을 마쳤다고 하지 않는다", () => {
  assert.equal(nextOutcome("permissions", { recorded: null, readiness: null, succeeded: false }), "skipped");
  assert.equal(nextOutcome("model", { recorded: null, readiness: null, succeeded: false }), "skipped");
});

test("실제로 끝난 단계는 마침: 권한이 켜졌고, 모델이 있거나 받는 중이고, 단계가 해낸 것을 알렸다", () => {
  assert.equal(nextOutcome("permissions", { recorded: null, readiness: ready, succeeded: false }), "done");
  assert.equal(nextOutcome("model", { recorded: null, readiness: ready, succeeded: false }), "done");
  assert.equal(nextOutcome("model", { recorded: null, readiness: downloading, succeeded: false }), "done");
  // 「받고 다음으로」가 받기를 시작했다. 준비 상태는 아직 「받아야 함」일 수 있다.
  assert.equal(nextOutcome("model", { recorded: null, readiness: noModel, succeeded: true }), "done");
  assert.equal(nextOutcome("microphone", { recorded: null, readiness: ready, succeeded: true }), "done");
  assert.equal(nextOutcome("practice", { recorded: null, readiness: ready, succeeded: true }), "done");
  assert.equal(nextOutcome("try_elsewhere", { recorded: null, readiness: ready, succeeded: true }), "done");
});

test("읽기·고르기 단계는 지금 값을 받아들이는 것이라 「다음」이 마침이다", () => {
  for (const step of ["intro", "llm", "profiles", "updates"] as const) {
    assert.equal(nextOutcome(step, { recorded: null, readiness: null, succeeded: false }), "done");
  }
});

test("이미 마친 단계에 돌아와 「다음」만 눌러도 마침을 건너뜀으로 덮지 않는다", () => {
  assert.equal(nextOutcome("practice", { recorded: "done", readiness: ready, succeeded: false }), "done");
  assert.equal(nextOutcome("practice", { recorded: "skipped", readiness: ready, succeeded: false }), "skipped");
});

test("단계 목록 표시: 지금 단계가 기록보다 앞서고, 기록 없는 단계는 할 일", () => {
  assert.equal(stepMark("model", "model", "done", ready), "current");
  assert.equal(stepMark("intro", "model", "done", ready), "done");
  assert.equal(stepMark("permissions", "model", "skipped", ready), "skipped");
  assert.equal(stepMark("practice", "model", null, ready), "todo");
});

test("단계 목록 표시: 마침으로 기록했어도 권한·모델이 지금 빠져 있으면 체크하지 않는다", () => {
  assert.equal(stepMark("permissions", "llm", "done", noAccessibility), "skipped");
  assert.equal(stepMark("model", "llm", "done", noModel), "skipped");
  assert.equal(stepMark("model", "llm", "done", downloading), "pending");
  assert.equal(stepMark("model", "llm", "done", { ready: false, todos: [todo({ kind: "model_loading" }, "model")] }), "pending");
  assert.equal(stepMark("model", "llm", "done", ready), "done");
  // 준비 상태를 아직 읽지 않았으면 기록대로.
  assert.equal(stepMark("model", "llm", "done", null), "done");
  // 사람이 건너뛴 단계는 받는 중이어도 건너뜀이다.
  assert.equal(stepMark("model", "llm", "skipped", downloading), "skipped");
});

const status = (file: ModelStatus["file"], model = true): ModelStatus => ({
  provider: "local",
  model: model ? { id: "qwen3-asr-1.7b", name: "Qwen3-ASR-1.7B", size_bytes: 2_000_000_000, quant: "q8_0", license: "Apache-2.0" } : null,
  file,
  meets_spec: true,
  low_spec_alternative: null,
  disk_free_bytes: null,
});

test("모델 단계의 주 단추: 받을 것이 있으면 「받고 다음으로」, 받았거나 받는 중이거나 받을 수 없으면 「다음」", () => {
  assert.equal(modelNextAction(status({ state: "missing" }), false), "download_and_next");
  assert.equal(modelNextAction(status({ state: "partial", bytes: 10 }), false), "download_and_next");
  assert.equal(modelNextAction(status({ state: "unverified" }), false), "download_and_next");
  assert.equal(modelNextAction(status({ state: "ready" }), false), "next");
  assert.equal(modelNextAction(status({ state: "missing" }), true), "next");
  assert.equal(modelNextAction(status({ state: "external", exists: true }, false), false), "next");
  assert.equal(modelNextAction(status({ state: "invalid", problem: { kind: "no_model" } }), false), "next");
  assert.equal(modelNextAction(null, false), "next");
});

test("해 보기 결과: 다른 앱에 들어감·자기 창에 들어감·클립보드에만 남음·확인 못 함을 가른다", () => {
  assert.equal(tryElsewhereResult("inserted", false), "inserted");
  assert.equal(tryElsewhereResult("inserted", true), "own_window");
  assert.equal(tryElsewhereResult("clipboard_only", false), "clipboard_only");
  assert.equal(tryElsewhereResult("insert_unconfirmed", false), "unconfirmed");
  assert.equal(tryElsewhereResult("insert_unconfirmed", true), "own_window");
  for (const s of ["cancelled", "failed", "empty"]) assert.equal(tryElsewhereResult(s, false), null);
});

test("「받고 다음으로」: 다른 파일을 받는 중이라 시작하지 못하면 넘어가지 않고 까닭을 남긴다", async () => {
  const asked: boolean[] = [];
  const errors: string[] = [];
  let moved = 0;
  const went = await downloadThenNext(
    async (busyIsError) => {
      asked.push(busyIsError);
      return { status: "error", error: "model_download_busy" };
    },
    (e) => errors.push(e),
    async () => void moved++,
  );
  assert.equal(went, false);
  // 바쁨을 오류로 받아야 「시작하지 않았는데 Ok」가 되지 않는다.
  assert.deepEqual(asked, [true]);
  assert.deepEqual(errors, ["model_download_busy"]);
  assert.equal(moved, 0);
});

test("「받고 다음으로」: 받기를 시작했으면 넘어간다", async () => {
  let moved = 0;
  const went = await downloadThenNext(
    async () => ({ status: "ok" }),
    () => assert.fail("까닭이 없어야 한다"),
    async () => void moved++,
  );
  assert.equal(went, true);
  assert.equal(moved, 1);
});
