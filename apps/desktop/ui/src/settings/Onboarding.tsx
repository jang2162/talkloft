import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState } from "react";
import {
  commands,
  events,
  type InputDevices,
  type InstalledAppView,
  type ApiKeyView,
  type KeyCheck,
  type LlmView,
  type LocalServerProbe,
  type ModelDownload,
  type ModelStatus,
  type OnboardingPick,
  type OnboardingState,
  type OnboardingStep,
  type Permission,
  type Permissions,
  type PracticeInfo,
  type Readiness,
  type RecordStyle,
  ROUTES,
  type ScreenView,
} from "../bindings";
import { bytes, commandErrorText, keyLabel, modeLabel } from "../format";
import { t } from "../i18n/index.ts";
import {
  afterGrant,
  askMicrophone,
  deviceChoices,
  diskShortfall,
  downloadView,
  fromResult,
  hotkeysFailing,
  hrefOf,
  type Load,
  lowSpecOffer,
  type MicRequest,
  modelFileText,
  offerRestartForAccessibility,
  onboardingRoute,
  permissionsJustGranted,
  permissionCard,
  permissionView,
  pickResultView,
  pickSaveResult,
  pickWrote,
  practiceOpen,
  practiceTasks,
  previewAfterAsking,
  recordThenAdvance,
  savePicksInOrder,
  settingsTrip,
  type SettingsTrip,
  singleFlight,
  stepTitle,
  stepNav,
  stepProgress,
  stepsToShow,
  withMicRequest,
} from "./logic";
import { NotFound } from "./Cleanup";
import {
  downloadThenNext,
  modelNextAction,
  nextOutcome,
  stepMark,
  type TryResult,
  tryElsewhereResult,
} from "./onboardingLogic";
import { HotkeyRecorder } from "./HotkeyRecorder";
import type { IconName } from "../iconPaths";
import { LevelBars } from "./Preferences";
import { dictationRecording, LEVEL_PREVIEW_QUEUE, levelPreviewController } from "./prefsLogic";
import {
  apiTransmissionText,
  apiKeyReady,
  matchedAppsText,
  profileHotkeyText,
  profileName,
  foundServers,
  keyCheckText,
  llmMethodLabel,
  lowMemoryText,
  lowMemoryWarning,
  savedMessage,
} from "./screen";
import { uiLanguageOptions } from "./homeLogic";
import { Badge, ErrorState, go, isMac, Loading, ReadinessList } from "./shared";
import { Group, Icon, Row, RowNoteView, Split, Switch } from "./ui";

const ob = () => t().onboarding;

/**
 * 첫 화면 오른쪽 위의 화면 언어 고르기(D-70 「언어 고르기」). 홈의 「화면 언어」 칸과 같은 쓰기(`set_ui_language`)라 고르면
 * 바로 저장하고, 셸이 언어를 다시 정해 이 창을 새 언어로 다시 그린다. 「시스템 언어」는 키를 지운다(D-27). 단계를 늘리지 않는다.
 */
export function WizardLanguage({ initial }: { initial?: string } = {}) {
  const [value, setValue] = useState<string | null>(initial ?? null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (initial != null) return;
    const read = () =>
      void commands.settingsScreen().then((r) => {
        if (r.status === "ok") setValue(r.data.ui_language.value);
      });
    read();
    const off = events.configReloaded.listen(read);
    return () => void off.then((f) => f());
  }, [initial]);
  const pick = (language: string) => {
    const before = value;
    setError(null);
    setValue(language);
    void commands.saveSetting({ kind: "set_ui_language", language }).then((r) => {
      const shown = savedMessage(r.status === "ok" ? r.data : r);
      // 저장하지 못했으면 고르기를 되돌리고 까닭을 옆에 둔다.
      if (shown.tone === "error") {
        setValue(before);
        setError(shown.text);
      }
    });
  };
  return (
    <label className="wizard-language">
      <select aria-label={ob().language} value={value ?? "system"} disabled={value == null} onChange={(e) => pick(e.target.value)}>
        {uiLanguageOptions().map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
      {error && (
        <span className="tone-text tone-error" role="alert">
          {error}
        </span>
      )}
    </label>
  );
}

/**
 * 첫 실행 안내(onboarding.md 「단계」 1~8). 모든 단계는 건너뛸 수 있다.
 *
 * 3단계 입력 장치, 4단계 저사양 모델, 5단계 녹음 단축키, 6단계 정리 방식, 7단계 프로필 켜고 끄기는 고르는 그 자리에서
 * 쓰기 경로로 저장한다
 * (`saveOnboardingPick`).
 * 「다음」·「건너뛰기」는 진행만 남기고 설정을 쓰지 않는다 — 다시 실행해도 사용자가 이번에 바꾼 항목만 저장된다
 * (onboarding.md 「준비 상태와 다시 실행」).
 */
export function Onboarding({ step, readiness }: { step: string | null; readiness: Readiness | null }) {
  const [state, setState] = useState<OnboardingState | null>(null);
  useEffect(() => {
    void commands.onboardingState().then((r) => r.status === "ok" && setState(r.data));
  }, []);

  const steps = stepsToShow(state, readiness);
  const { current, index, prev, next } = stepNav(steps, step);
  const statusOf = (s: OnboardingStep) => state?.steps.find((v) => v.step === s)?.status ?? null;
  const progress = stepProgress(index, steps.length);
  // 화면만 아는 「그 단계의 일을 해냈다」(소리가 들림, 연습 과제를 모두 함, 다른 앱에 들어감). 「다음」이 마침과 건너뜀을
  // 가르는 데 쓴다(`nextOutcome`).
  const [succeeded, setSucceeded] = useState<ReadonlySet<OnboardingStep>>(() => new Set());
  const succeed = (s: OnboardingStep) => setSucceeded((set) => (set.has(s) ? set : new Set(set).add(s)));
  // 모델 단계가 알려 주는 주 단추(「받고 다음으로」·「다음」)와 받기를 시작하지 못한 까닭.
  const [modelAction, setModelAction] = useState<"next" | "download_and_next">("next");
  const [startError, setStartError] = useState<string | null>(null);
  // 옛 까닭이 남지 않게, 단계를 옮기면 비운다(받기 진행 이벤트가 와도 비운다, `ModelStep` 의 `onDownloadEvent`).
  useEffect(() => setStartError(null), [current]);
  const downloadAndNext = current === "model" && modelAction === "download_and_next";
  const outcome = (s: OnboardingStep, startedDownload = false) =>
    nextOutcome(s, { recorded: statusOf(s), readiness, succeeded: succeeded.has(s) || startedDownload });

  // 진행 기록이 돌아왔을 때 아직 그 단계인지 본다(`recordThenAdvance`). 다시 그릴 때마다 새로 맞춘다.
  const currentNow = useRef(current);
  currentNow.current = current;
  const finish = async (status: "done" | "skipped") => {
    const from = current;
    await recordThenAdvance(
      from,
      async () => {
        const r = await commands.recordOnboardingStep(from, status);
        if (r.status === "ok") setState(r.data);
      },
      () => currentNow.current,
      () => next && go(onboardingRoute(next)),
    );
  };
  // 「다음」: 그 단계의 일이 실제로 됐을 때만 마침으로 남긴다. 모델 단계의 「받고 다음으로」는 받기를 시작하고 넘어간다.
  const goNext = async () => {
    if (!downloadAndNext) return finish(outcome(current));
    setStartError(null);
    await downloadThenNext(
      commands.startModelDownload,
      (error) => setStartError(commandErrorText(error)),
      () => finish(outcome(current, true)),
    );
  };
  const complete = async () => {
    await commands.recordOnboardingStep(current, outcome(current));
    const r = await commands.completeOnboarding();
    if (r.status === "ok") setState(r.data);
    go(ROUTES.home);
  };

  // 단계를 옮기면 내용 칸을 맨 위부터 보인다(동작 줄은 고정이라 스크롤과 따로 논다).
  const body = useRef<HTMLDivElement>(null);
  // `scrollTo` 를 그대로 돌려주지 않는다 — 그것이 Promise 를 내는 브라우저에서는 React 가 정리 함수로 부르다 깨진다.
  useEffect(() => {
    body.current?.scrollTo({ top: 0 });
  }, [current]);

  return (
    <div className="wizard">
      <aside className="wizard-side">
        <p className="brand">
          <span className="brand-mark">
            <Icon name="mic" />
          </span>
          {ob().brand}
        </p>
        <ol className="wizard-steps" aria-label={ob().stepsLabel}>
          {steps.map((s, i) => {
            const mark = stepMark(s, current, statusOf(s), readiness);
            return (
              <li key={s} className={`step-${mark}`}>
                <a href={hrefOf(onboardingRoute(s))} aria-current={mark === "current" ? "step" : undefined}>
                  <span className="step-no" aria-hidden="true">
                    {mark === "done" ? <Icon name="check" /> : i + 1}
                  </span>
                  <span className="step-title">{stepTitle(s)}</span>
                  {mark === "done" && <span className="visually-hidden">{ob().stepDone}</span>}
                  {mark === "skipped" && <span className="step-note">{ob().stepSkipped}</span>}
                  {mark === "pending" && <span className="step-note">{ob().stepPending}</span>}
                </a>
              </li>
            );
          })}
        </ol>
      </aside>

      <main className="wizard-main" ref={body}>
        <div className="wizard-top">
          {/* 닫기만 한다. 설정도 단계 기록도 쓰지 않아 다음 실행은 기록 없는 첫 단계부터 연다(D-68). */}
          {index === 0 && <WizardLanguage />}
          <button type="button" className="ghost" onClick={() => go(ROUTES.home)}>
            {ob().later}
          </button>
        </div>
        <div className="wizard-body">
          <h1>{stepTitle(current)}</h1>
          <Step
            step={current}
            readiness={readiness}
            onGranted={() => void finish("done")}
            onSucceeded={() => succeed(current)}
            onModelAction={setModelAction}
            startError={startError}
            onDownloadEvent={() => setStartError(null)}
          />
        </div>
      </main>

      <footer className="wizard-actions">
        <button type="button" className="secondary" disabled={!prev} onClick={() => prev && go(onboardingRoute(prev))}>
          {ob().back}
        </button>
        <div className="wizard-progress">
          <div
            className="wizard-progress-track"
            role="progressbar"
            aria-label={ob().progress}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={progress.percent}
            aria-valuetext={progress.text}
          >
            <i style={{ width: `${progress.percent}%` }} />
          </div>
          <small aria-hidden="true">{progress.text}</small>
        </div>
        {/* 보이는 단계의 마지막(전체 안내는 「업데이트」, 빠진 항목만 묻는 안내는 「다른 앱에서 해 보기」)에서 마친다. */}
        {next === null ? (
          <button type="button" onClick={() => void complete()}>
            {ob().finish}
          </button>
        ) : (
          <>
            <button type="button" className="ghost" onClick={() => void finish("skipped")}>
              {ob().skip}
            </button>
            <button type="button" onClick={() => void goNext()}>
              {downloadAndNext ? ob().downloadAndNext : ob().next}
            </button>
          </>
        )}
      </footer>
    </div>
  );
}

function Step({
  step,
  readiness,
  onGranted,
  onSucceeded,
  onModelAction,
  startError,
  onDownloadEvent,
}: {
  step: OnboardingStep;
  readiness: Readiness | null;
  onGranted: () => void;
  onSucceeded: () => void;
  onModelAction: (action: "next" | "download_and_next") => void;
  startError: string | null;
  onDownloadEvent: () => void;
}) {
  switch (step) {
    case "intro":
      return <IntroStep />;
    case "permissions":
      return <PermissionsStep readiness={readiness} onGranted={onGranted} />;
    case "microphone":
      return <MicrophoneStep onHeard={onSucceeded} />;
    case "model":
      return <ModelStep onAction={onModelAction} startError={startError} onDownloadEvent={onDownloadEvent} />;
    case "practice":
      return <PracticeStep readiness={readiness} onAllDone={onSucceeded} />;
    case "llm":
      return <LlmStep />;
    case "profiles":
      return <ProfilesStep />;
    case "try_elsewhere":
      return <TryElsewhereStep readiness={readiness} onInserted={onSucceeded} />;
    case "updates":
      return <UpdatesStep />;
  }
}

function IntroStep() {
  return (
    <>
      <p className="lede">{ob().intro.lede}</p>
      <Group>
        <Row label={ob().intro.voice} hint={ob().intro.voiceHint} />
        <Row label={ob().intro.text} hint={ob().intro.textHint} />
        <Row label={ob().intro.api} hint={ob().intro.apiHint} />
      </Group>
    </>
  );
}

function PermissionsStep({ readiness, onGranted }: { readiness: Readiness | null; onGranted: () => void }) {
  const [permissions, setPermissions] = useState<Permissions | null>(null);
  const before = useRef<Permissions | null>(null);
  const grantedAt = useRef<{ at: number; failing: boolean } | null>(null);
  // 1초 읽기는 처음 한 번 건 콜백이라 지금 준비 상태를 이 ref 로 본다.
  const latestReadiness = useRef(readiness);
  latestReadiness.current = readiness;
  const granted = useRef(onGranted);
  granted.current = onGranted;
  const [micRequest, setMicRequest] = useState<MicRequest>({ state: "idle" });
  // 1초 읽기가 지금 요청 상태를 보도록 ref 에도 둔다. 답을 받은 즉시 읽어야 하므로 다시 그리기를 기다리지 않는다.
  const micRequestNow = useRef(micRequest);
  const readNow = useRef(() => {});
  useEffect(() => {
    // 사용자가 시스템 설정에서 권한을 켜면 1초 안에 알아채고, 마지막 권한이 켜진 순간부터 넘길지 본다
    // (onboarding.md 「권한 (macOS)」). 1초마다 읽어 다시 그리므로 아래 `afterGrant` 판정도 1초마다 다시 한다.
    // 단계를 떠난 뒤 도착한 읽기는 버린다. 그 결과로 「막 켜짐」을 판정하면 떠난 단계를 한 번 더 넘긴다.
    let left = false;
    const read = () =>
      void commands.permissionStatus().then((polled) => {
        if (left) return;
        const p = withMicRequest(polled, micRequestNow.current);
        if (permissionsJustGranted(before.current, p)) {
          grantedAt.current = { at: Date.now(), failing: hotkeysFailing(latestReadiness.current) };
        }
        before.current = p;
        setPermissions(p);
      });
    readNow.current = read;
    read();
    const timer = window.setInterval(read, 1000);
    return () => {
      left = true;
      window.clearInterval(timer);
    };
  }, []);
  const [requestMicrophone] = useState(() =>
    singleFlight(() =>
      askMicrophone(commands.requestMicrophone, (r) => {
        micRequestNow.current = r;
        setMicRequest(r);
      }).finally(() => readNow.current()),
    ),
  );
  const pending =
    grantedAt.current !== null && permissions
      ? afterGrant(permissions, readiness, Date.now() - grantedAt.current.at, grantedAt.current.failing)
      : null;
  useEffect(() => {
    if (pending !== "advance") return;
    grantedAt.current = null;
    granted.current();
  }, [pending]);
  const [trip, setTrip] = useState<SettingsTrip>("idle");
  useEffect(() => {
    const off = getCurrentWindow().onFocusChanged(({ payload: focused }) =>
      setTrip((t) => settingsTrip(t, focused ? "focus" : "blur")),
    );
    return () => void off.then((f) => f());
  }, []);
  // 막 켜진 뒤 백엔드가 감시를 켜 보는 동안에는 감시 실패를 보이지 않는다(`GRANT_SETTLE_MS`).
  const restart =
    pending !== "wait" &&
    readiness?.todos.some((t) => t.item.kind === "hotkeys_not_started" && t.item.restart_suggested);
  const mic = permissions?.microphone;
  const ax = permissions?.accessibility;
  const restartForAx = !restart && offerRestartForAccessibility(trip, ax);
  return (
    <>
      <p className="lede">{ob().permissions.lede}</p>
      <Group>
        <PermissionRow
          icon="mic"
          name={ob().permissions.microphone}
          reason={ob().permissions.microphoneReason}
          permission={mic}
          card={permissionCard("microphone", mic, micRequest)}
          onRequest={() => void requestMicrophone()}
          onSettings={() => void commands.openPermissionSettings("microphone")}
        />
        {ax !== "not_required" && (
          <PermissionRow
            icon="key"
            name={ob().permissions.accessibility}
            reason={ob().permissions.accessibilityReason}
            permission={ax}
            card={permissionCard("accessibility", ax, micRequest)}
            onRequest={() => undefined}
            onSettings={() => {
              setTrip((t) => settingsTrip(t, "open"));
              void commands.openPermissionSettings("accessibility");
            }}
          />
        )}
      </Group>
      {/* 상태를 모르면 「설정 열기」가 없으므로 켜라는 안내도 두지 않는다(`permissionCard`). */}
      {ax !== undefined && ax !== "not_required" && ax !== "granted" && ax !== "unknown" && (
        <p className="hint">{ob().permissions.accessibilityHint}</p>
      )}
      {restartForAx && (
        <div className="callout tone-warn">
          <p>{ob().permissions.stillOff}</p>
          <div className="actions">
            <button type="button" onClick={() => void commands.restartApp()}>
              {ob().restartApp}
            </button>
          </div>
        </div>
      )}
      {restart && (
        <div className="callout tone-warn">
          <p>{ob().permissions.restartNeeded}</p>
          <div className="actions">
            <button type="button" className="secondary" onClick={() => void commands.retryHotkeys()}>
              {ob().retry}
            </button>
            <button type="button" onClick={() => void commands.restartApp()}>
              {ob().restartApp}
            </button>
          </div>
        </div>
      )}
    </>
  );
}

/**
 * 권한 행 카드 하나: 이름·이유·상태 칩·버튼 하나(D-68). 허용되면 버튼 자리가 체크로 바뀐다. 넘김은 위 `afterGrant` 가
 * 정한다(D-37 그대로).
 */
function PermissionRow({
  icon,
  name,
  reason,
  permission,
  card,
  onRequest,
  onSettings,
}: {
  icon: IconName;
  name: string;
  reason: string;
  permission: Permission | undefined;
  card: ReturnType<typeof permissionCard>;
  onRequest: () => void;
  onSettings: () => void;
}) {
  const view = permission ? permissionView(permission) : null;
  return (
    <Row
      label={
        <span className={`permission-name tone-${view?.tone ?? "info"}`}>
          <Icon name={icon} />
          {name}
        </span>
      }
      hint={reason}
    >
      {view && <Badge tone={view.tone}>{view.label}</Badge>}
      {card.kind === "granted" ? (
        <span className="permission-check" title={ob().permissions.allowed}>
          <Icon name="check" />
          <span className="visually-hidden">{ob().permissions.allowed}</span>
        </span>
      ) : card.kind === "request" ? (
        <button type="button" disabled={card.busy} onClick={onRequest}>
          {card.busy ? ob().permissions.pickInDialog : ob().permissions.request}
        </button>
      ) : card.kind === "settings" ? (
        <button type="button" onClick={onSettings}>
          {ob().openSettings}
        </button>
      ) : null}
    </Row>
  );
}

/** 소리가 이만큼 들어오지 않으면 개인정보 설정을 의심한다(onboarding.md 「권한 (macOS)」의 Windows 문단). */
const SILENCE_HINT_AFTER_MS = 4000;

function MicrophoneStep({ onHeard }: { onHeard: () => void }) {
  const [devices, setDevices] = useState<Load<InputDevices>>({ state: "loading" });
  const [levels, setLevels] = useState<number[]>([]);
  const [heard, setHeard] = useState(false);
  const [quiet, setQuiet] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState<ReturnType<typeof pickResultView> | null>(null);
  const readDevices = () => void commands.inputDevices().then((r) => setDevices(fromResult(r)));
  // 음량 확인 여닫기는 기본 설정 「입력」 탭과 같은 조정기다(`levelPreviewController`). 받아쓰기 녹음이 시작되면 백엔드가
  // 먼저 닫으므로(`SystemRecorder`), 알약 상태를 들어 녹음이 끝나면 다시 연다.
  const [asked, setAsked] = useState(false);
  const [recording, setRecording] = useState(false);
  const controller = useRef<ReturnType<typeof levelPreviewController> | null>(null);
  useEffect(() => {
    readDevices();
    let timer: number | undefined;
    const current = levelPreviewController(
      {
        open: () =>
          commands.startLevelPreview().then((r) => {
            const busy = r.status === "error" && r.error.kind === "dictation_busy";
            setError(r.status === "error" && !busy ? commandErrorText(r.error) : null);
            // 4초는 음량 확인을 처음 연 뒤부터 센다. 요청 창 앞에서 고르는 동안 「소리가 전혀 안 들어와요」가 뜨지 않게.
            if (!busy && timer === undefined) timer = window.setTimeout(() => setQuiet(true), SILENCE_HINT_AFTER_MS);
            return busy ? "busy" : undefined;
          }),
        close: () => commands.stopLevelPreview(),
        onBusy: () => setRecording(true),
      },
      LEVEL_PREVIEW_QUEUE,
    );
    controller.current = current;
    // 권한 요청 창을 먼저 띄우고, 고른 뒤에 연다. 그 사이 단계를 떠나면 열지 않는다(`previewAfterAsking`).
    const asking = previewAfterAsking({
      ask: () => commands.requestMicrophone(),
      open: async () => setAsked(true),
      close: () => undefined,
      opened: () => undefined,
    });
    const off = events.audioLevels.listen((e) => {
      const values = e.payload.map((v) => v ?? 0);
      setLevels(values);
      if (values.some((v) => v > 0.02)) setHeard(true);
    });
    const offPill = events.pillState.listen((e) => setRecording(dictationRecording(e.payload)));
    return () => {
      window.clearTimeout(timer);
      void off.then((f) => f());
      void offPill.then((f) => f());
      asking.dispose();
      current.dispose();
    };
  }, []);
  useEffect(() => controller.current?.update(asked && !recording), [asked, recording]);
  // 음량 확인에 소리가 들어왔으면 이 단계를 마친 것이다(`nextOutcome`).
  const heardNow = useRef(onHeard);
  heardNow.current = onHeard;
  useEffect(() => {
    if (heard) heardNow.current();
  }, [heard]);
  const choose = async (name: string) => {
    setSaving(true);
    const result = await savePick({ kind: "input_device", name });
    setSaved(result);
    setSaving(false);
    readDevices();
    if (pickWrote(result)) {
      // 음량 확인은 연 장치를 계속 쓴다. 새로 고른 장치로 다시 연다.
      setHeard(false);
      controller.current?.restart();
    }
  };
  const list = devices.state === "ready" ? deviceChoices(devices.data) : null;
  return (
    <>
      <p className="lede">{ob().microphone.lede}</p>
      <Group>
        <Row
          label={ob().microphone.level}
          hint={heard ? ob().microphone.heard : ob().microphone.speak}
          note={error ? { text: error, tone: "error", details: [] } : null}
        >
          {/* 받아쓰기 녹음 중에는 알약이 같은 `audio-levels` 를 받으므로 이 막대는 비운다(기본 설정 「입력」 탭과 같다). */}
          <LevelBars levels={recording ? [] : levels} />
        </Row>
      </Group>
      {!heard && quiet && !error && (
        <div className="callout tone-warn">
          <p>{ob().microphone.quiet}</p>
          <div className="actions">
            <button type="button" className="secondary" onClick={() => void commands.openPermissionSettings("microphone")}>
              {ob().openSettings}
            </button>
          </div>
        </div>
      )}

      <Group title={ob().microphone.devices}>
        {devices.state === "loading" && (
          <Row label={ob().microphone.finding}>
            <Loading label={ob().microphone.finding} />
          </Row>
        )}
        {devices.state === "error" && (
          <Row label={ob().microphone.list}>
            <ErrorState message={devices.message} onRetry={readDevices} />
          </Row>
        )}
        {list?.choices.map((d) => (
          <Row key={d.name} label={d.label} hint={d.systemDefault ? ob().microphone.systemDefault : undefined}>
            {d.used ? (
              <Badge tone="ok">{ob().microphone.inUse}</Badge>
            ) : (
              <button
                type="button"
                className="secondary"
                aria-label={ob().microphone.useLabel(d.label)}
                disabled={saving}
                onClick={() => void choose(d.name)}
              >
                {ob().microphone.use}
              </button>
            )}
          </Row>
        ))}
      </Group>
      {list?.missing && (
        <p className="callout tone-warn">{ob().microphone.missing(list.missing)}</p>
      )}
      <PickResult result={saved} />
    </>
  );
}

/** 고른 값을 쓰기 경로로 저장한다. 지금 값과 같으면 쓰지 않는다(바꾼 항목만 저장). */
async function savePick(pick: OnboardingPick) {
  return pickSaveResult(await commands.saveOnboardingPick(pick));
}

/**
 * 저장 결과를 고른 칸 옆에. 거부되면 키 경로와 이유, 저장했지만 반영 경고가 있으면 그 진단 줄(onboarding.md 「단계」의 화면 목록(반영 경고)).
 * 칸 아래 고정 줄과 같은 부품이다.
 */
function PickResult({ result }: { result: ReturnType<typeof pickResultView> | null }) {
  if (!result) return null;
  return (
    <div className="pick-result">
      <RowNoteView note={{ text: result.text, tone: result.tone, details: result.messages }} />
    </div>
  );
}

function ModelStep({
  onAction,
  startError,
  onDownloadEvent,
}: {
  onAction: (action: "next" | "download_and_next") => void;
  startError: string | null;
  onDownloadEvent: () => void;
}) {
  const [status, setStatus] = useState<Load<ModelStatus>>({ state: "loading" });
  const [progress, setProgress] = useState<ModelDownload | null>(null);
  const [switching, setSwitching] = useState(false);
  const [picked, setPicked] = useState<ReturnType<typeof pickResultView> | null>(null);
  const read = () => void commands.modelStatus().then((r) => setStatus(fromResult(r)));
  // 받기 진행이 오면 「받고 다음으로」가 남긴 옛 까닭을 비운다. 처음 건 콜백이라 지금 함수를 ref 로 본다.
  const downloadEvent = useRef(onDownloadEvent);
  downloadEvent.current = onDownloadEvent;
  useEffect(() => {
    read();
    const off = events.modelDownload.listen((e) => {
      downloadEvent.current();
      setProgress(e.payload);
      if (["finished", "cancelled", "failed"].includes(e.payload.phase)) read();
    });
    return () => void off.then((f) => f());
  }, []);
  // onboarding.md 「STT 모델 추천」: 먼저 `stt.default` 제공자의 `model` 을 저사양 모델로 저장하고 받는다.
  const switchToLowSpec = async () => {
    setSwitching(true);
    const result = await savePick({ kind: "low_spec_model" });
    setPicked(result);
    // 썼거나 이미 저사양 모델이면 받는다. 거부·실패면 받지 않는다(onboarding.md 「STT 모델 추천」).
    if (result.kind === "saved" || result.kind === "unchanged") {
      setProgress(null);
      await commands.startModelDownload(false);
    }
    read();
    setSwitching(false);
  };
  const downloading = progress != null && ["progress", "retrying", "verifying"].includes(progress.phase);
  // 아래 동작 줄의 주 단추를 고른다(`modelNextAction`). 읽는 중·읽기 실패면 「다음」.
  const action = modelNextAction(status.state === "ready" ? status.data : null, downloading);
  useEffect(() => onAction(action), [action, onAction]);
  if (status.state === "loading") return <Loading label={ob().model.checking} />;
  if (status.state === "error") return <ErrorState message={status.message} onRetry={read} />;
  const s = status.data;
  const model = s.model;
  const file = modelFileText(s.file);
  const shortfall = diskShortfall(s);
  const lowSpec = lowSpecOffer(s);
  const view = progress ? downloadView(progress) : null;
  return (
    <>
      <p className="lede">{ob().model.lede}</p>
      <Group>
        {model ? (
          <Row label={model.name} hint={ob().model.size(bytes(model.size_bytes), bytes(s.disk_free_bytes))}>
            {!downloading && <Badge tone={file.tone}>{file.label}</Badge>}
          </Row>
        ) : (
          <Row label={ob().model.notCatalog} hint={ob().model.notCatalogHint(s.provider)}>
            <Badge tone={file.tone}>{file.label}</Badge>
          </Row>
        )}
      </Group>
      {model && (
        <details className="hint">
          <summary>{ob().details}</summary>
          <dl className="facts">
            <div>
              <dt>{ob().model.quant}</dt>
              <dd>{model.quant}</dd>
            </div>
            <div>
              <dt>{ob().model.license}</dt>
              <dd>{model.license}</dd>
            </div>
          </dl>
        </details>
      )}
      {shortfall != null && (
        <p className="callout tone-error">{ob().model.shortfall(bytes(shortfall))}</p>
      )}
      {s.meets_spec === false && (
        <div className="callout tone-warn">
          <p>{ob().model.belowSpec}</p>
          {lowSpec && (
            <>
              <p>{ob().model.smaller(lowSpec.name, bytes(lowSpec.size_bytes))}</p>
              <div className="actions">
                <button type="button" disabled={downloading || switching} onClick={() => void switchToLowSpec()}>
                  {ob().model.useSmaller(lowSpec.name)}
                </button>
              </div>
            </>
          )}
          <PickResult result={picked} />
        </div>
      )}
      {s.file.state !== "ready" && model && (
        <div className="download">
          <div className="actions">
            <button type="button" disabled={downloading} onClick={() => void commands.startModelDownload(false)}>
              {s.file.state === "partial" ? ob().model.resume : ob().model.download}
            </button>
            {downloading && (
              <button type="button" className="secondary" onClick={() => void commands.cancelModelDownload()}>
                {ob().model.stop}
              </button>
            )}
          </div>
          {view && (
            <>
              {view.percent != null && (
                <div
                  className="meter"
                  role="progressbar"
                  aria-label={ob().model.progress}
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={view.percent}
                >
                  <i style={{ width: `${view.percent}%` }} />
                </div>
              )}
              <p className={`tone-text tone-${view.tone}`} role="status">
                {view.text}
              </p>
            </>
          )}
          <p className="hint">{ob().model.moveOn}</p>
        </div>
      )}
      {startError && <ErrorState message={startError} />}
    </>
  );
}

function PracticeStep({ readiness, onAllDone }: { readiness: Readiness | null; onAllDone: () => void }) {
  const [info, setInfo] = useState<PracticeInfo | null>(null);
  const [results, setResults] = useState<{ status: string; latency: number | null; style: RecordStyle | null }[]>(
    [],
  );
  const [saved, setSaved] = useState<ReturnType<typeof pickResultView> | null>(null);
  const readInfo = () => void commands.practiceInfo().then((r) => r.status === "ok" && setInfo(r.data));
  // onboarding.md 「단축키 연습」: 바꾼 키는 바로 저장해 다음 연습부터 쓴다. 겹치면 저장하지 않고 이유를 보인다.
  const saveKeys = async (keys: string) => {
    setSaved(await savePick({ kind: "record_keys", keys }));
    readInfo();
  };
  useEffect(() => {
    readInfo();
    const off = events.dictationFinished.listen((e) =>
      setResults((list) => [
        ...list,
        { status: e.payload.status, latency: e.payload.latency_ms, style: e.payload.record_style },
      ]),
    );
    return () => void off.then((f) => f());
  }, []);
  const tasks = info ? practiceTasks(info.record_mode, results) : [];
  // 과제를 모두 했으면 이 단계를 마친 것이다(`nextOutcome`).
  const allDone = tasks.length > 0 && tasks.every((task) => task.done);
  const allDoneNow = useRef(onAllDone);
  allDoneNow.current = onAllDone;
  useEffect(() => {
    if (allDone) allDoneNow.current();
  }, [allDone]);
  if (!practiceOpen(readiness)) {
    return (
      <div className="callout tone-info">
        <p>{ob().practice.notReady}</p>
        <a href={hrefOf(onboardingRoute("model"))}>{ob().practice.goModel}</a>
      </div>
    );
  }
  const keys = info?.record_keys;
  return (
    <>
      <p className="lede">{ob().practice.lede}</p>
      <Group>
        <Row label={ob().practice.hotkey} hint={info ? modeLabel(info.record_mode) : undefined}>
          {keys ? <kbd>{keyLabel(keys, isMac)}</kbd> : <Badge tone="error">{ob().practice.noHotkey}</Badge>}
        </Row>
        {tasks.map((task) => (
          <Row key={task.style} label={task.text}>
            {task.done ? (
              <span className="permission-check" title={ob().practice.done}>
                <Icon name="check" />
                <span className="visually-hidden">{ob().practice.done}</span>
              </span>
            ) : (
              <Badge tone="info">{ob().practice.todo}</Badge>
            )}
          </Row>
        ))}
      </Group>
      <textarea className="practice" placeholder={ob().practice.placeholder} rows={4} />
      {results.length > 0 && (
        <ul className="results">
          {results.map((r, i) => (
            <li key={i}>
              {ob().practice.result(i + 1, r.latency)}
            </li>
          ))}
        </ul>
      )}
      <HotkeyRecorder onKeys={saveKeys} />
      <PickResult result={saved} />
    </>
  );
}

/**
 * 8단계 「다른 앱에서 해 보기」(onboarding.md 「단계」 「성공하면 그렇다고 보인다」). 녹음 단축키를 보이고, 받아쓰기가 끝날
 * 때마다 결과를 나눠 알린다(`tryElsewhereResult`): 다른 앱에 들어감, Talkloft 창에 들어감, 클립보드에만 남음, 들어갔는지
 * 확인하지 못함. 다른 앱에 들어갔을 때만 이 단계를 마친 것이다.
 */
function TryElsewhereStep({ readiness, onInserted }: { readiness: Readiness | null; onInserted: () => void }) {
  const [result, setResult] = useState<TryResult | null>(null);
  const [info, setInfo] = useState<PracticeInfo | null>(null);
  useEffect(() => {
    void commands.practiceInfo().then((r) => r.status === "ok" && setInfo(r.data));
    let left = false;
    const off = events.dictationFinished.listen((e) => {
      // 들어간 순간 이 창이 앞에 있었으면 붙여넣기 키가 이 창으로 갔다. 늦게 돌아온 확인은 단계를 떠났으면 버린다.
      void getCurrentWindow()
        .isFocused()
        .catch(() => false)
        .then((focused) => {
          const next = tryElsewhereResult(e.payload.status, focused);
          if (!left && next) setResult(next);
        });
    });
    return () => {
      left = true;
      void off.then((f) => f());
    };
  }, []);
  const insertedNow = useRef(onInserted);
  insertedNow.current = onInserted;
  useEffect(() => {
    if (result === "inserted") insertedNow.current();
  }, [result]);
  const keys = info?.record_keys;
  const shown = result ? tryResultView(result) : null;
  return (
    <>
      <p className="lede">{ob().tryElsewhere.lede}</p>
      <Group>
        <Row label={ob().practice.hotkey} hint={info ? modeLabel(info.record_mode) : undefined}>
          {keys ? <kbd>{keyLabel(keys, isMac)}</kbd> : info && <Badge tone="error">{ob().practice.noHotkey}</Badge>}
        </Row>
      </Group>
      {shown ? (
        <p className={`callout tone-${shown.tone}`} role="status">
          {shown.text}
        </p>
      ) : (
        <p className="hint">{ob().tryElsewhere.pill}</p>
      )}
      <p className="hint">{isMac ? ob().tryElsewhere.menuBarMac : ob().tryElsewhere.trayWindows}</p>
      <h2>{ob().tryElsewhere.todos}</h2>
      <ReadinessList readiness={readiness} />
    </>
  );
}

function tryResultView(result: TryResult): { text: string; tone: "ok" | "warn" } {
  const text = ob().tryElsewhere;
  switch (result) {
    case "inserted":
      return { text: text.inserted, tone: "ok" };
    case "own_window":
      return { text: text.ownWindow, tone: "warn" };
    case "clipboard_only":
      return { text: text.clipboardOnly(isMac ? "⌘V" : "Ctrl+V"), tone: "warn" };
    case "unconfirmed":
      return { text: text.unconfirmed, tone: "warn" };
  }
}

/**
 * 9단계 업데이트 자동 확인(distribution.md 「자동 업데이트」, D-25). 고르는 그 자리에서 설정 창 「정보」와 같은 쓰기
 * (`set_auto_update_check`)로 저장한다. 처음 값은 꺼짐이고, 무엇이 어디로 가는지(GitHub 에 IP 가 보임)를 함께 보인다.
 */
function UpdatesStep() {
  const text = t().about.update;
  const [on, setOn] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    void commands.updateStatus().then((r) => setOn(r.status === "ok" ? r.data.auto_check : false));
  }, []);
  const pick = (next: boolean) => {
    const before = on;
    setError(null);
    setOn(next);
    void commands.saveSetting({ kind: "set_auto_update_check", on: next }).then((r) => {
      const shown = savedMessage(r.status === "ok" ? r.data : r);
      if (shown.tone === "error") {
        setOn(before);
        setError(shown.text);
      }
    });
  };
  return (
    <>
      <p className="lede">{ob().updates.lede}</p>
      <Group>
        <Row label={text.auto} hint={text.autoHint}>
          {on != null && <Switch label={text.auto} checked={on} onChange={pick} />}
        </Row>
      </Group>
      <p className="hint">{text.manualHint}</p>
      {error && (
        <p className="tone-text tone-error" role="alert">
          {ob().updates.saveFailed}: {error}
        </p>
      )}
    </>
  );
}

type LlmChoice = "local" | "api" | "none";

/**
 * 6단계 정리 방식(onboarding.md 「정리 방식(LLM)」): 로컬 서버 → 「로컬만」(주소·모델), API → 「API만」(키), LLM 없이 →
 * `[]`. 설정 화면 「정리 방식」과 같은 키를 같은 쓰기 경로(`saveOnboardingPick`)로 저장하고, 지금 값과 같으면 쓰지 않는다.
 * 「API 먼저, 실패하면 로컬」은 설정 화면에서 고른다.
 */
function LlmStep() {
  const [view, setView] = useState<Load<ScreenView>>({ state: "loading" });
  const read = () => void commands.settingsScreen().then((r) => setView(fromResult(r)));
  const [below, setBelow] = useState<boolean | null>(null);
  const [choice, setChoice] = useState<LlmChoice | null>(null);
  useEffect(() => {
    read();
    void commands.llmMemoryBelowRecommended().then((r) => r.status === "ok" && setBelow(r.data));
  }, []);
  if (view.state === "loading") return <Loading label={ob().llm.loading} />;
  if (view.state === "error") return <ErrorState message={view.message} onRetry={read} />;
  const llm = view.data.llm;
  const choices: { value: LlmChoice | ""; label: string; hint: string }[] = [
    { value: "local", label: ob().llm.local, hint: ob().llm.localHint },
    { value: "api", label: ob().llm.api, hint: ob().llm.apiHint },
    { value: "none", label: ob().llm.none, hint: ob().llm.noneHint },
  ];
  return (
    <>
      <p className="lede">{ob().llm.lede}</p>
      <p className="hint">{ob().llm.now(llmMethodLabel(llm.method, llm.chain))}</p>
      {/* 여기서 고르는 것은 아래 칸을 여는 것뿐이고 쓰지 않는다. 저장은 각 칸의 단추가 한다(고르는 그 자리에서 저장). */}
      <Split<LlmChoice | "">
        label={ob().llm.method}
        options={choices}
        value={choice ?? ""}
        onChange={(v) => v && setChoice(v)}
      />
      {choice && <p className="hint">{choices.find((c) => c.value === choice)?.hint}</p>}
      {choice === "local" && <LocalLlmChoice below={below} onSaved={read} />}
      {choice === "api" && <ApiLlmChoice llm={llm} onSaved={read} />}
      {choice === "none" && <NoLlmChoice onSaved={read} />}
      <p className="hint">{ob().llm.apiThenLocal}</p>
    </>
  );
}

function LocalLlmChoice({ below, onSaved }: { below: boolean | null; onSaved: () => void }) {
  const [probes, setProbes] = useState<LocalServerProbe[] | null>(null);
  const [finding, setFinding] = useState(false);
  const [server, setServer] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState<ReturnType<typeof pickResultView> | null>(null);
  const find = async () => {
    setFinding(true);
    setProbes(await commands.findLocalLlmServers());
    setFinding(false);
  };
  const found = probes ? foundServers(probes) : null;
  const picked = found?.found.find((s) => s.baseUrl === server) ?? null;
  // 주소 → 모델 → 방식 차례로. 앞이 거부되면 멈춘다.
  const use = async (baseUrl: string, model: string) => {
    setSaving(true);
    const result = await savePicksInOrder(
      [
        { kind: "local_llm_server", base_url: baseUrl } as const,
        { kind: "local_llm_model", model } as const,
        { kind: "llm_method", method: "local_only" } as const,
      ],
      savePick,
    );
    setSaved(result);
    setSaving(false);
    onSaved();
  };
  return (
    <div className="form">
      {lowMemoryWarning("local_only", below) && <p className="callout tone-warn">{lowMemoryText()}</p>}
      <div className="actions">
        <button type="button" disabled={finding} onClick={() => void find()}>
          {finding ? ob().llm.finding : ob().llm.find}
        </button>
      </div>
      {found && !found.none && (
        <ul className="server-list" aria-label={ob().llm.found}>
          {found.found.map((s) => (
            <li key={s.baseUrl}>
              <label className="check">
                <input type="radio" name="onboarding-server" checked={server === s.baseUrl} onChange={() => setServer(s.baseUrl)} />
                <span>
                  {s.name} <code>{s.baseUrl}</code> <span className="hint">{ob().llm.modelCount(s.models.length)}</span>
                </span>
              </label>
            </li>
          ))}
        </ul>
      )}
      {found?.none && <NotFound />}
      {picked && (
        <>
          <h2>{ob().llm.models}</h2>
          {picked.models.length === 0 ? (
            <p className="hint">{ob().llm.noModels}</p>
          ) : (
            <ul className="server-list" aria-label={ob().llm.models}>
              {picked.models.map((m) => (
                <li key={m}>
                  <span>{m}</span>
                  <button type="button" className="secondary" disabled={saving} onClick={() => void use(picked.baseUrl, m)}>
                    {ob().llm.useModel}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
      <PickResult result={saved} />
    </div>
  );
}

function ApiLlmChoice({ llm, onSaved }: { llm: LlmView; onSaved: () => void }) {
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [check, setCheck] = useState<KeyCheck | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState<ReturnType<typeof pickResultView> | null>(null);
  // 「설정 도우미 다시 실행」에서 키가 이미 있으면 다시 넣지 않고 「API만」을 고를 수 있게 키 상태를 읽는다.
  const [keys, setKeys] = useState<ApiKeyView[] | null>(null);
  useEffect(() => {
    void commands.apiKeys().then((r) => r.status === "ok" && setKeys(r.data));
  }, []);
  const chooseApi = async () => {
    setSaved(await savePick({ kind: "llm_method", method: "api_only" }));
    onSaved();
  };
  // 키를 확인한 뒤 결과와 상관없이 넣고(네트워크가 없을 수 있다), 방식을 「API만」으로 저장한다.
  const storeKey = async (name: string) => {
    setBusy(true);
    setError(null);
    const r = await commands.storeAndCheckApiKey(name, key);
    if (r.status === "ok") {
      setCheck(r.data.check);
      setKeys(r.data.keys);
      setKey("");
      await chooseApi();
    } else setError(commandErrorText(r.error));
    setBusy(false);
  };
  const checked = check ? keyCheckText(check) : null;
  return (
    <div className="form">
      <p className="callout tone-info">{apiTransmissionText()}</p>
      {!llm.api_defined ? (
        <p className="callout tone-warn">
          {ob().llm.noProviderBefore}
          <code>anthropic-fast</code>
          {ob().llm.noProviderAfter}
        </p>
      ) : (
        <>
          <p className="hint">
            {ob().llm.modelBefore}
            <code>{llm.api_model}</code>
            {ob().llm.modelAfter}
          </p>
          {llm.api_key && !llm.api_key_env ? (
            <form
              className="inline-form"
              onSubmit={(e) => {
                e.preventDefault();
                if (llm.api_key) void storeKey(llm.api_key);
              }}
            >
              <input
                type="password"
                autoComplete="off"
                spellCheck={false}
                aria-label={ob().llm.keyLabel}
                placeholder={ob().llm.keyPlaceholder}
                value={key}
                onChange={(e) => setKey(e.target.value)}
              />
              <button type="submit" disabled={busy || !key.trim()}>
                {busy ? ob().llm.checking : ob().llm.storeKey}
              </button>
              {apiKeyReady(keys, llm) && (
                <button type="button" className="secondary" disabled={busy} onClick={() => void chooseApi()}>
                  {ob().llm.useCurrentKey}
                </button>
              )}
            </form>
          ) : (
            <>
              <p className="hint">
                {llm.api_key ? ob().llm.envKey(llm.api_key) : ob().llm.noKey}
              </p>
              <div className="actions">
                <button type="button" onClick={() => void chooseApi()}>
                  {ob().llm.useApi}
                </button>
              </div>
            </>
          )}
          <p className="hint">{ob().llm.keyStored}</p>
          <details className="hint">
            <summary>{ob().details}</summary>
            {ob().llm.keyReference}
            <code>keychain:{llm.api_key ?? ob().llm.keyReferenceName}</code>
          </details>
        </>
      )}
      {checked && (
        <p className={`tone-text tone-${checked.tone}`} role="status">
          {checked.text}
        </p>
      )}
      {error && <ErrorState message={error} />}
      <PickResult result={saved} />
    </div>
  );
}

function NoLlmChoice({ onSaved }: { onSaved: () => void }) {
  const [saved, setSaved] = useState<ReturnType<typeof pickResultView> | null>(null);
  return (
    <div className="form">
      <div className="actions">
        <button
          type="button"
          onClick={() =>
            void savePick({ kind: "llm_method", method: "no_llm" }).then((r) => {
              setSaved(r);
              onSaved();
            })
          }
        >
          {ob().llm.noLlm}
        </button>
      </div>
      <PickResult result={saved} />
    </div>
  );
}

/**
 * 7단계 프로필(onboarding.md 「프로필」, D-49): 프로필마다 이름, 켜짐, 기본 표시, 이 기기에 설치된 맞는 앱 이름, 전용
 * 단축키를 보이고 켜기·끄기만 한다. 켜고 끄기는 `enabled` 를 쓰기 경로로 저장하고, 지금 값과 같으면 쓰지 않는다. 다른
 * 칸은 설정 화면 「프로필」로 안내한다. 설치된 앱 목록은 이 단계를 열 때 한 번 읽는다.
 */
function ProfilesStep() {
  const [view, setView] = useState<Load<ScreenView>>({ state: "loading" });
  const [installed, setInstalled] = useState<InstalledAppView[] | null>(null);
  const [saved, setSaved] = useState<{ id: string; result: ReturnType<typeof pickResultView> } | null>(null);
  const read = () => void commands.settingsScreen().then((r) => setView(fromResult(r)));
  useEffect(() => {
    read();
    void commands.installedApps().then((r) => setInstalled(r.status === "ok" ? r.data : []));
  }, []);
  if (view.state === "loading") return <Loading label={ob().profiles.loading} />;
  if (view.state === "error") return <ErrorState message={view.message} onRetry={read} />;
  const profiles = view.data.profiles.profiles;
  const toggle = async (id: string, enabled: boolean) => {
    const result = await savePick({ kind: "profile_enabled", id, enabled });
    setSaved({ id, result });
    read();
  };
  return (
    <>
      <p className="lede">{ob().profiles.lede}</p>
      {profiles.length === 0 ? (
        <p className="hint">{ob().profiles.empty}</p>
      ) : (
        <Group title={ob().profiles.title} count={profiles.length}>
          {profiles.map((p) => (
            <Row
              key={p.id}
              label={
                <>
                  {profileName(p)} {p.is_default && <Badge tone="info">{ob().profiles.default}</Badge>}
                </>
              }
              hint={
                <>
                  {ob().profiles.apps(installed == null ? ob().profiles.checking : matchedAppsText(p.macos_bundle, installed))}
                  {p.hotkey && ob().profiles.hotkey(profileHotkeyText(p, isMac))}
                </>
              }
              note={
                saved?.id === p.id
                  ? { text: saved.result.text, tone: saved.result.tone, details: saved.result.messages }
                  : null
              }
            >
              <Switch
                checked={p.enabled}
                onChange={(enabled) => void toggle(p.id, enabled)}
                label={p.enabled ? ob().profiles.on : ob().profiles.off}
              />
            </Row>
          ))}
        </Group>
      )}
      <p className="hint">
        {ob().profiles.footBefore}
        <a href={hrefOf(ROUTES.profiles)}>{ob().profiles.footLink}</a>
        {ob().profiles.footAfter}
      </p>
    </>
  );
}
