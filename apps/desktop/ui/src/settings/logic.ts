import {
  type CommandError,
  type InputDevices,
  type KeyChoice,
  type ModelChoice,
  type ModelDownload,
  type ModelFileState,
  type ModelStatus,
  type OnboardingState,
  type OnboardingStep,
  type Permission,
  type Permissions,
  type PickOutcome,
  type Readiness,
  type RecordStyle,
  type RecordedHotkey,
  ROUTES,
} from "../bindings.ts";
import { commandErrorText, downloadFailureText, modelProblemText, type Tone } from "../format.ts";
import { t } from "../i18n/index.ts";
import { fieldErrorText } from "./screen.ts";
import { parseHistoryFilter } from "./historyLogic.ts";

// 설정 창의 경로·안내 단계·상태 문구를 정하는 순수 함수. `logic.test.ts` 가 시험한다.

/** 명령 하나를 읽는 동안의 화면 상태. */
export type Load<T> = { state: "loading" } | { state: "error"; message: string } | { state: "ready"; data: T };

export function fromResult<T>(r: { status: "ok"; data: T } | { status: "error"; error: CommandError }): Load<T> {
  return r.status === "ok" ? { state: "ready", data: r.data } : { state: "error", message: commandErrorText(r.error) };
}

/** 탐색 막대의 절. 편집 창은 「기록」 절 안이다. */
export type Section =
  | "home"
  | "settings"
  | "dictionary"
  | "playground"
  | "profiles"
  | "api_keys"
  | "sync"
  | "relay"
  | "transfer"
  | "history"
  | "stats"
  | "troubleshoot"
  | "about"
  | "onboarding";

export type Route =
  | { section: "home" }
  | { section: "settings" }
  | { section: "dictionary" }
  | { section: "playground" }
  | { section: "profiles" }
  | { section: "api_keys" }
  | { section: "sync" }
  | { section: "relay" }
  | { section: "transfer" }
  | { section: "history"; filter?: { app: KeyChoice; profile: KeyChoice } }
  | { section: "stats" }
  | { section: "edit"; id: string; source: "history_edit" | "fix_last" }
  | { section: "troubleshoot" }
  | { section: "about" }
  | { section: "onboarding"; step: string | null };

// 경로는 src-tauri `events::route::ROUTES` 가 원천이다(바인딩으로 받는다). 트레이·`fix_last` 가 여는 경로와 이 라우터가
// 같은 값을 쓰므로 한쪽만 바뀌는 일이 없다.
const first = (path: string) => path.split("/").filter(Boolean)[0] ?? "";

/** 경로 → `<a href>` 값. */
export const hrefOf = (route: string) => `#${route}`;

export const editRoute = (id: string, source: "history_edit" | "fix_last") => `${ROUTES.edit}/${id}/${source}`;

export const onboardingRoute = (step: OnboardingStep) => `${ROUTES.onboarding}/${step}`;

/** `#/…` 경로를 화면으로. 모르는 경로는 「홈」. */
export function parseRoute(hash: string): Route {
  const [section = "", ...rest] = hash.replace(/^#/, "").split("/").filter(Boolean);
  if (section === first(ROUTES.history)) {
    const filter = parseHistoryFilter(rest);
    return filter ? { section: "history", filter } : { section: "history" };
  }
  if (section === first(ROUTES.stats)) return { section: "stats" };
  if (section === first(ROUTES.settings)) return { section: "settings" };
  if (section === first(ROUTES.dictionary)) return { section: "dictionary" };
  if (section === first(ROUTES.playground)) return { section: "playground" };
  if (section === first(ROUTES.profiles)) return { section: "profiles" };
  if (section === first(ROUTES.api_keys)) return { section: "api_keys" };
  if (section === first(ROUTES.sync)) return { section: "sync" };
  if (section === first(ROUTES.relay)) return { section: "relay" };
  if (section === first(ROUTES.transfer)) return { section: "transfer" };
  if (section === first(ROUTES.troubleshoot)) return { section: "troubleshoot" };
  if (section === first(ROUTES.about)) return { section: "about" };
  if (section === first(ROUTES.onboarding)) return { section: "onboarding", step: rest[0] ?? null };
  if (section === first(ROUTES.edit)) {
    return rest[0]
      ? { section: "edit", id: rest[0], source: rest[1] === "fix_last" ? "fix_last" : "history_edit" }
      : { section: "history" };
  }
  return { section: "home" };
}

export function sectionOf(route: Route): Section {
  return route.section === "edit" ? "history" : route.section;
}

/** onboarding.md 「단계」 1~9. */
export const STEP_ORDER: OnboardingStep[] = [
  "intro",
  "permissions",
  "microphone",
  "model",
  "practice",
  "llm",
  "profiles",
  "try_elsewhere",
  "updates",
];

/** 단계 이름(화면 언어). */
export function stepTitle(step: OnboardingStep): string {
  return t().onboarding.steps[step];
}

/**
 * 보일 단계. 이미 있는 설정 DB로 처음 켠 경우(`missing_only`) 할 일이 있는 단계와 「다른 앱에서 해 보기」만 — 업데이트
 * 자동 확인은 묻지 않는다(기존 사용자는 꺼짐 그대로, 설정 창 「정보」에서 켠다).
 */
export function stepsToShow(state: OnboardingState | null, readiness: Readiness | null): OnboardingStep[] {
  if (state?.mode !== "missing_only") return STEP_ORDER;
  const todo = new Set(readiness?.todos.map((t) => t.step) ?? []);
  return STEP_ORDER.filter((s) => todo.has(s) || s === "try_elsewhere");
}

/**
 * 「다음」·「건너뛰기」·권한 단계의 자동 넘김: 진행을 기록한 뒤, 그사이 다른 단계로 옮기지 않았을 때만 다음 단계로 간다.
 * 권한을 켠 순간과 「다음」을 누른 순간이 겹치면 넘김이 두 번 돈다. 늦게 돌아온 쪽이 그대로 가면 이미 떠난 단계의
 * 「다음」으로 끌려 돌아간다. 갔으면 `true`.
 */
export async function recordThenAdvance<S>(
  from: S,
  record: () => Promise<void>,
  current: () => S,
  advance: () => void,
): Promise<boolean> {
  await record();
  if (current() !== from) return false;
  advance();
  return true;
}

/** 왼쪽 단계 목록의 표시. 지금 단계는 기록이 있어도 「지금」으로 보인다(다시 실행으로 돌아온 단계). */
export function stepMark(
  step: OnboardingStep,
  current: OnboardingStep,
  status: "done" | "skipped" | null,
): "current" | "done" | "skipped" | "todo" {
  if (step === current) return "current";
  return status ?? "todo";
}

/** 아래 동작 줄의 진행 막대(「2 / 8」). 보이는 단계로 센다 — 빠진 것만 묻는 안내는 그 단계 수가 분모다. */
export function stepProgress(index: number, count: number): { text: string; percent: number } {
  if (count <= 0) return { text: "0 / 0", percent: 0 };
  const at = Math.min(index + 1, count);
  return { text: `${at} / ${count}`, percent: Math.round((at / count) * 100) };
}

/** 지금 단계와 앞뒤. 경로의 단계가 없거나 보이지 않는 단계면 첫 단계. */
export function stepNav(
  steps: OnboardingStep[],
  requested: string | null,
): { current: OnboardingStep; index: number; prev: OnboardingStep | null; next: OnboardingStep | null } {
  const found = steps.indexOf(requested as OnboardingStep);
  const index = found < 0 ? 0 : found;
  const current = steps[index] ?? "try_elsewhere";
  return { current, index, prev: steps[index - 1] ?? null, next: steps[index + 1] ?? null };
}

export function permissionView(permission: Permission | undefined): { label: string; tone: Tone } {
  const text = t().onboarding.permission;
  switch (permission) {
    case "granted":
      return { label: text.granted, tone: "ok" };
    case "denied":
      return { label: text.denied, tone: "error" };
    case "not_determined":
      return { label: text.not_determined, tone: "warn" };
    case "restricted":
      return { label: text.restricted, tone: "error" };
    case "not_required":
      return { label: text.not_required, tone: "ok" };
    case "unknown":
      return { label: text.unknown, tone: "info" };
    case undefined:
      return { label: text.checking, tone: "info" };
  }
}

const usable = (p: Permission) => p === "granted" || p === "not_required";

/**
 * 권한 단계에서 저절로 다음 단계로 넘길지 보기 시작할 때(onboarding.md 「권한 (macOS)」: 켜지면 바로 다음 단계로. 넘길지는
 * `afterGrant`). 1초마다 읽은 두 값을 비교해, 이번에 마지막 권한이 켜져 둘 다 쓸 수 있게 된 순간에만 `true`. 처음부터
 * 켜져 있었으면 넘기지 않는다 — 사용자가 화면을 읽을 틈이 없다.
 */
export function permissionsJustGranted(before: Permissions | null, after: Permissions): boolean {
  if (!before) return false;
  const was = usable(before.accessibility) && usable(before.microphone);
  const now = usable(after.accessibility) && usable(after.microphone);
  return !was && now;
}

/** 권한 단계의 마이크 「권한 요청」 한 번(`requestMicrophone`). `answered` 는 명령이 돌려준 상태다. */
export type MicRequest = { state: "idle" } | { state: "requesting" } | { state: "answered"; result: Permission };

/**
 * 1초 읽기에 마이크 요청의 답을 얹는다. 읽은 값이 「아직 묻지 않음」이면 답을 믿는다 — 요청 창에서 허용해도 그 실행의
 * 상태 읽기가 따라오지 않은 일이 있었다(talkloft-platform `request_microphone`). 읽은 값이 정해져 있으면 그것을 따른다.
 * 이 결과가 `permissionsJustGranted`·`afterGrant` 에 들어가므로 마이크가 이번에 켜진 순간도 넘김 판정을 탄다.
 */
export function withMicRequest(polled: Permissions, request: MicRequest): Permissions {
  if (request.state !== "answered" || polled.microphone !== "not_determined") return polled;
  return { ...polled, microphone: request.result };
}

/**
 * 「권한 요청」 한 번. 묻는 동안 `requesting` 이고, 끝나면 답(`answered`)이나 `idle` 이다. 명령이 던져도(`typedError` 는
 * `Error` 를 다시 던진다) `idle` 로 돌려 버튼이 막힌 채 남지 않게 한다.
 */
export async function askMicrophone(
  request: () => Promise<{ status: "ok"; data: Permission } | { status: "error"; error: CommandError }>,
  set: (request: MicRequest) => void,
): Promise<void> {
  set({ state: "requesting" });
  let next: MicRequest = { state: "idle" };
  try {
    const r = await request();
    if (r.status === "ok") next = { state: "answered", result: r.data };
  } finally {
    set(next);
  }
}

/** 마이크 줄의 버튼. 묻는 동안에도 같은 버튼을 보이되 누르지 못하게 한다. */
export function microphoneAction(
  microphone: Permission | undefined,
  request: MicRequest,
): { kind: "request"; busy: boolean } | { kind: "settings" } | null {
  if (request.state === "requesting") return { kind: "request", busy: true };
  if (microphone === "not_determined") return { kind: "request", busy: false };
  if (microphone === "denied" || microphone === "restricted") return { kind: "settings" };
  return null;
}

/**
 * 권한 행 카드의 버튼 하나(D-68 「설정 도우미」). 허용되면 버튼 자리에 체크(`granted`). 마이크는 아직 묻지 않았으면 요청,
 * 거부·제한이면 설정 열기(`microphoneAction`). 접근성은 묻는 창이 없어 켜지지 않았으면 늘 설정 열기다(onboarding.md
 * 「권한 (macOS)」). 아직 읽지 못했거나 알 수 없으면 버튼을 두지 않는다.
 */
export function permissionCard(
  kind: "microphone" | "accessibility",
  permission: Permission | undefined,
  request: MicRequest,
): { kind: "granted" } | { kind: "request"; busy: boolean } | { kind: "settings" } | { kind: "none" } {
  if (permission === "granted" || permission === "not_required") return { kind: "granted" };
  if (kind === "microphone") return microphoneAction(permission, request) ?? { kind: "none" };
  if (permission === undefined || permission === "unknown") return { kind: "none" };
  return { kind: "settings" };
}

/**
 * 도는 동안 다시 부르면 아무것도 하지 않고 `null`. 버튼을 막는 것(`busy`)은 다시 그린 뒤에야 먹으므로, 그 전에 들어온
 * 누름도 여기서 막는다.
 */
export function singleFlight<T>(run: () => Promise<T>): () => Promise<T | null> {
  let running = false;
  return async () => {
    if (running) return null;
    running = true;
    try {
      return await run();
    } finally {
      running = false;
    }
  };
}

/**
 * 음량 확인 단계의 마이크 열기. 아직 묻지 않았으면 먼저 묻고(`ask` — 이미 정해졌으면 바로 돌아온다) 연다. 권한 단계를
 * 건너뛰고 왔을 때도 요청 창을 같은 길로 띄우기 위해서다. 묻다가 실패해도 연다(전처럼 여는 순간 시스템이 묻는다).
 *
 * `dispose`(단계를 떠남): 여는 중이면 열린 뒤 닫는다 — 닫기를 먼저 보내면 여는 쪽이 나중에 열어 마이크가 열린 채
 * 남는다. 그 밖에는 바로 닫고(묻는 동안 장치를 골라 다시 열었을 수 있다. 열린 것이 없으면 닫기는 아무 일도 하지 않는다),
 * 묻는 중이었으면 열지 않는다.
 */
export function previewAfterAsking<R>(steps: {
  ask: () => Promise<unknown>;
  open: () => Promise<R>;
  close: () => void;
  opened: (result: R) => void;
}): { settled: Promise<void>; dispose: () => void } {
  let phase: "asking" | "opening" | "open" = "asking";
  let left = false;
  const settled = (async () => {
    await steps.ask().catch(() => undefined);
    if (left) return;
    phase = "opening";
    const result = await steps.open();
    if (left) {
      steps.close();
      return;
    }
    phase = "open";
    steps.opened(result);
  })();
  return {
    settled,
    dispose: () => {
      left = true;
      if (phase !== "opening") steps.close();
    },
  };
}

/**
 * 권한이 켜진 뒤 단축키 감시가 실패한 것으로 볼 때까지 기다리는 시간. 백엔드는 1초마다 권한을 보고 바뀌었으면 감시를
 * 켠 뒤 준비 상태를 낸다(`Services::tick`). 그 사이 다른 길로 나온 준비 상태에는 감시 실패가 잠깐 남아 있을 수 있어,
 * 한 번의 확인 주기와 여유만큼은 믿지 않는다 — 버튼이 떴다 사라지지 않게.
 */
export const GRANT_SETTLE_MS = 2500;

/**
 * 권한 단계에서 마지막 권한이 켜진 뒤(`permissionsJustGranted`) 다음 단계로 넘길지. 접근성이 켜졌으면 단축키 감시도
 * 돌 때만 넘긴다 — 켜진 권한을 macOS 가 단축키 라이브러리에 반영하지 않으면 감시가 시작되지 않고, 그때는 이 단계에
 * 머물러 「앱 다시 시작」을 보인다. 판정은 백엔드가 낸 준비 상태로 한다. `elapsedMs` 는 켜진 것을 본 뒤 지난 시간.
 *
 * `failingAtGrant`: 켜진 것을 본 순간 이미 감시 실패가 있었다(`hotkeysFailing`). 접근성은 처음부터 켜져 있고 마이크가
 * 마지막이었던 경우다 — 유예를 두면 이미 보이던 「앱 다시 시작」이 2.5초 숨었다 다시 나온다.
 */
export function afterGrant(
  permissions: Permissions,
  readiness: Readiness | null,
  elapsedMs: number,
  failingAtGrant = false,
): "advance" | "wait" | "restart" {
  if (!usable(permissions.accessibility) || !usable(permissions.microphone)) return "wait";
  if (permissions.accessibility !== "granted") return "advance";
  if (!readiness) return "wait";
  const has = (kind: string) => readiness.todos.some((t) => t.item.kind === kind);
  if (has("accessibility_missing")) return "wait";
  if (has("hotkeys_not_started")) return failingAtGrant || elapsedMs >= GRANT_SETTLE_MS ? "restart" : "wait";
  return "advance";
}

/** 준비 상태에 「권한은 있는데 단축키 감시를 시작하지 못함」이 있다. */
export function hotkeysFailing(readiness: Readiness | null): boolean {
  return readiness?.todos.some((t) => t.item.kind === "hotkeys_not_started") ?? false;
}

/**
 * 접근성 「설정 열기」를 누른 뒤의 왕복. 누르고(`opened`), 시스템 설정으로 창이 포커스를 잃고(`away`), 다시 이 창으로
 * 돌아온 것(`back`)을 센다. 다시 누르면 처음부터 센다.
 */
export type SettingsTrip = "idle" | "opened" | "away" | "back";

export function settingsTrip(trip: SettingsTrip, event: "open" | "blur" | "focus"): SettingsTrip {
  if (event === "open") return "opened";
  if (event === "blur" && trip === "opened") return "away";
  if (event === "focus" && trip === "away") return "back";
  return trip;
}

/**
 * 시스템 설정에서 돌아왔는데 접근성이 여전히 꺼져 있으면 「앱 다시 시작」을 권한다. macOS 는 실행 중에 켠 접근성
 * 권한을 그 프로세스에 반영하지 않을 때가 있어(Darwin 27 실측), 켰는데도 1초 확인이 그대로일 수 있다.
 */
export function offerRestartForAccessibility(trip: SettingsTrip, accessibility: Permission | undefined): boolean {
  return trip === "back" && accessibility === "denied";
}

export function modelFileText(file: ModelFileState): { label: string; tone: Tone } {
  const text = t().onboarding.modelFile;
  switch (file.state) {
    case "ready":
      return { label: text.ready, tone: "ok" };
    case "missing":
      return { label: text.missing, tone: "warn" };
    case "partial":
      return { label: text.partial, tone: "warn" };
    case "unverified":
      return { label: text.unverified, tone: "warn" };
    case "external":
      return file.exists ? { label: text.external, tone: "ok" } : { label: text.externalMissing, tone: "error" };
    case "invalid":
      return { label: modelProblemText(file.problem), tone: "error" };
  }
}

/** 받기 진행 표시. `percent` 는 진행 막대 값(모르면 `null`). */
export function downloadView(event: ModelDownload): { text: string; percent: number | null; tone: Tone } {
  const text = t().prefs.model;
  switch (event.phase) {
    case "progress": {
      const percent = event.total ? Math.min(100, Math.floor(((event.downloaded ?? 0) / event.total) * 100)) : null;
      return { text: percent == null ? text.downloading : text.downloadingPercent(percent), percent, tone: "info" };
    }
    case "retrying":
      return { text: text.retrying(event.attempt), percent: null, tone: "warn" };
    case "verifying":
      return { text: text.verifying, percent: 100, tone: "info" };
    case "finished":
      return { text: text.finished, percent: 100, tone: "ok" };
    case "cancelled":
      return { text: text.cancelled, percent: null, tone: "info" };
    case "failed":
      return { text: text.failed(downloadFailureText(event.failure)), percent: null, tone: "error" };
  }
}

/** 남은 공간이 모델보다 작으면 모자란 바이트. 둘 중 하나라도 모르면 `null`(경고하지 않는다). */
export function diskShortfall(status: ModelStatus): number | null {
  const size = status.model?.size_bytes;
  const free = status.disk_free_bytes;
  if (size == null || free == null || status.file.state === "ready") return null;
  return free < size ? size - free : null;
}

/** 저사양 기기에서 권할 모델. 권장 사양 미만으로 판정했고 아직 그 모델을 쓰지 않을 때만(onboarding.md 「STT 모델 추천」). */
export function lowSpecOffer(status: ModelStatus): ModelChoice | null {
  const alt = status.low_spec_alternative;
  if (status.meets_spec !== false || !alt) return null;
  return status.model?.id.toLowerCase() === alt.id.toLowerCase() ? null : alt;
}

/** 3단계 장치 목록의 한 줄. `name` 이 저장할 값이다(`audio.input_device`). */
export type DeviceChoice = { name: string; label: string; systemDefault: boolean; used: boolean };

/**
 * 3단계 장치 목록. 맨 앞은 시스템 기본 장치를 따르는 `default` 다. 설정한 장치가 지금 목록에 없으면(뽑혔으면) 그 이름을
 * `missing` 으로 알린다.
 */
export function deviceChoices(devices: InputDevices): { choices: DeviceChoice[]; missing: string | null } {
  const configured = devices.configured;
  const choices: DeviceChoice[] = [
    { name: "default", label: t().prefs.systemDevice, systemDefault: false, used: configured === "default" },
    ...devices.devices.map((d) => ({ name: d.name, label: d.name, systemDefault: d.is_default, used: configured === d.name })),
  ];
  return { choices, missing: choices.some((c) => c.used) ? null : configured };
}

/**
 * 단축키 기록 결과. 누른 키가 있으면 `keys`, 기록 중 Delete 면 `none`(「없음」, D-68. 「없음」이 있는 칸에서만 온다) — 둘 다
 * 부른 화면이 저장한다. 그 밖에는 보일 문구다. 기록 중 문구는
 * {@link hotkeyRecordingText}.
 */
export function capturedHotkey(
  result: { status: "ok"; data: RecordedHotkey } | { status: "error"; error: CommandError },
): { keys: string } | { none: true } | { text: string; tone: Tone } {
  if (result.status === "error") return { text: commandErrorText(result.error), tone: "error" };
  switch (result.data.kind) {
    case "keys":
      return { keys: result.data.keys };
    case "none":
      return { none: true };
    case "cancelled":
      return { text: t().common.hotkey.cancelled, tone: "info" };
    case "timed_out":
      return { text: t().common.hotkey.timedOut, tone: "info" };
  }
}

/**
 * 단축키 기록 한 번의 수명. 화면이 사라지면(`dispose`) 기록 중인 것을 멈추고(`cancel`), 그 뒤 돌아온 결과는 `null` 로
 * 버린다 — 단계를 떠난 뒤 다른 앱에서 친 키가 단축키로 저장되면 안 된다.
 */
export function captureSession(cancel: () => void) {
  let disposed = false;
  let active = false;
  return {
    async run<T>(record: () => Promise<T>): Promise<T | null> {
      active = true;
      try {
        const result = await record();
        return disposed ? null : result;
      } finally {
        active = false;
      }
    },
    dispose() {
      disposed = true;
      if (active) cancel();
    },
  };
}

/**
 * 화면이 부른 명령이 도는 동안 온 `config-reloaded` 를 건너뛸지. 그 명령(API 키 넣기·지우기)이 runtime 을 다시 읽어
 * 알림을 내고, 다시 읽은 뒤의 값을 결과로 돌려준다 — 알림마다 또 읽으면 보안 저장소를 한 번 더 열어 잠긴 키체인이면
 * 암호 창이 연달아 뜬다. 명령 결과가 다시 읽은 값이므로 건너뛰어도 낡은 값이 남지 않는다.
 */
export function commandGate() {
  let running = 0;
  return {
    async run<T>(command: () => Promise<T>): Promise<T> {
      running += 1;
      try {
        return await command();
      } finally {
        running -= 1;
      }
    },
    shouldReload: () => running === 0,
  };
}

/** 기록 중 문구. 「없음」이 있는 칸이면 Delete 가 「없음」이라는 것을 덧붙인다(녹음 단축키 칸에서는 Delete 가 아무것도 하지 않는다). */
export function hotkeyRecordingText(allowNone: boolean): string {
  const text = t().common.hotkey;
  return allowNone ? `${text.recording} ${text.recordingWithNone}` : text.recording;
}

/** 안내에서 고른 값을 저장한 결과. 검증에 실패하면 저장하지 않고 이유(키 경로)를 보인다(onboarding.md 「단축키 연습」). */
export function pickResultView(
  result: { status: "ok"; data: PickOutcome } | { status: "error"; error: CommandError },
): { text: string; tone: Tone; messages: string[] } {
  const text = t().onboarding.pick;
  if (result.status === "error") return { text: text.failed(commandErrorText(result.error)), tone: "error", messages: [] };
  switch (result.data.kind) {
    case "saved":
      // 반영 경고는 여기서만 보인다 — onboarding.md 「단계」의 화면 목록(반영 경고).
      return result.data.warnings.length
        ? { text: text.savedWithWarnings, tone: "warn", messages: result.data.warnings }
        : { text: text.saved, tone: "ok", messages: [] };
    case "unchanged":
      return { text: text.unchanged, tone: "info", messages: [] };
    case "rejected":
      return { text: text.rejected, tone: "error", messages: result.data.errors.map(fieldErrorText) };
  }
}

/**
 * 저장 결과에 그 종류(`kind`)를 붙인 것. 「썼는가」는 문구 톤이 아니라 종류로 가린다(`pickWrote`) — 경고가 붙은 저장은
 * `warn` 톤이지만 쓴 것이다. 명령이 실패했으면 `failed`.
 */
export function pickSaveResult(
  result: { status: "ok"; data: PickOutcome } | { status: "error"; error: CommandError },
): ReturnType<typeof pickResultView> & { kind: PickOutcome["kind"] | "failed" } {
  return { ...pickResultView(result), kind: result.status === "ok" ? result.data.kind : "failed" };
}

/** 이번 고르기가 설정을 썼는가(3단계: 썼으면 음량 확인을 새 장치로 다시 연다). */
export function pickWrote(result: { kind: PickOutcome["kind"] | "failed" }): boolean {
  return result.kind === "saved";
}

/**
 * 6단계에서 한 선택을 저장한 여러 결과(주소·모델·방식)를 한 줄로. 하나라도 거부됐으면 그 이유, 경고가 붙은 것이 있으면
 * 그 경고를 모두, 하나라도 썼으면 「저장」, 모두 지금 값과 같았으면 「그대로」. 거부된 뒤의 고르기는 보내지 않는다
 * (`savePicksInOrder`).
 */
export function combinePickResults(results: ReturnType<typeof pickResultView>[]): ReturnType<typeof pickResultView> {
  const failed = results.find((r) => r.tone === "error");
  if (failed) return failed;
  const warned = results.filter((r) => r.tone === "warn");
  if (warned.length) return { ...warned[0], messages: warned.flatMap((r) => r.messages) };
  if (results.some((r) => r.tone === "ok")) return { text: t().onboarding.pick.saved, tone: "ok", messages: [] };
  return { text: t().onboarding.pick.unchanged, tone: "info", messages: [] };
}

/** 고르기 여럿을 차례로 저장한다. 하나가 거부되면 멈춘다 — 주소를 저장하지 못했는데 방식만 「로컬만」이 되지 않게. */
export async function savePicksInOrder<P>(
  picks: P[],
  save: (pick: P) => Promise<ReturnType<typeof pickResultView>>,
): Promise<ReturnType<typeof pickResultView>> {
  const results: ReturnType<typeof pickResultView>[] = [];
  for (const pick of picks) {
    const result = await save(pick);
    results.push(result);
    if (result.tone === "error") break;
  }
  return combinePickResults(results);
}

/** 단축키 연습은 모델이 준비된 뒤에 열린다(onboarding.md 「STT 모델 추천」). */
export function practiceOpen(readiness: Readiness | null): boolean {
  return readiness != null && !readiness.todos.some((t) => t.step === "model");
}

/** 단축키 연습 과제 하나. 입력까지 간 발화가 `style` 로 녹음을 끝냈으면 마친다. */
export type PracticeTask = { style: RecordStyle; text: string; done: boolean };

/**
 * 녹음 방식마다 해 볼 과제(onboarding.md 「단축키 연습」). 방식이 낼 수 있는 끝내기만 과제로 낸다 — `push_to_talk` 는
 * 떼서만(`held`), `toggle`·`double_tap` 은 다시 눌러서만(`tapped`) 끝난다(talkloft-platform `hotkey::trigger`). hybrid 는
 * 둘 다 해 본다. 모르는 방식은 기본값 hybrid 로 본다.
 */
function practiceTaskTexts(mode: string): { style: RecordStyle; text: string }[] {
  const text = t().onboarding.practice;
  const holdAndRelease = { style: "held" as const, text: text.hold };
  switch (mode) {
    case "push_to_talk":
      return [holdAndRelease];
    case "toggle":
      return [{ style: "tapped", text: text.toggle }];
    case "double_tap":
      return [{ style: "tapped", text: text.doubleTap }];
    default:
      return [
        holdAndRelease,
        { style: "tapped", text: text.tapAfterHold },
      ];
  }
}

/**
 * 단축키 연습의 과제와 마쳤는지. 입력까지 간 발화 중 그 과제의 방식으로 녹음을 끝낸 것이 있어야 마친 것이다. 입력한
 * 순서로 세지 않는다 — 같은 방식으로 두 번 해도 다른 과제는 마치지 않는다.
 */
export function practiceTasks(mode: string, results: { status: string; style: RecordStyle | null }[]): PracticeTask[] {
  const inserted = results.filter((r) => r.status === "inserted" || r.status === "insert_unconfirmed");
  return practiceTaskTexts(mode).map((task) => ({ ...task, done: inserted.some((r) => r.style === task.style) }));
}

/** 준비 상태 요약(트레이 맨 위와 같은 말). */
export function readinessSummary(readiness: Readiness | null): { text: string; tone: Tone } {
  const text = t().frame.readiness;
  if (!readiness) return { text: text.checking, tone: "info" };
  if (readiness.ready) return { text: text.ready, tone: "ok" };
  return { text: text.todos(readiness.todos.length), tone: "warn" };
}
