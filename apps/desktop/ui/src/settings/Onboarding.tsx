import { useEffect, useState } from "react";
import {
  commands,
  events,
  type InputDevices,
  type ModelStatus,
  type OnboardingState,
  type OnboardingStep,
  type Permissions,
  type PracticeInfo,
  type Readiness,
} from "../bindings";
import { bytes } from "../format";
import { go, ReadinessList, useReadiness } from "./shared";

/** onboarding.md 「단계」 중 1단계 범위(1~5, 8). 6(LLM)·7(프로필)은 3·4단계에서 더한다. */
const ORDER: OnboardingStep[] = ["intro", "permissions", "microphone", "model", "practice", "try_elsewhere"];

const TITLES: Record<OnboardingStep, string> = {
  intro: "무엇이 어디로 가나요",
  permissions: "권한",
  microphone: "마이크",
  model: "STT 모델",
  practice: "단축키 연습",
  try_elsewhere: "다른 앱에서 해 보기",
};

/** 할 일이 있는 단계. 설정 파일을 직접 준비한 경우(`missing_only`) 이 단계와 마지막 단계만 보인다. */
function stepsToShow(state: OnboardingState | null, readiness: Readiness | null): OnboardingStep[] {
  if (state?.mode !== "missing_only") return ORDER;
  const todo = new Set(readiness?.todos.map((t) => t.step) ?? []);
  return ORDER.filter((s) => todo.has(s) || s === "try_elsewhere");
}

export function Onboarding({ step }: { step?: string }) {
  const [state, setState] = useState<OnboardingState | null>(null);
  const readiness = useReadiness();
  useEffect(() => {
    void commands.onboardingState().then((r) => r.status === "ok" && setState(r.data));
  }, []);

  const steps = stepsToShow(state, readiness);
  const current = (ORDER.includes(step as OnboardingStep) ? step : steps[0]) as OnboardingStep;
  const index = steps.indexOf(current);
  const next = steps[index + 1];

  const finish = async (status: "done" | "skipped") => {
    const r = await commands.recordOnboardingStep(current, status);
    if (r.status === "ok") setState(r.data);
    if (next) go(`/onboarding/${next}`);
  };

  return (
    <section>
      <ol className="steps">
        {steps.map((s) => (
          <li key={s} className={s === current ? "current" : ""}>
            <a href={`#/onboarding/${s}`}>{TITLES[s]}</a>
            {state?.steps.find((v) => v.step === s)?.status === "skipped" ? " (건너뜀)" : ""}
          </li>
        ))}
      </ol>
      <h1>{TITLES[current]}</h1>
      <Step step={current} readiness={readiness} />
      <div className="row">
        {current === "try_elsewhere" ? (
          <button
            onClick={() =>
              void commands.recordOnboardingStep(current, "done").then(() =>
                commands.completeOnboarding().then(() => go("/")),
              )
            }
          >
            안내 마치기
          </button>
        ) : (
          <>
            <button onClick={() => void finish("done")}>다음</button>
            <button className="secondary" onClick={() => void finish("skipped")}>
              건너뛰기
            </button>
          </>
        )}
      </div>
      <h2>준비 상태</h2>
      <ReadinessList readiness={readiness} />
    </section>
  );
}

function Step({ step, readiness }: { step: OnboardingStep; readiness: Readiness | null }) {
  switch (step) {
    case "intro":
      return (
        <div>
          <p>오디오는 이 컴퓨터에서만 처리해요. 녹음 파일을 디스크에 저장하지 않아요.</p>
          <p>받아쓴 텍스트와 기록은 이 컴퓨터의 데이터 폴더에만 있어요.</p>
          <p>나중에 API 로 정리하기를 고르면, 받아쓴 텍스트만 그 회사로 가요(지금은 정리하지 않아요).</p>
        </div>
      );
    case "permissions":
      return <PermissionsStep readiness={readiness} />;
    case "microphone":
      return <MicrophoneStep />;
    case "model":
      return <ModelStep />;
    case "practice":
      return <PracticeStep readiness={readiness} />;
    case "try_elsewhere":
      return (
        <p>메모장이나 메신저 같은 다른 앱의 입력 칸에서 단축키를 누르고 말해 보세요. 그 앱에 바로 입력돼요.</p>
      );
  }
}

const PERMISSION_TEXT: Record<string, string> = {
  granted: "켜짐",
  denied: "꺼짐",
  not_determined: "아직 묻지 않음",
  restricted: "바꿀 수 없음(기기 관리)",
  not_required: "필요 없음",
  unknown: "알 수 없음",
};

function PermissionsStep({ readiness }: { readiness: Readiness | null }) {
  const [permissions, setPermissions] = useState<Permissions | null>(null);
  useEffect(() => {
    // 사용자가 시스템 설정에서 권한을 켜면 1초 안에 알아챈다(onboarding.md 「권한 (macOS)」).
    const read = () => void commands.permissionStatus().then(setPermissions);
    read();
    const timer = window.setInterval(read, 1000);
    return () => window.clearInterval(timer);
  }, []);
  const restart = readiness?.todos.some(
    (t) => t.item.kind === "hotkeys_not_started" && t.item.restart_suggested,
  );
  return (
    <div>
      <table>
        <tbody>
          <tr>
            <th>마이크</th>
            <td>녹음</td>
            <td>{permissions ? PERMISSION_TEXT[permissions.microphone] : "…"}</td>
            <td>
              <button
                onClick={() =>
                  // 마이크를 한 번 열면 시스템이 권한을 묻는다. 이미 거절했으면 설정 화면을 연다.
                  permissions?.microphone === "not_determined"
                    ? void commands.startLevelPreview().then(() => commands.stopLevelPreview())
                    : void commands.openPermissionSettings("microphone")
                }
              >
                {permissions?.microphone === "not_determined" ? "권한 요청" : "설정 열기"}
              </button>
            </td>
          </tr>
          {permissions?.accessibility !== "not_required" && (
            <tr>
              <th>접근성</th>
              <td>단축키, 붙여넣기 키, 창 제목</td>
              <td>{permissions ? PERMISSION_TEXT[permissions.accessibility] : "…"}</td>
              <td>
                <button onClick={() => void commands.openPermissionSettings("accessibility")}>설정 열기</button>
              </td>
            </tr>
          )}
        </tbody>
      </table>
      {restart && (
        <p>
          권한을 켰는데 단축키가 등록되지 않았어요.{" "}
          <button onClick={() => void commands.retryHotkeys()}>다시 시도</button>{" "}
          <button onClick={() => void commands.restartApp()}>앱 다시 시작</button>
        </p>
      )}
    </div>
  );
}

function MicrophoneStep() {
  const [devices, setDevices] = useState<InputDevices | null>(null);
  const [level, setLevel] = useState(0);
  const [peak, setPeak] = useState(0);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    void commands.inputDevices().then((r) => (r.status === "ok" ? setDevices(r.data) : setError(r.error)));
    void commands.startLevelPreview().then((r) => r.status === "error" && setError(r.error));
    const off = events.audioLevels.listen((e) => {
      const values = e.payload.map((v) => v ?? 0);
      const v = values.length ? Math.max(...values) : 0;
      setLevel(v);
      setPeak((p) => Math.max(p, v));
    });
    return () => {
      void off.then((f) => f());
      void commands.stopLevelPreview();
    };
  }, []);
  return (
    <div>
      <p>
        녹음 장치: <b>{devices?.configured ?? "…"}</b> (설정 파일 <code>audio.input_device</code>)
      </p>
      <ul>
        {devices?.devices.map((d) => (
          <li key={d.name}>
            {d.name}
            {d.is_default ? " (시스템 기본)" : ""}
          </li>
        ))}
      </ul>
      <p>말해 보세요. 막대가 움직이면 소리가 들어오고 있어요.</p>
      <div className="meter">
        <i style={{ width: `${Math.min(100, level * 100)}%` }} />
      </div>
      {peak === 0 && (
        <p>
          소리가 전혀 안 들어오면 마이크 개인정보 설정을 확인하세요.{" "}
          <button onClick={() => void commands.openPermissionSettings("microphone")}>설정 열기</button>
        </p>
      )}
      {error && <p className="error">{error}</p>}
    </div>
  );
}

function ModelStep() {
  const [status, setStatus] = useState<ModelStatus | null>(null);
  const [progress, setProgress] = useState<string | null>(null);
  useEffect(() => {
    const read = () => void commands.modelStatus().then((r) => r.status === "ok" && setStatus(r.data));
    read();
    const off = events.modelDownload.listen((e) => {
      const p = e.payload;
      if (p.phase === "progress" && p.total) setProgress(`${Math.floor(((p.downloaded ?? 0) / p.total) * 100)}%`);
      else if (p.phase === "verifying") setProgress("확인 중");
      else if (p.phase === "retrying") setProgress(`다시 시도 (${p.attempt})`);
      else if (p.phase === "failed") setProgress(`실패: ${p.detail}`);
      else {
        setProgress(p.phase === "finished" ? "받음" : "취소함");
        read();
      }
    });
    return () => void off.then((f) => f());
  }, []);
  if (!status) return <p>…</p>;
  const model = status.model;
  return (
    <div>
      {model ? (
        <p>
          <b>{model.name}</b> ({model.quant}, {bytes(model.size_bytes)}, {model.license}) · 남은 공간{" "}
          {bytes(status.disk_free_bytes)}
        </p>
      ) : (
        <p>설정의 STT 제공자 <code>{status.provider}</code> 는 받을 모델이 아니에요.</p>
      )}
      {status.meets_spec === false && (
        <p className="warn">
          이 기기는 권장 사양(Apple Silicon 16GB / NVIDIA VRAM 8GB) 미만이에요.
          {status.low_spec_alternative &&
            ` 느리면 설정 파일에서 ${status.low_spec_alternative.name}(${bytes(status.low_spec_alternative.size_bytes)})로 바꿔 보세요.`}
        </p>
      )}
      <p>상태: {status.file.state === "invalid" ? status.file.detail : status.file.state}</p>
      {status.file.state !== "ready" && model && (
        <div className="row">
          <button onClick={() => void commands.startModelDownload()}>받기</button>
          <button className="secondary" onClick={() => void commands.cancelModelDownload()}>
            멈추기
          </button>
          {progress && <span>{progress}</span>}
        </div>
      )}
      <p>받는 동안 다음 단계로 넘어가도 돼요.</p>
    </div>
  );
}

function PracticeStep({ readiness }: { readiness: Readiness | null }) {
  const [info, setInfo] = useState<PracticeInfo | null>(null);
  const [latency, setLatency] = useState<number | null>(null);
  useEffect(() => {
    void commands.practiceInfo().then((r) => r.status === "ok" && setInfo(r.data));
    const off = events.dictationFinished.listen((e) => setLatency(e.payload.latency_ms));
    return () => void off.then((f) => f());
  }, []);
  const modelReady = !readiness?.todos.some((t) => t.step === "model");
  if (!modelReady) return <p>STT 모델이 준비되면 연습할 수 있어요.</p>;
  return (
    <div>
      <p>
        녹음 단축키: <b>{info?.record_keys ?? "없음"}</b> ({info?.record_mode})
      </p>
      <ol>
        <li>단축키를 누른 채 말하고 떼세요(누르는 동안 녹음).</li>
        <li>단축키를 짧게 한 번 누르고 말한 뒤, 다시 한 번 누르세요(핸즈프리).</li>
      </ol>
      <textarea placeholder="여기를 누르고 단축키로 말해 보세요" rows={4} />
      {latency != null && <p>키를 뗀 뒤 입력까지 {latency} ms</p>}
    </div>
  );
}
