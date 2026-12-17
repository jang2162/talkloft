// 설정 도우미(`Onboarding.tsx`)의 단계 마침 판정. 「다음」이 한 일이 없는 단계를 마침으로 남기지 않는다(onboarding.md
// 「단계」 표, 8단계 「성공하면 그렇다고 보인다」).
import type { ModelStatus, OnboardingStep, Readiness, TodoItem } from "../bindings";

export type StepRecord = "done" | "skipped";

/** 왼쪽 단계 목록의 표시. `pending` 은 마쳤다고 남겼는데 그 일(모델 받기·올리기)이 아직 도는 중이다. */
export type StepMark = "current" | "done" | "skipped" | "pending" | "todo";

/**
 * 「다음」(마지막 단계는 「마치기」)이 그 단계에 남길 기록. 마친 것은 그 단계의 일이 실제로 됐을 때뿐이고, 아니면 건너뜀이다.
 * 둘 다 「기록 있음」이라 다음 실행이 이어 갈 단계(기록 없는 첫 단계)는 같다(onboarding.md 「준비 상태와 다시 실행」).
 *
 * - 데이터가 가는 곳·정리 방식·프로필·업데이트는 그 단계에 해 볼 일(소리·과제·입력)이 없고 읽거나 고르기만 하는
 *   단계라 마침이다.
 * - 권한·모델은 준비 상태로 본다. 모델은 받는 중·올리는 중도 마침이다(받는 동안 다음 단계로 간다, 「STT 모델 추천」).
 * - 마이크(소리가 들림)·연습(과제를 모두 함)·해 보기(다른 앱에 들어감)는 화면만 아는 일이라 `succeeded` 로 받는다.
 *   모델의 `succeeded` 는 「받고 다음으로」가 받기를 시작한 것이다.
 * - 이미 마친 단계에 돌아와 「다음」만 눌러도 마침을 건너뜀으로 덮지 않는다. 화면이 아는 일은 단계를 떠나면 잊는다.
 */
export function nextOutcome(
  step: OnboardingStep,
  facts: { recorded: StepRecord | null; readiness: Readiness | null; succeeded: boolean },
): StepRecord {
  if (facts.recorded === "done") return "done";
  switch (step) {
    case "intro":
    case "llm":
    case "profiles":
    case "updates":
      return "done";
    case "permissions":
      return facts.readiness != null && todosOf(facts.readiness, "permissions").length === 0 ? "done" : "skipped";
    case "model":
      return facts.succeeded || (facts.readiness != null && todosOf(facts.readiness, "model").every(inProgress))
        ? "done"
        : "skipped";
    case "microphone":
    case "practice":
    case "try_elsewhere":
      return facts.succeeded ? "done" : "skipped";
  }
}

/**
 * 왼쪽 단계 목록의 표시. 지금 단계는 기록이 있어도 「지금」(다시 실행으로 돌아온 단계). 권한·모델은 마침으로 남겼어도
 * 지금 준비 상태에 그 할 일이 있으면 체크하지 않는다 — 권한을 다시 껐거나 받기가 실패했으면 건너뜀, 받는 중이면 진행 중.
 */
export function stepMark(
  step: OnboardingStep,
  current: OnboardingStep,
  recorded: StepRecord | null,
  readiness: Readiness | null,
): StepMark {
  if (step === current) return "current";
  if (recorded !== "done" || readiness == null || (step !== "permissions" && step !== "model")) {
    return recorded ?? "todo";
  }
  const todos = todosOf(readiness, step);
  if (todos.length === 0) return "done";
  return todos.every(inProgress) ? "pending" : "skipped";
}

function todosOf(readiness: Readiness, step: OnboardingStep): TodoItem[] {
  return readiness.todos.filter((t) => t.step === step).map((t) => t.item);
}

function inProgress(item: TodoItem): boolean {
  return item.kind === "model_downloading" || item.kind === "model_loading";
}

/**
 * 모델 단계의 주 단추. 받을 카탈로그 모델이 아직 없으면 「받고 다음으로」(받기를 시작하고 넘어간다, onboarding.md
 * 「단계」 4단계 「받기 시작」)이고, 받았거나 받는 중이거나 이 단추로 받을 수 없으면(카탈로그 밖 파일, 설정 오류) 「다음」.
 */
export function modelNextAction(status: ModelStatus | null, downloading: boolean): "next" | "download_and_next" {
  if (status?.model == null || downloading) return "next";
  const state = status.file.state;
  return state === "missing" || state === "partial" || state === "unverified" ? "download_and_next" : "next";
}

/**
 * 「받고 다음으로」: 받기를 시작한 뒤에만 다음으로 간다(`next`). 다른 파일을 받는 중이면 시작하지 않은 채 넘어가지 않도록
 * `busyIsError` 로 부른다 — 그때 명령은 `model_download_busy` 를 내고, 까닭을 단계 안에 보이며(`failed`) 머문다. 같은
 * 파일을 받는 중이면 명령이 `Ok` 라 넘어간다. 갔으면 `true`.
 */
export async function downloadThenNext<E>(
  start: (busyIsError: boolean) => Promise<{ status: "ok" } | { status: "error"; error: E }>,
  failed: (error: E) => void,
  next: () => Promise<void>,
): Promise<boolean> {
  const r = await start(true);
  if (r.status === "error") {
    failed(r.error);
    return false;
  }
  await next();
  return true;
}

/** 8단계 「다른 앱에서 해 보기」의 결과 알림. */
export type TryResult = "inserted" | "own_window" | "clipboard_only" | "unconfirmed";

/**
 * 받아쓰기 하나가 끝났을 때(`dictation-finished` 의 `status`) 8단계가 보일 결과. 들어갔어도 그때 이 설정 창이 앞에
 * 있었으면 다른 앱이 아니라 Talkloft 창에 들어간 것이다(`ownWindowFocused`). 취소·빈 결과·실패는 알약 알림이 맡는다(`null`).
 */
export function tryElsewhereResult(status: string, ownWindowFocused: boolean): TryResult | null {
  switch (status) {
    case "inserted":
    case "insert_unconfirmed":
      if (ownWindowFocused) return "own_window";
      return status === "inserted" ? "inserted" : "unconfirmed";
    case "clipboard_only":
      return "clipboard_only";
    default:
      return null;
  }
}
