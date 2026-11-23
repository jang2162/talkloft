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
  STEP_TITLES,
  stepMark,
  stepNav,
  stepProgress,
  stepsToShow,
  withMicRequest,
} from "./logic";
import { NotFound } from "./Cleanup";
import { HotkeyRecorder } from "./HotkeyRecorder";
import type { IconName } from "../iconPaths";
import { LevelBars } from "./Preferences";
import { dictationRecording, LEVEL_PREVIEW_QUEUE, levelPreviewController } from "./prefsLogic";
import {
  API_TRANSMISSION_TEXT,
  apiKeyReady,
  matchedAppsText,
  profileHotkeyText,
  profileName,
  foundServers,
  keyCheckText,
  llmMethodLabel,
  LOW_MEMORY_TEXT,
  lowMemoryWarning,
} from "./screen";
import { Badge, ErrorState, go, isMac, Loading, ReadinessList } from "./shared";
import { Group, Icon, Row, RowNoteView, Split, Switch } from "./ui";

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
  const complete = async () => {
    await commands.recordOnboardingStep(current, "done");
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
          시작하기
        </p>
        <ol className="wizard-steps" aria-label="안내 단계">
          {steps.map((s, i) => {
            const mark = stepMark(s, current, statusOf(s));
            return (
              <li key={s} className={`step-${mark}`}>
                <a href={hrefOf(onboardingRoute(s))} aria-current={mark === "current" ? "step" : undefined}>
                  <span className="step-no" aria-hidden="true">
                    {mark === "done" ? <Icon name="check" /> : i + 1}
                  </span>
                  <span className="step-title">{STEP_TITLES[s]}</span>
                  {mark === "done" && <span className="visually-hidden">마침</span>}
                  {mark === "skipped" && <span className="step-note">건너뜀</span>}
                </a>
              </li>
            );
          })}
        </ol>
      </aside>

      <main className="wizard-main" ref={body}>
        <div className="wizard-top">
          {/* 닫기만 한다. 설정도 단계 기록도 쓰지 않아 다음 실행은 기록 없는 첫 단계부터 연다(D-68). */}
          <button type="button" className="ghost" onClick={() => go(ROUTES.home)}>
            나중에 하기
          </button>
        </div>
        <div className="wizard-body">
          <h1>{STEP_TITLES[current]}</h1>
          <Step step={current} readiness={readiness} onGranted={() => void finish("done")} />
        </div>
      </main>

      <footer className="wizard-actions">
        <button type="button" className="secondary" disabled={!prev} onClick={() => prev && go(onboardingRoute(prev))}>
          이전
        </button>
        <div className="wizard-progress">
          <div
            className="wizard-progress-track"
            role="progressbar"
            aria-label="안내 진행"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={progress.percent}
            aria-valuetext={progress.text}
          >
            <i style={{ width: `${progress.percent}%` }} />
          </div>
          <small aria-hidden="true">{progress.text}</small>
        </div>
        {current === "try_elsewhere" ? (
          <button type="button" onClick={() => void complete()}>
            안내 마치기
          </button>
        ) : (
          <>
            <button type="button" className="ghost" onClick={() => void finish("skipped")}>
              건너뛰기
            </button>
            <button type="button" onClick={() => void finish("done")}>
              다음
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
}: {
  step: OnboardingStep;
  readiness: Readiness | null;
  onGranted: () => void;
}) {
  switch (step) {
    case "intro":
      return <IntroStep />;
    case "permissions":
      return <PermissionsStep readiness={readiness} onGranted={onGranted} />;
    case "microphone":
      return <MicrophoneStep />;
    case "model":
      return <ModelStep />;
    case "practice":
      return <PracticeStep readiness={readiness} />;
    case "llm":
      return <LlmStep />;
    case "profiles":
      return <ProfilesStep />;
    case "try_elsewhere":
      return <TryElsewhereStep readiness={readiness} />;
  }
}

function IntroStep() {
  return (
    <>
      <p className="lede">받아쓰기에 필요한 것을 차례로 갖춰요. 어느 단계든 건너뛰고 나중에 채울 수 있어요.</p>
      <Group>
        <Row label="목소리" hint="이 컴퓨터에서만 받아써요. 녹음은 메모리에만 두고 디스크에 저장하지 않아요." />
        <Row label="받아쓴 텍스트와 기록" hint="이 컴퓨터의 데이터 폴더에만 있어요." />
        <Row
          label="나중에 API 로 정리하기를 고르면"
          hint="받아쓴 텍스트만 그 회사로 가요. 목소리는 가지 않아요. 정리 방식은 6단계에서 골라요."
        />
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
      <p className="lede">
        두 가지만 써요. 화면 기록이나 입력 모니터링은 묻지 않아요. 허용하면 저절로 다음 단계로 넘어가요.
      </p>
      <Group>
        <PermissionRow
          icon="mic"
          name="마이크"
          reason="녹음"
          permission={mic}
          card={permissionCard("microphone", mic, micRequest)}
          onRequest={() => void requestMicrophone()}
          onSettings={() => void commands.openPermissionSettings("microphone")}
        />
        {ax !== "not_required" && (
          <PermissionRow
            icon="key"
            name="접근성"
            reason="전역 단축키, 붙여넣기 키 보내기, 창 제목, 텍스트 커서 위치"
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
        <p className="hint">시스템 설정의 접근성 목록에서 Talkloft 를 켜면 이 화면이 알아채고 다음 단계로 가요.</p>
      )}
      {restartForAx && (
        <div className="callout tone-warn">
          <p>켰는데도 그대로면 앱을 다시 시작해야 반영돼요.</p>
          <div className="actions">
            <button type="button" onClick={() => void commands.restartApp()}>
              앱 다시 시작
            </button>
          </div>
        </div>
      )}
      {restart && (
        <div className="callout tone-warn">
          <p>권한은 켜졌지만 앱을 다시 시작해야 단축키가 켜져요.</p>
          <div className="actions">
            <button type="button" className="secondary" onClick={() => void commands.retryHotkeys()}>
              다시 시도
            </button>
            <button type="button" onClick={() => void commands.restartApp()}>
              앱 다시 시작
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
        <span className="permission-check" title="허용됨">
          <Icon name="check" />
          <span className="visually-hidden">허용됨</span>
        </span>
      ) : card.kind === "request" ? (
        <button type="button" disabled={card.busy} onClick={onRequest}>
          {card.busy ? "요청 창에서 골라 주세요" : "권한 요청"}
        </button>
      ) : card.kind === "settings" ? (
        <button type="button" onClick={onSettings}>
          설정 열기
        </button>
      ) : null}
    </Row>
  );
}

/** 소리가 이만큼 들어오지 않으면 개인정보 설정을 의심한다(onboarding.md 「권한 (macOS)」의 Windows 문단). */
const SILENCE_HINT_AFTER_MS = 4000;

function MicrophoneStep() {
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
      <p className="lede">말해 보세요. 막대가 움직이면 소리가 들어오고 있어요.</p>
      <Group>
        <Row
          label="지금 들리는 소리"
          hint={heard ? "소리가 들어와요." : "말해 보면 막대가 움직여요"}
          note={error ? { text: error, tone: "error", details: [] } : null}
        >
          {/* 받아쓰기 녹음 중에는 알약이 같은 `audio-levels` 를 받으므로 이 막대는 비운다(기본 설정 「입력」 탭과 같다). */}
          <LevelBars levels={recording ? [] : levels} />
        </Row>
      </Group>
      {!heard && quiet && !error && (
        <div className="callout tone-warn">
          <p>소리가 전혀 들어오지 않아요. 마이크 권한이나 개인정보 설정에서 이 앱의 마이크 접근이 꺼져 있을 수 있어요.</p>
          <div className="actions">
            <button type="button" className="secondary" onClick={() => void commands.openPermissionSettings("microphone")}>
              설정 열기
            </button>
          </div>
        </div>
      )}

      <Group title="녹음 장치">
        {devices.state === "loading" && (
          <Row label="장치를 찾는 중이에요">
            <Loading label="장치를 찾는 중이에요" />
          </Row>
        )}
        {devices.state === "error" && (
          <Row label="장치 목록">
            <ErrorState message={devices.message} onRetry={readDevices} />
          </Row>
        )}
        {list?.choices.map((d) => (
          <Row key={d.name} label={d.label} hint={d.systemDefault ? "시스템 기본" : undefined}>
            {d.used ? (
              <Badge tone="ok">쓰는 중</Badge>
            ) : (
              <button
                type="button"
                className="secondary"
                aria-label={`${d.label} 쓰기`}
                disabled={saving}
                onClick={() => void choose(d.name)}
              >
                이 장치 쓰기
              </button>
            )}
          </Row>
        ))}
      </Group>
      {list?.missing && (
        <p className="callout tone-warn">설정한 장치 {list.missing} 이 지금 연결돼 있지 않아요. 다른 장치를 고르세요.</p>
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

function ModelStep() {
  const [status, setStatus] = useState<Load<ModelStatus>>({ state: "loading" });
  const [progress, setProgress] = useState<ModelDownload | null>(null);
  const [switching, setSwitching] = useState(false);
  const [picked, setPicked] = useState<ReturnType<typeof pickResultView> | null>(null);
  const read = () => void commands.modelStatus().then((r) => setStatus(fromResult(r)));
  useEffect(() => {
    read();
    const off = events.modelDownload.listen((e) => {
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
  if (status.state === "loading") return <Loading label="모델 상태를 확인하는 중이에요" />;
  if (status.state === "error") return <ErrorState message={status.message} onRetry={read} />;
  const s = status.data;
  const model = s.model;
  const file = modelFileText(s.file);
  const shortfall = diskShortfall(s);
  const lowSpec = lowSpecOffer(s);
  const downloading = progress != null && ["progress", "retrying", "verifying"].includes(progress.phase);
  const view = progress ? downloadView(progress) : null;
  return (
    <>
      <p className="lede">받아쓰기에 쓸 음성 인식 모델이에요. 한 번 받으면 이 컴퓨터에서만 돌아요.</p>
      <Group>
        {model ? (
          <Row label={model.name} hint={`${bytes(model.size_bytes)} · 남은 공간 ${bytes(s.disk_free_bytes)}`}>
            {!downloading && <Badge tone={file.tone}>{file.label}</Badge>}
          </Row>
        ) : (
          <Row label="받을 모델이 아니에요" hint={`설정의 STT 제공자 ${s.provider} 는 이 기기에서 받는 모델이 아니에요.`}>
            <Badge tone={file.tone}>{file.label}</Badge>
          </Row>
        )}
      </Group>
      {model && (
        <details className="hint">
          <summary>자세히</summary>
          <dl className="facts">
            <div>
              <dt>양자화</dt>
              <dd>{model.quant}</dd>
            </div>
            <div>
              <dt>라이선스</dt>
              <dd>{model.license}</dd>
            </div>
          </dl>
        </details>
      )}
      {shortfall != null && (
        <p className="callout tone-error">남은 공간이 {bytes(shortfall)} 모자라요. 공간을 비운 뒤 받으세요.</p>
      )}
      {s.meets_spec === false && (
        <div className="callout tone-warn">
          <p>이 기기는 권장 사양(Apple Silicon 16GB, 또는 NVIDIA VRAM 8GB) 미만이라 받아쓰기가 느릴 수 있어요.</p>
          {lowSpec && (
            <>
              <p>
                더 작은 {lowSpec.name}({bytes(lowSpec.size_bytes)})를 쓰면 빨라져요. 고르면 그 모델을 받아 써요.
              </p>
              <div className="actions">
                <button type="button" disabled={downloading || switching} onClick={() => void switchToLowSpec()}>
                  {lowSpec.name} 쓰기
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
              {s.file.state === "partial" ? "이어 받기" : "받기"}
            </button>
            {downloading && (
              <button type="button" className="secondary" onClick={() => void commands.cancelModelDownload()}>
                멈추기
              </button>
            )}
          </div>
          {view && (
            <>
              {view.percent != null && (
                <div
                  className="meter"
                  role="progressbar"
                  aria-label="받기 진행"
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
          <p className="hint">받는 동안 다음 단계로 넘어가도 돼요. 단축키 연습은 모델이 준비되면 열려요.</p>
        </div>
      )}
    </>
  );
}

function PracticeStep({ readiness }: { readiness: Readiness | null }) {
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
  if (!practiceOpen(readiness)) {
    return (
      <div className="callout tone-info">
        <p>STT 모델이 준비되면 연습할 수 있어요.</p>
        <a href={hrefOf(onboardingRoute("model"))}>모델 단계로 가기</a>
      </div>
    );
  }
  const keys = info?.record_keys;
  return (
    <>
      <p className="lede">이 창 안의 입력 칸에 받아써 봐요. 다른 앱으로 옮기지 않아도 처음부터 끝까지 확인할 수 있어요.</p>
      <Group>
        <Row label="녹음 단축키" hint={info ? modeLabel(info.record_mode) : undefined}>
          {keys ? <kbd>{keyLabel(keys, isMac)}</kbd> : <Badge tone="error">녹음 단축키가 없어요</Badge>}
        </Row>
        {info &&
          practiceTasks(info.record_mode, results).map((task) => (
            <Row key={task.style} label={task.text}>
              {task.done ? (
                <span className="permission-check" title="마침">
                  <Icon name="check" />
                  <span className="visually-hidden">마침</span>
                </span>
              ) : (
                <Badge tone="info">해 볼 것</Badge>
              )}
            </Row>
          ))}
      </Group>
      <textarea className="practice" placeholder="여기를 누르고 단축키로 말해 보세요" rows={4} />
      {results.length > 0 && (
        <ul className="results">
          {results.map((r, i) => (
            <li key={i}>
              {i + 1}번째: {r.latency != null ? `키를 뗀 뒤 입력까지 ${r.latency} ms` : "입력하지 않았어요"}
            </li>
          ))}
        </ul>
      )}
      <HotkeyRecorder onKeys={saveKeys} />
      <PickResult result={saved} />
    </>
  );
}

function TryElsewhereStep({ readiness }: { readiness: Readiness | null }) {
  const [inserted, setInserted] = useState(false);
  useEffect(() => {
    const off = events.dictationFinished.listen((e) => {
      if (e.payload.status === "inserted") setInserted(true);
    });
    return () => void off.then((f) => f());
  }, []);
  return (
    <>
      <p className="lede">
        메모장이나 메신저처럼 다른 앱의 입력 칸을 누른 뒤 단축키를 누르고 말해 보세요. 그 앱에 바로 입력돼요.
      </p>
      {inserted ? (
        <p className="callout tone-ok" role="status">
          입력됐어요. 이제 안내를 마쳐도 돼요.
        </p>
      ) : (
        <p className="hint">녹음하는 동안 화면에 작은 알약이 떠서 쓰는 프로필과 받아쓴 말을 보여 줘요.</p>
      )}
      <h2>남은 할 일</h2>
      <ReadinessList readiness={readiness} />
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
  if (view.state === "loading") return <Loading label="지금 설정을 읽는 중이에요" />;
  if (view.state === "error") return <ErrorState message={view.message} onRetry={read} />;
  const llm = view.data.llm;
  const choices: { value: LlmChoice | ""; label: string; hint: string }[] = [
    { value: "local", label: "로컬 서버", hint: "Ollama·LM Studio 로 이 컴퓨터 안에서 정리해요." },
    { value: "api", label: "API (Anthropic)", hint: "받아쓴 텍스트를 Anthropic 으로 보내 정리해요." },
    { value: "none", label: "LLM 없이", hint: "사전 치환까지만 해요. 나중에 설정 창에서 켤 수 있어요." },
  ];
  return (
    <>
      <p className="lede">받아쓴 말을 LLM 으로 다듬을지 골라요. 건너뛰면 지금 설정을 그대로 써요.</p>
      <p className="hint">지금: {llmMethodLabel(llm.method, llm.chain)}</p>
      {/* 여기서 고르는 것은 아래 칸을 여는 것뿐이고 쓰지 않는다. 저장은 각 칸의 단추가 한다(고르는 그 자리에서 저장). */}
      <Split<LlmChoice | "">
        label="정리 방식"
        options={choices}
        value={choice ?? ""}
        onChange={(v) => v && setChoice(v)}
      />
      {choice && <p className="hint">{choices.find((c) => c.value === choice)?.hint}</p>}
      {choice === "local" && <LocalLlmChoice below={below} onSaved={read} />}
      {choice === "api" && <ApiLlmChoice llm={llm} onSaved={read} />}
      {choice === "none" && <NoLlmChoice onSaved={read} />}
      <p className="hint">「API 먼저, 실패하면 로컬」은 설정 창의 「정리 방식」에서 골라요.</p>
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
      {lowMemoryWarning("local_only", below) && <p className="callout tone-warn">{LOW_MEMORY_TEXT}</p>}
      <div className="actions">
        <button type="button" disabled={finding} onClick={() => void find()}>
          {finding ? "찾는 중" : "로컬 서버 찾기"}
        </button>
      </div>
      {found && !found.none && (
        <ul className="server-list" aria-label="찾은 로컬 서버">
          {found.found.map((s) => (
            <li key={s.baseUrl}>
              <label className="check">
                <input type="radio" name="onboarding-server" checked={server === s.baseUrl} onChange={() => setServer(s.baseUrl)} />
                <span>
                  {s.name} <code>{s.baseUrl}</code> <span className="hint">모델 {s.models.length}개</span>
                </span>
              </label>
            </li>
          ))}
        </ul>
      )}
      {found?.none && <NotFound />}
      {picked && (
        <>
          <h2>모델</h2>
          {picked.models.length === 0 ? (
            <p className="hint">이 서버에 받은 모델이 없어요. 모델을 받은 뒤 다시 찾아 보세요.</p>
          ) : (
            <ul className="server-list" aria-label="모델">
              {picked.models.map((m) => (
                <li key={m}>
                  <span>{m}</span>
                  <button type="button" className="secondary" disabled={saving} onClick={() => void use(picked.baseUrl, m)}>
                    이 모델 쓰기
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
      <p className="callout tone-info">{API_TRANSMISSION_TEXT}</p>
      {!llm.api_defined ? (
        <p className="callout tone-warn">
          설정에 <code>anthropic-fast</code> 제공자가 없어 여기서 고를 수 없어요. 「가져오기·내보내기」로 넣어 주세요.
        </p>
      ) : (
        <>
          <p className="hint">
            모델 <code>{llm.api_model}</code>. 설정 창의 「정리 방식」에서 바꿀 수 있어요.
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
                aria-label="Anthropic API 키"
                placeholder="키 붙여넣기"
                value={key}
                onChange={(e) => setKey(e.target.value)}
              />
              <button type="submit" disabled={busy || !key.trim()}>
                {busy ? "확인하는 중" : "키 저장하고 확인"}
              </button>
              {apiKeyReady(keys, llm) && (
                <button type="button" className="secondary" disabled={busy} onClick={() => void chooseApi()}>
                  지금 키로 API만 쓰기
                </button>
              )}
            </form>
          ) : (
            <>
              <p className="hint">
                {llm.api_key
                  ? `키는 환경 변수 ${llm.api_key} 에서 읽어요.`
                  : "이 제공자는 키를 참조하지 않아요."}
              </p>
              <div className="actions">
                <button type="button" onClick={() => void chooseApi()}>
                  API만 쓰기
                </button>
              </div>
            </>
          )}
          <p className="hint">키는 OS 보안 저장소에만 넣고, 설정에는 참조(keychain:{llm.api_key ?? "이름"})만 남아요.</p>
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
          LLM 없이 쓰기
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
  if (view.state === "loading") return <Loading label="프로필을 읽는 중이에요" />;
  if (view.state === "error") return <ErrorState message={view.message} onRetry={read} />;
  const profiles = view.data.profiles.profiles;
  const toggle = async (id: string, enabled: boolean) => {
    const result = await savePick({ kind: "profile_enabled", id, enabled });
    setSaved({ id, result });
    read();
  };
  return (
    <>
      <p className="lede">
        앱마다 받아쓰기·정리를 다르게 하는 프로필이에요. 쓰지 않을 프로필은 꺼 두세요. 건너뛰면 지금 프로필을 그대로 써요.
      </p>
      {profiles.length === 0 ? (
        <p className="hint">프로필이 없어요. 모든 앱이 기본 설정으로 받아써요.</p>
      ) : (
        <Group title="프로필" count={profiles.length}>
          {profiles.map((p) => (
            <Row
              key={p.id}
              label={
                <>
                  {profileName(p)} {p.is_default && <Badge tone="info">기본</Badge>}
                </>
              }
              hint={
                <>
                  맞는 앱: {installed == null ? "확인하는 중" : matchedAppsText(p.macos_bundle, installed)}
                  {p.hotkey && ` · 전용 단축키: ${profileHotkeyText(p, isMac)}`}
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
                label={p.enabled ? "켜짐" : "꺼짐"}
              />
            </Row>
          ))}
        </Group>
      )}
      <p className="hint">
        대상 앱·모델·정리 방식 같은 다른 칸은 설정 창의 <a href={hrefOf(ROUTES.profiles)}>프로필</a>에서 고쳐요.
      </p>
    </>
  );
}
