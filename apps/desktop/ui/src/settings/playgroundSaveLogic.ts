import type {
  PlaygroundFields,
  PlaygroundSaveCheckInput,
  PlaygroundSaveCheckView,
  PlaygroundSaveInput,
  PlaygroundSaveRefusal,
  PlaygroundStart,
} from "../bindings.ts";
import { lookup, t } from "../i18n/index.ts";
import { profileName } from "../i18n/profileName.ts";
import { changedFields, type Experiment, FIELDS, fieldLabel, type FieldKey } from "./playgroundLogic.ts";

// 플레이그라운드 「프로필로 저장」 창(D-69, playground.md 「프로필로 저장」, 시안 「2. 프로필로 저장」)의 판단. 순수 함수이고
// `playgroundSaveLogic.test.ts` 가 시험한다. 설정 DB 에 쓰는 것은 저장 창의 저장 단추(`playgroundSave`)뿐이다.

export type SaveMode = "new" | "overwrite";

/** 저장 창의 고른 값. */
export type SaveDialog = {
  mode: SaveMode;
  /** 새 프로필 이름과, 그 이름으로 지금 만들 `id`(프로필 화면 규칙, `profileIdForName`). */
  name: string;
  id: string | null;
  /** 「모든 프로필에 적용되는 것」을 함께 쓴다. 기본 꺼짐. */
  includeCommon: boolean;
  /** 「저장 전 확인」. 기본 켬. */
  check: boolean;
};

/** 「프로필 없음」으로 시작했으면 덮어쓸 프로필이 없다. */
export function canOverwrite(profileId: string | null): boolean {
  return profileId != null && profileId !== "";
}

/** 저장 창을 열 때의 값. 새 프로필 이름은 프로필 화면의 복제와 같은 「<원래 이름> 사본」, 프로필 없음이면 「새 프로필」. */
export function openDialog(start: PlaygroundStart): SaveDialog {
  const profile = start.profiles.find((p) => p.id === start.profile_id);
  const text = t().playground.save;
  return { mode: "new", name: profile ? text.copyName(profileName(profile)) : text.newName, id: null, includeCommon: false, check: true };
}

const scopeOf = (key: FieldKey) => FIELDS.find((f) => f.key === key)!.scope;

/** 시작값과 다른 칸을 범위로 나눈다. 기기 칸과 이번 실행만 쓰는 칸(맥락)은 저장하지 않는다. */
export function savedGroups(start: Experiment, now: Experiment): { profile: FieldKey[]; common: FieldKey[]; unsaved: FieldKey[] } {
  const changed = changedFields(start, now);
  return {
    profile: changed.filter((k) => scopeOf(k) === "profile"),
    common: changed.filter((k) => scopeOf(k) === "common"),
    unsaved: changed.filter((k) => scopeOf(k) === "device" || scopeOf(k) === "run"),
  };
}

/** 칸 값의 보일 글. `labels` 는 화면의 고르기 이름(값 → 이름)이다. */
export type Labels = {
  speechModes: Record<string, string>;
  llmMethods: Record<string, string>;
  outputModes: Record<string, string>;
  languages: Record<string, string>;
  providers: Record<string, string>;
  sttDefault: string;
};

export function fieldText(key: FieldKey, f: PlaygroundFields, labels: Labels): string {
  const text = t().playground.save;
  switch (key) {
    case "stt_mode":
      return f.stt_mode ? (labels.speechModes[f.stt_mode] ?? f.stt_mode) : text.followMode;
    case "stt_provider":
      return f.stt_provider ? (labels.providers[f.stt_provider] ?? f.stt_provider) : text.followModel(labels.sttDefault);
    case "language":
      return f.language.follows ? labels.languages.follow : (labels.languages[f.language.value ?? "auto"] ?? f.language.value ?? "");
    case "llm_method":
      return f.llm_method ? (labels.llmMethods[f.llm_method] ?? f.llm_method) : text.custom((f.llm_chain ?? []).join(", "));
    case "style":
      return f.style ?? "minimal";
    case "instructions":
      return f.instructions.trim() === "" ? text.none : f.instructions;
    case "output_mode":
      return labels.outputModes[f.output_mode] ?? f.output_mode;
    default:
      return "";
  }
}

export type DiffLine = { key: FieldKey; label: string; before: string; after: string };

/** 「프로필에 들어가는 것」: 바꾼 프로필 칸의 전·후. 전은 시작 프로필의 값이다(새로 만들기도 그것을 복사한다). */
export function profileDiff(start: Experiment, now: Experiment, labels: Labels): DiffLine[] {
  return savedGroups(start, now).profile.map((key) => ({
    key,
    label: fieldLabel(key),
    before: fieldText(key, start.fields, labels),
    after: fieldText(key, now.fields, labels),
  }));
}

/** 「모든 프로필에 적용되는 것」의 줄. 빈 찾을 말은 쓰는 중이라 뺀다. */
export function commonLines(start: Experiment, now: Experiment): string[] {
  const lines: string[] = [];
  const groups = savedGroups(start, now);
  const text = t().playground.save;
  if (groups.common.includes("rules")) lines.push(now.common.rules.trim() === "" ? text.clearRules : text.rules(now.common.rules.trim()));
  for (const r of now.common.replacements_add) {
    if (r.pattern.trim() !== "") lines.push(text.replacement(r.pattern, r.to));
  }
  return lines;
}

/** 저장 단추에 보낼 값. 시작값과 해시는 실험을 시작할 때 받은 것(`start`)이다. */
export function saveInput(start: PlaygroundStart, startExp: Experiment, now: Experiment, d: SaveDialog): PlaygroundSaveInput {
  return {
    profile_id: start.profile_id,
    profile_digest: start.profile_digest,
    rules_digest: start.rules_digest,
    start: startExp.fields,
    fields: now.fields,
    start_rules: startExp.common.rules,
    common: now.common,
    include_common: d.includeCommon,
    target: d.mode === "new" ? { kind: "new", name: d.name.trim(), id: d.id ?? "" } : { kind: "overwrite" },
  };
}

/** 저장 전 확인에 보낼 값. 공통 칸은 함께 쓸 때만 변경 후에 든다(백엔드가 가른다). */
export function checkInput(now: Experiment, d: SaveDialog): PlaygroundSaveCheckInput {
  return { profile_id: now.profileId, fields: now.fields, common: now.common, include_common: d.includeCommon };
}

/** 확인 결과가 어느 값의 것인지 가를 열쇠. 저장 방식·이름은 결과를 바꾸지 않아 넣지 않는다. */
export function checkKey(now: Experiment, d: SaveDialog): string {
  return JSON.stringify(checkInput(now, d));
}

export type CheckState =
  /** 확인을 껐다. */
  | "off"
  /** 확인할 발화가 없다(저장은 막지 않는다). */
  | "nothing"
  /** 아직 돌리지 않았다. */
  | "none"
  /** 지금 값의 결과다. */
  | "fresh"
  /** 돌린 뒤 값이 바뀌었다 — 다시 확인해야 한다. */
  | "stale"
  /** 확인할 발화 수·호출 수를 읽지 못했다 — 확인을 돌릴 수 없다(끄면 저장할 수 있다). */
  | "failed";

export function checkState(state: {
  enabled: boolean;
  traces: number | null;
  done: { key: string } | null;
  key: string;
  planFailed?: boolean;
}): CheckState {
  if (!state.enabled) return "off";
  if (state.planFailed) return "failed";
  if (state.traces === 0) return "nothing";
  if (!state.done) return "none";
  return state.done.key === state.key ? "fresh" : "stale";
}

/** 덮어쓰기에 쓸 것이 없는가: 바꾼 프로필 칸이 없고 공통 칸도 쓰지 않는다(켜지 않았거나 바꾼 공통 칸이 없다). */
export function nothingToOverwrite(start: Experiment, now: Experiment, d: SaveDialog): boolean {
  if (d.mode !== "overwrite") return false;
  if (savedGroups(start, now).profile.length > 0) return false;
  return !(d.includeCommon && commonLines(start, now).length > 0);
}

/**
 * 저장 단추를 막는가. 확인이 켜져 있으면 지금 값으로 확인하기 전에는 막는다(계획을 읽지 못해 돌릴 수 없을 때도). 경고가
 * 있어도 막지 않는다. 덮어쓸 것이 없으면(`nothing`) 누르기 전에 막는다.
 */
export function saveBlocked(state: {
  check: CheckState;
  busy: boolean;
  mode: SaveMode;
  profileId: string | null;
  name: string;
  id: string | null;
  nothing?: boolean;
}): boolean {
  if (state.busy) return true;
  if (state.check === "none" || state.check === "stale" || state.check === "failed") return true;
  if (state.mode === "overwrite") return !canOverwrite(state.profileId) || state.nothing === true;
  return state.name.trim() === "" || !state.id;
}

const pct = (hits: number, total: number) => (total > 0 ? `${Math.round((hits / total) * 100)}%` : "—");

export type Chip = { tone: "ok" | "warn" | "muted"; text: string };

/** 확인 결과 칩: `prompt propose` 의 회귀 확인과 같은 항목(답변·요약, 영어 용어 정확도, 말투 등급 유지, 출력 검사 걸림). */
export function checkChips(view: PlaygroundSaveCheckView): Chip[] {
  const { before: b, after: a } = view;
  const warned = (code: string) => view.warnings.some((w) => w.code === code);
  const tone = (bad: boolean): Chip["tone"] => (bad ? "warn" : "ok");
  const text = t().playground.save;
  return [
    { tone: tone(warned("answers_increased")), text: text.answers(b.answer_suspects, a.answer_suspects) },
    { tone: tone(warned("term_accuracy_dropped")), text: text.terms(pct(b.term_hits, b.term_total), pct(a.term_hits, a.term_total)) },
    { tone: tone(a.tone_pairs > 0 && b.tone_pairs > 0 && a.tone_same / a.tone_pairs < b.tone_same / b.tone_pairs), text: text.tone(pct(b.tone_same, b.tone_pairs), pct(a.tone_same, a.tone_pairs)) },
    { tone: a.guard_rejections > b.guard_rejections ? "warn" : "muted", text: text.guard(b.guard_rejections, a.guard_rejections) },
  ];
}

/** 확인 결과의 경고 문장(경고가 있어도 저장할 수 있다). */
export function warningText(view: PlaygroundSaveCheckView): string | null {
  if (view.warnings.length === 0) return null;
  const names = t().playground.save.warnings;
  return view.warnings.map((w) => lookup(names, w.code) ?? w.code).join(" · ");
}

/** 거부 까닭의 문구. 프로필과 공통 지침을 구별한다(무엇이 그사이 바뀌었나). */
export function refusalText(reason: PlaygroundSaveRefusal, name: string): string {
  const text = t().playground.save.refusals;
  return reason === "profile_changed" ? text.profile_changed(name) : text[reason];
}

/** 저장 전 확인 줄의 설명. 발화가 없으면 확인할 수 없다고, 계획을 읽지 못했으면(`error`) 그 까닭과 끄면 저장할 수 있다고 보인다. */
export function checkPlanText(plan: { traces: number; estimate: { llm_calls: number } } | null, error?: string | null): string {
  const text = t().playground.save;
  if (error) return text.planError(error.replace(/\.\s*$/, ""));
  if (!plan) return text.planCounting;
  if (plan.traces === 0) return text.planNoTraces;
  return text.plan(plan.traces, plan.estimate.llm_calls);
}
