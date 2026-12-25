// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { PlaygroundFields, PlaygroundSaveCheckView, PlaygroundStart } from "../bindings.ts";
import { type Experiment, RECORDED } from "./playgroundLogic.ts";
import {
  canOverwrite,
  checkChips,
  checkInput,
  checkKey,
  checkPlanText,
  checkState,
  commonLines,
  type Labels,
  nothingToOverwrite,
  openDialog,
  profileDiff,
  refusalText,
  type SaveDialog,
  saveBlocked,
  saveInput,
  savedGroups,
  warningText,
} from "./playgroundSaveLogic.ts";

const fields: PlaygroundFields = {
  stt_mode: null,
  stt_provider: null,
  language: { follows: true, value: null },
  llm_method: "follow",
  llm_chain: null,
  style: "polished",
  instructions: "메신저 대화체.",
  output_mode: "auto",
};

const startExp: Experiment = {
  profileId: "messenger",
  fields,
  common: { rules: "- 원래 지침", replacements_add: [] },
  weakDbfs: -60,
  context: RECORDED,
};

const start: PlaygroundStart = {
  profile_id: "messenger",
  fields,
  common: startExp.common,
  weak_dbfs: -60,
  profiles: [{ id: "messenger", name: "메신저" }],
  default_profile: "messenger",
  styles: ["minimal", "polished", "casual"],
  stt_providers: [],
  stt_default: "local",
  stt_default_mode: "local",
  stt_default_language: null,
  dictionary_rules: 1,
  examples: 0,
  profile_digest: "sha256:p",
  rules_digest: "sha256:r",
};

const labels: Labels = {
  speechModes: { local: "이 기기만" },
  llmMethods: { follow: "기본 설정 사용", off: "정리 안 함" },
  outputModes: { auto: "바로 입력", preview: "미리보기" },
  languages: { follow: "기본 설정 사용", ko: "한국어", auto: "자동 감지" },
  providers: {},
  sttDefault: "local",
};

const now: Experiment = {
  ...startExp,
  fields: { ...fields, style: "casual", instructions: "메신저 대화체. 종결 어미는 말한 그대로 둔다." },
  common: { rules: "- 군소리는 지운다.", replacements_add: [{ pattern: "타우리", to: "Tauri" }, { pattern: " ", to: "" }] },
  weakDbfs: -50,
  context: null,
};

const dialog: SaveDialog = { mode: "new", name: "메신저 대화체", id: "mesinjeo_daehwache", includeCommon: false, check: true };

test("저장 창은 새 프로필로 만들기·공통 꺼짐·확인 켬으로 연다. 「프로필 없음」이면 덮어쓸 수 없다", () => {
  assert.deepEqual(openDialog(start), { mode: "new", name: "메신저 사본", id: null, includeCommon: false, check: true });
  assert.equal(openDialog({ ...start, profile_id: null }).name, "새 프로필");
  assert.equal(canOverwrite("messenger"), true);
  assert.equal(canOverwrite(null), false);
});

test("바꾼 칸을 프로필·공통·저장하지 않는 것(기기 칸·맥락 칸)으로 나눈다", () => {
  assert.deepEqual(savedGroups(startExp, now), {
    profile: ["style", "instructions"],
    common: ["replacements", "rules"],
    unsaved: ["context", "weak_dbfs"],
  });
});

test("「프로필에 들어가는 것」은 바꾼 프로필 칸의 전·후다", () => {
  assert.deepEqual(profileDiff(startExp, now, labels), [
    { key: "style", label: "스타일", before: "polished", after: "casual" },
    { key: "instructions", label: "지시문", before: "메신저 대화체.", after: "메신저 대화체. 종결 어미는 말한 그대로 둔다." },
  ]);
  const lang = { ...startExp, fields: { ...fields, language: { follows: false, value: "ko" }, instructions: "" } };
  assert.deepEqual(
    profileDiff(startExp, lang, labels).map((l) => [l.before, l.after]),
    [
      ["기본 설정 사용", "한국어"],
      ["메신저 대화체.", "없음"],
    ],
  );
  assert.deepEqual(commonLines(startExp, now), ["공통 지침: - 군소리는 지운다.", "사전 치환: 타우리 → Tauri"]);
});

test("저장 단추가 보내는 값에는 기기 칸·맥락 칸이 없고, 시작값과 해시는 실험을 시작할 때 받은 것이다", () => {
  const input = saveInput(start, startExp, now, dialog);
  assert.deepEqual(input, {
    profile_id: "messenger",
    profile_digest: "sha256:p",
    rules_digest: "sha256:r",
    start: fields,
    fields: now.fields,
    start_rules: "- 원래 지침",
    common: now.common,
    include_common: false,
    target: { kind: "new", name: "메신저 대화체", id: "mesinjeo_daehwache" },
  });
  assert.ok(!("weak_dbfs" in input) && !("context" in input));
  assert.deepEqual(saveInput(start, startExp, now, { ...dialog, mode: "overwrite" }).target, { kind: "overwrite" });
});

test("확인 결과는 그 값의 것이다 — 값이 바뀌면 「다시 확인해야 함」이고 저장 단추를 막는다", () => {
  const key = checkKey(now, dialog);
  assert.equal(checkState({ enabled: true, traces: 20, done: null, key }), "none");
  assert.equal(checkState({ enabled: true, traces: 20, done: { key }, key }), "fresh");
  const changed = { ...now, fields: { ...now.fields, style: "minimal" } };
  assert.equal(checkState({ enabled: true, traces: 20, done: { key }, key: checkKey(changed, dialog) }), "stale");
  // 공통 칸을 켜고 끄는 것도 확인 결과를 바꾼다. 저장 방식·이름은 바꾸지 않는다.
  assert.notEqual(checkKey(now, { ...dialog, includeCommon: true }), key);
  assert.equal(checkKey(now, { ...dialog, mode: "overwrite", name: "x" }), key);
  assert.equal(checkState({ enabled: false, traces: 20, done: null, key }), "off");
  assert.equal(checkState({ enabled: true, traces: 0, done: null, key }), "nothing");

  const base = { busy: false, mode: "new" as const, profileId: "messenger", name: "메신저 대화체", id: "x" };
  assert.equal(saveBlocked({ ...base, check: "none" }), true);
  assert.equal(saveBlocked({ ...base, check: "stale" }), true);
  assert.equal(saveBlocked({ ...base, check: "fresh" }), false);
  assert.equal(saveBlocked({ ...base, check: "off" }), false, "확인을 끄면 바로 저장할 수 있다");
  assert.equal(saveBlocked({ ...base, check: "nothing" }), false, "확인할 발화가 없어도 저장은 막지 않는다");
  assert.equal(saveBlocked({ ...base, check: "off", name: " " }), true);
  assert.equal(saveBlocked({ ...base, check: "off", id: null }), true, "ID 를 만들기 전에는 막는다");
  assert.equal(saveBlocked({ ...base, check: "off", mode: "overwrite", profileId: null }), true);
  assert.equal(saveBlocked({ ...base, check: "off", busy: true }), true);
  assert.deepEqual(checkInput(now, dialog), {
    profile_id: "messenger",
    fields: now.fields,
    common: now.common,
    include_common: false,
  });
});

const metrics = { runs: 20, llm: 20, raw: 0, responses: 20, guard_rejections: 0, answer_suspects: 0, tone_same: 18, tone_pairs: 20, term_hits: 9, term_total: 10 };

test("확인 결과는 `prompt propose` 의 회귀 확인 항목으로 보이고, 경고가 있어도 저장을 막지 않는다", () => {
  const view: PlaygroundSaveCheckView = {
    traces: 20,
    before: metrics,
    after: { ...metrics, answer_suspects: 1, guard_rejections: 1, term_hits: 8 },
    warnings: [
      { code: "answers_increased", message: "" },
      { code: "term_accuracy_dropped", message: "" },
    ],
    run_id: "r",
    file: null,
  };
  assert.deepEqual(checkChips(view), [
    { tone: "warn", text: "답변·요약 0 → 1" },
    { tone: "warn", text: "영어 용어 90% → 80%" },
    { tone: "ok", text: "말투 유지 90% → 90%" },
    { tone: "warn", text: "출력 검사 실패 0 → 1" },
  ]);
  assert.equal(warningText(view), "답변·요약으로 보이는 결과가 늘었습니다 · 영어 용어 정확도가 떨어졌습니다");
  assert.equal(warningText({ ...view, warnings: [] }), null);
  assert.equal(checkPlanText({ traces: 0, estimate: { llm_calls: 0 } }), "이 프로필로 받아쓴 기록이 없어 확인할 수 없습니다. 그래도 저장할 수 있습니다.");
  assert.equal(checkPlanText({ traces: 20, estimate: { llm_calls: 40 } }), "최근 받아쓰기 20개 · LLM 40회 · 변경 전후를 비교합니다");
});

test("거부 문구는 무엇이 바뀌었는지(프로필·공통 지침)를 구별한다", () => {
  assert.match(refusalText("profile_changed", "메신저"), /메신저 프로필이 다른 곳에서 변경되어/);
  assert.match(refusalText("rules_changed", "메신저"), /공통 지침이 다른 곳에서 변경되어/);
  assert.notEqual(refusalText("profile_changed", "메신저"), refusalText("rules_changed", "메신저"));
  assert.match(refusalText("no_profile", ""), /덮어쓸 프로필이 없습니다/);
});

test("확인 계획을 읽지 못하면 그 줄에 오류를 보이고, 확인을 켠 채로는 막되 끄면 저장할 수 있다고 알린다", () => {
  const key = checkKey(now, dialog);
  assert.equal(checkState({ enabled: true, traces: null, done: null, key, planFailed: true }), "failed");
  assert.equal(checkState({ enabled: false, traces: null, done: null, key, planFailed: true }), "off", "확인을 끄면 계획 오류는 상관없다");
  const base = { busy: false, mode: "new" as const, profileId: "messenger", name: "메신저 대화체", id: "x" };
  assert.equal(saveBlocked({ ...base, check: "failed" }), true);
  assert.equal(
    checkPlanText(null, "기록 DB 를 열지 못했어요."),
    "기록 DB 를 열지 못했어요. 확인을 끄면 저장할 수 있습니다.",
  );
  assert.equal(checkPlanText(null, "기록을 읽거나 저장하지 못했습니다"), "기록을 읽거나 저장하지 못했습니다. 확인을 끄면 저장할 수 있습니다.");
  assert.equal(checkPlanText(null), "호출 수 계산 중");
});

test("덮어쓰기에 쓸 것이 없으면(바꾼 프로필 칸 없음, 공통 칸도 쓰지 않음) 저장 단추를 미리 막는다", () => {
  const overwrite = { ...dialog, mode: "overwrite" as const };
  const onlyCommon = { ...startExp, common: now.common };
  assert.equal(nothingToOverwrite(startExp, startExp, overwrite), true);
  assert.equal(nothingToOverwrite(startExp, onlyCommon, overwrite), true, "공통 칸을 켜지 않았으면 쓸 것이 없다");
  assert.equal(nothingToOverwrite(startExp, onlyCommon, { ...overwrite, includeCommon: true }), false);
  assert.equal(nothingToOverwrite(startExp, startExp, { ...overwrite, includeCommon: true }), true, "켰어도 바꾼 공통 칸이 없으면 쓸 것이 없다");
  assert.equal(nothingToOverwrite(startExp, now, overwrite), false);
  assert.equal(nothingToOverwrite(startExp, startExp, dialog), false, "새로 만들기는 그대로 복사해도 쓴다");
  const base = { busy: false, mode: "overwrite" as const, profileId: "messenger", name: "", id: null, check: "off" as const };
  assert.equal(saveBlocked(base), false);
  assert.equal(saveBlocked({ ...base, nothing: true }), true);
  assert.match(refusalText("nothing", "메신저"), /다른 항목이 없습니다/);
});
