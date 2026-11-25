import type {
  PlaygroundCommon,
  PlaygroundEstimate,
  PlaygroundFields,
  PlaygroundRunInput,
  PlaygroundSourceInput,
  PlaygroundSttView,
  PlaygroundVariantInput,
  PlaygroundVariantView,
} from "../bindings.ts";
import { type DiffPart, wordDiff } from "../preview/view.ts";

// 플레이그라운드 화면(D-69, playground.md 「데스크톱 화면」)의 판단. 순수 함수이고 `playgroundLogic.test.ts` 가 시험한다.
// 실험 값은 설정 DB 에 쓰지 않는다 — 이 파일의 값은 화면이 들고만 있다.

/** 노드 번호: ① 입력 ② 음성 인식 ③ 사전 치환 ④ LLM 정리 ⑤ 검사·결과. */
export type Stage = 1 | 2 | 3 | 4 | 5;

/** 화면의 실험 값 한 벌. 시작값(시작 프로필의 지금 저장된 값)과 같은 모양이다. */
export type Experiment = {
  /** `null` 은 프로필 없음. */
  profileId: string | null;
  fields: PlaygroundFields;
  common: PlaygroundCommon;
  /** 약한 조각 문턱(dBFS, 기기 칸). */
  weakDbfs: number;
  /**
   * ① 선택 텍스트 맥락. 지난 발화면 {@link RECORDED}(기록된 맥락을 실음) 또는 `null`(뺌), 텍스트면 맥락을 가져올 지난 발화
   * ID 또는 `null`(없음). 실행에만 쓰는 값이라 프로필로 저장하지 않는다(작업 B).
   */
  context: string | null;
};

/** 지난 발화의 기록된 맥락을 싣는다. */
export const RECORDED = "recorded";

/** 약한 조각 문턱의 내장값(D-67). 「시작 프로필 그대로」는 늘 이 값으로 자른다. */
export const BUILT_IN_WEAK_DBFS = -60;

/** 입력 소스 종류(① 분할 단추). */
export type SourceKind = "trace" | "text" | "recording";

/** 맥락 칸의 시작값: 지난 발화는 기록된 대로, 텍스트·녹음은 없음(D-69 표). */
export function contextStart(kind: SourceKind): string | null {
  return kind === "trace" ? RECORDED : null;
}

export type FieldKey =
  | "stt_mode"
  | "stt_provider"
  | "language"
  | "weak_dbfs"
  | "context"
  | "replacements"
  | "llm_method"
  | "style"
  | "instructions"
  | "rules"
  | "output_mode";

/** `run` 은 이번 실행에만 쓰는 칸(① 선택 텍스트 맥락)이다 — 범위 표시를 달지 않는다. */
export type Scope = "profile" | "common" | "device" | "run";

/**
 * 칸마다 놓인 노드·범위·이름. 범위 표시는 「공통」·「기기」 칸에만 단다(D-69). 입력 방식(⑤)은 결과를 바꾸지 않아 다시 돌리기의
 * 시작점이 아니다(`rerun: false`). `from` 은 노드와 다른 다시 돌리기 시작점이다 — 맥락은 ①에 있지만 받아쓴 글은 그대로라
 * ③ 사전 치환부터 다시 돈다.
 */
export const FIELDS: { key: FieldKey; stage: Stage; scope: Scope; label: string; rerun: boolean; from?: Stage }[] = [
  { key: "context", stage: 1, scope: "run", label: "선택 텍스트 맥락", rerun: true, from: 3 },
  { key: "stt_mode", stage: 2, scope: "profile", label: "STT 방식", rerun: true },
  { key: "stt_provider", stage: 2, scope: "profile", label: "모델", rerun: true },
  { key: "language", stage: 2, scope: "profile", label: "언어", rerun: true },
  { key: "weak_dbfs", stage: 2, scope: "device", label: "약한 조각", rerun: true },
  { key: "replacements", stage: 3, scope: "common", label: "실험용 치환", rerun: true },
  { key: "llm_method", stage: 4, scope: "profile", label: "정리 방식", rerun: true },
  { key: "style", stage: 4, scope: "profile", label: "스타일", rerun: true },
  { key: "instructions", stage: 4, scope: "profile", label: "지시문", rerun: true },
  { key: "rules", stage: 4, scope: "common", label: "공통 지침", rerun: true },
  { key: "output_mode", stage: 5, scope: "profile", label: "입력 방식", rerun: false },
];

const fieldOf = (key: FieldKey) => FIELDS.find((f) => f.key === key)!;

/** 칸이 놓인 노드. */
export const stageOf = (key: FieldKey): Stage => fieldOf(key).stage;

/** 빈 찾을 말은 쓰는 중인 칸이라 값이 아니다(백엔드도 빼고 쓴다). */
const replacements = (c: PlaygroundCommon) => c.replacements_add.filter((r) => r.pattern.trim() !== "");

function same(a: unknown, b: unknown): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

function valueOf(e: Experiment, key: FieldKey): unknown {
  switch (key) {
    case "weak_dbfs":
      return e.weakDbfs;
    case "context":
      return e.context;
    case "replacements":
      return replacements(e.common);
    case "rules":
      return e.common.rules;
    case "llm_method":
      return [e.fields.llm_method, e.fields.llm_chain];
    default:
      return e.fields[key];
  }
}

/** `a` 와 다른 칸(표 순서). */
export function changedFields(a: Experiment, b: Experiment): FieldKey[] {
  return FIELDS.filter((f) => !same(valueOf(a, f.key), valueOf(b, f.key))).map((f) => f.key);
}

export type Counts = { total: number; profile: number; common: number; device: number; run: number };

export function experimentCounts(changed: FieldKey[]): Counts {
  const count = (scope: Scope) => changed.filter((k) => fieldOf(k).scope === scope).length;
  return {
    total: changed.length,
    profile: count("profile"),
    common: count("common"),
    device: count("device"),
    run: count("run"),
  };
}

/**
 * 위 줄의 「실험 값 N개 · 프로필 a · 공통 b」. 기기 칸과 이번 실행에만 쓰는 칸(맥락)은 있을 때만 붙인다(원본 문구에 없는
 * 범위라 작성자 판단 — 붙이지 않으면 수가 맞지 않는다).
 */
export function counterText(c: Counts): string {
  if (c.total === 0) return "실험 값 없음";
  const device = c.device > 0 ? ` · 기기 ${c.device}` : "";
  const run = c.run > 0 ? ` · 이번 실행만 ${c.run}` : "";
  return `실험 값 ${c.total}개 · 프로필 ${c.profile} · 공통 ${c.common}${device}${run}`;
}

/** 결과를 바꾸는 실험 값이 있는가. 입력 방식(⑤)만 바꿨으면 「지금」을 따로 돌리지 않는다(같은 설정을 두 번 부른다). */
export function changesResult(changed: FieldKey[]): boolean {
  return changed.some((k) => fieldOf(k).rerun);
}

/** 칸 하나를 시작값으로. */
export function resetField(now: Experiment, start: Experiment, key: FieldKey): Experiment {
  switch (key) {
    case "weak_dbfs":
      return { ...now, weakDbfs: start.weakDbfs };
    case "context":
      return { ...now, context: start.context };
    case "replacements":
      return { ...now, common: { ...now.common, replacements_add: start.common.replacements_add } };
    case "rules":
      return { ...now, common: { ...now.common, rules: start.common.rules } };
    case "llm_method":
      return { ...now, fields: { ...now.fields, llm_method: start.fields.llm_method, llm_chain: start.fields.llm_chain } };
    default:
      return { ...now, fields: { ...now.fields, [key]: start.fields[key] } };
  }
}

/** 「모두 시작값으로」. 새 값이다(화면이 같은 참조를 고치지 않게). */
export function resetAll(start: Experiment): Experiment {
  return structuredClone(start);
}

/**
 * 다시 돌릴 첫 단계: 지난 실행(`ran`) 뒤 바뀐 칸 중 가장 앞 단계. 이 단계와 그 뒤 노드가 「다시 돌려야 함」이다. 돌린 적이
 * 없거나 입력 소스·시작 프로필이 바뀌었으면 ①부터, 바뀐 것이 없으면 `null`. STT 를 돌지 않는 입력(`entry` 가 `replace`)에서는
 * ② 칸이 결과를 바꾸지 않는다 — 화면이 그 칸을 흐리게 하고 이유를 보인다.
 */
export function dirtyStage(
  ran: Experiment | null,
  now: Experiment,
  sourceChanged: boolean,
  entry: "stt" | "replace" = "stt",
): Stage | null {
  if (!ran || sourceChanged || ran.profileId !== now.profileId) return 1;
  const stages = changedFields(ran, now)
    .map(fieldOf)
    .filter((f) => f.rerun && (entry === "stt" || f.stage !== 2))
    .map((f) => f.from ?? f.stage);
  return stages.length ? (Math.min(...stages) as Stage) : null;
}

/**
 * 지금 입력 소스. 지난 발화는 보관 오디오가 있으면 음성 인식부터 돈다. 녹음(D-69)은 화면에서 녹음해 메모리에 둔 것(`id`)이고
 * 늘 음성 인식부터 돈다.
 */
export type Source =
  | { kind: "trace"; id: string; hasAudio: boolean }
  | { kind: "text"; text: string }
  | { kind: "recording"; id: string; audioMs: number; capped: boolean };

/**
 * ② 칸이 결과를 바꾸는 입력인가(`stt`). 녹음 소스는 아직 녹음이 없어도 음성 인식부터 돌 입력이다 — 녹음 전에 ②를 흐리고
 * 「결과를 바꾸지 않아요」라고 하면 틀린 안내다.
 */
export function entryOf(kind: SourceKind, source: Source | null): "stt" | "replace" {
  return kind === "recording" || (source != null && fromStt(source)) ? "stt" : "replace";
}

/** 음성 인식부터 도는 입력인가(보관 오디오가 있는 지난 발화, 녹음). */
export function fromStt(source: Source): boolean {
  return source.kind === "recording" || (source.kind === "trace" && source.hasAudio);
}

/** 지난 실행의 단계별 글: ② 받아쓴 글, ③ 바꾼 글. 앞 단계부터 다시 돌 때 넘긴다. */
export type LastTexts = { sttText: string | null; replacedText: string | null };

/**
 * 이번에 서비스에 넘길 입력. 가장 앞 바뀐 단계부터 돈다(D-69 「입력」): ②까지는 처음부터, ③은 ②의 지금 글을 사전 치환부터,
 * ④는 ③의 지금 글을 LLM 입력으로. 넘길 앞 단계 글이 없으면 처음부터다. `context` 는 ① 맥락 칸의 값이다(지난 발화는
 * {@link RECORDED} 면 기록된 맥락을 싣고 `null` 이면 뺀다, 텍스트는 맥락을 가져올 지난 발화).
 */
export function runPlan(
  stage: Stage,
  source: Source,
  last: LastTexts | null,
  contextValue: string | null = source.kind === "trace" ? RECORDED : null,
): PlaygroundSourceInput {
  const keep = contextValue === RECORDED;
  const first: PlaygroundSourceInput =
    source.kind === "trace"
      ? { kind: "trace", id: source.id, from: source.hasAudio ? "stt" : "replace", context: keep }
      : source.kind === "recording"
        ? { kind: "recording", id: source.id, context: contextValue }
        : { kind: "text", text: source.text, from: "replace", context: contextValue };
  const context = source.kind === "trace" ? (keep ? source.id : null) : contextValue;
  if (stage >= 4 && last?.replacedText != null) {
    return { kind: "text", text: last.replacedText, from: "llm", context };
  }
  if (stage === 3 && fromStt(source) && last?.sttText != null) {
    return { kind: "text", text: last.sttText, from: "replace", context };
  }
  return first;
}

/** 이번에 돌 변형. 「시작 프로필 그대로」는 (입력, 시작 프로필)마다 한 번이고, 실험 값이 없으면 「지금」 결과를 함께 쓴다. */
export function variantsToRun(state: { startCached: boolean; hasExperiment: boolean }): ("start" | "now")[] {
  return !state.startCached && state.hasExperiment ? ["start", "now"] : ["now"];
}

/** 변형 하나. 약한 조각 문턱은 변형마다다 — 「시작 프로필 그대로」는 늘 내장값(`null`)으로 자른다. */
export function variantInput(name: "start" | "now", e: Experiment): PlaygroundVariantInput {
  return {
    name,
    profile_id: e.profileId,
    fields: e.fields,
    common: e.common,
    weak_dbfs: name === "start" ? null : e.weakDbfs,
  };
}

/**
 * 이번에 부를 실행들. 「시작 프로필 그대로」는 처음부터 시작 맥락으로 돈다 — 맥락 칸을 바꿔 「지금」과 입력이 갈리면 두 번에
 * 나눠 부른다(맥락은 변형이 아니라 입력의 값이다).
 */
export function runInputs(state: {
  start: Experiment;
  now: Experiment;
  stage: Stage;
  source: Source;
  last: LastTexts | null;
  startCached: boolean;
}): PlaygroundRunInput[] {
  const { start, now, stage, source, last } = state;
  const names = variantsToRun({ startCached: state.startCached, hasExperiment: changesResult(changedFields(start, now)) });
  const nowSource = runPlan(stage, source, last, now.context);
  if (!names.includes("start")) return [{ variants: [variantInput("now", now)], source: nowSource }];
  const startSource = runPlan(1, source, null, start.context);
  if (same(startSource, nowSource)) {
    return [{ variants: [variantInput("start", start), variantInput("now", now)], source: nowSource }];
  }
  return [
    { variants: [variantInput("start", start)], source: startSource },
    { variants: [variantInput("now", now)], source: nowSource },
  ];
}

/** 나눠 부르는 실행들의 호출 수 합. 하나라도 아직 모르면 `null`. */
export function sumEstimates(list: (PlaygroundEstimate | null)[]): PlaygroundEstimate | null {
  if (list.length === 0 || list.some((e) => e == null)) return null;
  const all = list as PlaygroundEstimate[];
  const llm = all.reduce((n, e) => n + e.llm_calls, 0);
  const limit = all[0].limit;
  return {
    llm_calls: llm,
    max_llm_calls: all.reduce((n, e) => n + e.max_llm_calls, 0),
    stt_runs: all.reduce((n, e) => n + e.stt_runs, 0),
    limit,
    needs_confirmation: all.some((e) => e.needs_confirmation) || llm > limit,
  };
}

/**
 * 「지난 실행」·「시작 결과」로 쓸 수 있는 결과인가. STT 가 끝까지 받아쓰지 못했거나(받아쓰기가 이겨 멈춤·실패) LLM 이
 * 멈췄으면 쓰지 않는다 — 그 결과의 앞 단계 글을 다음 실행에 넘기면 잘린 글로 정리한다. 다시 돌리면 ①부터다.
 */
export function usableResult(view: PlaygroundVariantView): boolean {
  return (view.stt == null || view.stt.status === "complete") && view.llm.outcome !== "cancelled";
}

/** 실행을 누른 때의 입력·시작 프로필이 지금과 다르면 늦게 온 결과를 버린다. */
export function lateResult(clicked: { sourceKey: string; startKey: string }, current: { sourceKey: string; startKey: string }): boolean {
  return clicked.sourceKey !== current.sourceKey || clicked.startKey !== current.startKey;
}

/** 실험 목록 줄을 누르면: 그때 입력 소스가 지금과 같으면 값과 결과를, 다르면 값만 되돌린다(결과는 비워 ①부터). */
export function entryRestore(entrySourceKey: string, sourceKey: string): "values_and_result" | "values" {
  return entrySourceKey === sourceKey ? "values_and_result" : "values";
}

/** 약한 조각 칸의 글. 빈 글은 쓰는 중이라 무시하고, 범위(-120~0 dBFS)를 넘으면 오류로 둔다. */
export type WeakInput = { kind: "empty" } | { kind: "value"; value: number } | { kind: "error"; message: string };

export function parseWeak(text: string): WeakInput {
  const t = text.trim();
  if (t === "" || t === "-") return { kind: "empty" };
  const value = Number(t);
  if (!Number.isFinite(value)) return { kind: "error", message: "숫자를 넣어 주세요" };
  if (value < -120 || value > 0) return { kind: "error", message: "-120 에서 0 dBFS 사이로 넣어 주세요" };
  return { kind: "value", value };
}

/** 이름 뒤 목적격 조사(을/를). 받침이 있으면 「을」. 한글이 아니면(영문·숫자 끝) 「를」로 둔다. */
export function objectParticle(word: string): "을" | "를" {
  const last = word.trim().slice(-1);
  const code = last.charCodeAt(0) - 0xac00;
  if (code < 0 || code > 11171) return "를";
  return code % 28 === 0 ? "를" : "을";
}

/** 다시 돌리기 단추 옆의 호출 수. */
export function callText(e: PlaygroundEstimate | null): string {
  if (!e) return "호출 수 계산 중";
  return `LLM ${e.llm_calls}회 · STT ${e.stt_runs}회`;
}

/** 100회를 넘으면 한 번 더 묻는다(100회 정확히는 돈다, 설계 「안전장치」). */
export function needsAsk(e: PlaygroundEstimate): boolean {
  return e.needs_confirmation;
}

/** 그 단계를 지난 글을 앞 단계 글과 비교한다(D-68 미리보기와 같은 차이). 앞 글이 없으면 차이 없이 그대로다. */
export function stageDiff(before: string | null, after: string): DiffPart[] {
  if (before == null || before === after) return after ? [{ kind: "same", text: after }] : [];
  return wordDiff(before, after);
}

/** ① 받은 것. */
export function inputText(
  input:
    | { kind: "trace"; hasAudio: boolean; audioMs: number | null; stt: PlaygroundSttView | null }
    | { kind: "text"; length: number }
    | { kind: "recording"; audioMs: number | null; capped: boolean; stt: PlaygroundSttView | null },
): string {
  if (input.kind === "text") return `텍스트 ${input.length}자`;
  if (input.kind === "recording") {
    if (input.audioMs == null) return "아직 녹음하지 않았어요";
    const parts = [`녹음 ${(input.audioMs / 1000).toFixed(1)}초`];
    if (input.stt) {
      const weak = input.stt.weak_chunks > 0 ? ` (약한 조각 ${input.stt.weak_chunks}개 버림)` : "";
      parts.push(`조각 ${input.stt.chunks}개${weak}`);
    }
    if (input.capped) parts.push(recordingEndText("limit"));
    return parts.join(" · ");
  }
  if (!input.hasAudio) return "기록의 받아쓴 글(보관한 오디오 없음)";
  const audio = input.audioMs != null ? `오디오 ${(input.audioMs / 1000).toFixed(1)}초` : "보관한 오디오";
  // 조각 수는 다시 잘라 본 뒤에야 안다.
  if (!input.stt) return audio;
  const seconds = `${audio} · `;
  const weak = input.stt.weak_chunks > 0 ? ` (약한 조각 ${input.stt.weak_chunks}개 버림)` : "";
  return `${seconds}조각 ${input.stt.chunks}개${weak}`;
}

/** 실험 목록 한 줄: 시작값과 다른 칸 이름과 그때의 최종 결과. */
export function experimentSummary(changed: FieldKey[], result: PlaygroundVariantView): string {
  const what = changed.length ? changed.map((k) => fieldOf(k).label).join(" · ") : "시작값";
  return `${what} → ${result.final_text ?? "(결과 없음)"}`;
}

/** 화면을 떠날 때 버릴지 묻는가: 실험 값이 있고 플레이그라운드를 떠날 때만(D-69 「실험 값은 저장하지 않는다」). */
export function leaveAsk(hasExperiment: boolean, from: string, to: string): boolean {
  return hasExperiment && from === "playground" && to !== "playground";
}

/**
 * 이번 결과에 그보다 앞 노드의 값을 잇는다. ③부터 돈 결과에는 ② 받아쓴 글이, ④부터 돈 결과에는 ②·③이 없다 — 그 노드는
 * 바뀌지 않았으므로 지난 결과의 값을 그대로 보인다. ①·②부터 돈 결과는 그대로다.
 */
export function mergeResult(
  prev: PlaygroundVariantView | null,
  next: PlaygroundVariantView,
  stage: Stage,
): PlaygroundVariantView {
  if (!prev || stage <= 2) return next;
  return {
    ...next,
    stt: next.stt ?? prev.stt,
    replace: stage >= 4 ? (next.replace ?? prev.replace) : next.replace,
  };
}

/**
 * 「녹음해서 돌리기」 단추의 이름. 녹음 중이면 누르면 끝내고 돈다. 행동 단추라 상태는 이름이 들고 `aria-pressed` 를 쓰지
 * 않는다. 걸린 시간은 이름에 넣지 않는다(`recordElapsedText`, 0.5초마다 바뀌어 보조기술이 이름을 다시 읽는다).
 */
export function recordButtonText(recording: boolean): string {
  return recording ? "끝내고 돌리기" : "녹음해서 돌리기";
}

/** 녹음 중 걸린 시간(m:ss). */
export function recordElapsedText(elapsedS: number): string {
  const m = Math.floor(elapsedS / 60);
  const sec = String(Math.floor(elapsedS % 60)).padStart(2, "0");
  return `${m}:${sec}`;
}

/** ① 분할 단추의 칸. 녹음 중에는 다른 칸을 막는다 — 끝내면 지금 소스가 돌므로, 바꾸면 녹음이 아닌 것이 돈다. */
export function sourceOptions(recording: boolean): { value: SourceKind; label: string; disabled?: string }[] {
  const busy = recording ? "녹음 중에는 바꿀 수 없어요. 녹음을 끝낸 뒤 바꿔요" : undefined;
  return [
    { value: "recording", label: "녹음" },
    { value: "trace", label: "지난 발화", disabled: busy },
    { value: "text", label: "텍스트", disabled: busy },
  ];
}

/** 화면이 멈추기 전에 녹음이 끝난 까닭(`playground-recording-ended`). 상한은 playground.md 「입력과 다시 돌리기」의 5분이다(`LIMIT`). */
export function recordingEndText(reason: string): string {
  switch (reason) {
    case "limit":
      return "5분에서 멈췄어요";
    case "level_preview":
      return "음량 확인이 마이크를 열어 녹음을 멈췄어요. 녹음한 것은 버렸어요";
    default:
      return "받아쓰기가 시작돼 녹음을 멈췄어요. 녹음한 것은 버렸어요";
  }
}
