import { type CSSProperties, useEffect, useLayoutEffect, useRef, useState } from "react";
import { commands, events, type PillState } from "../bindings";
import { elapsed } from "../format";
import { Icon } from "../Icon";
import { useT } from "../i18n/react";
import { useTheme } from "../theme";
import { levelBars, pillView, tailText, type PillHead, type PillPreview } from "./view";

const BARS = 14;
const MAC = navigator.platform.toLowerCase().includes("mac");

/**
 * 녹음 알약. 상태는 `pill-state`, 음량은 `audio-levels` 이벤트로 온다. 조각 텍스트는 이벤트에 싣지 않으므로
 * `pill-transcript-changed` 를 받으면 `pill_transcript` 명령으로 읽는다. 키 입력은 받지 않고(포커스를 갖지 않는 창), 클릭은
 * 녹음 중에만 온다(src-tauri `shell::pill`).
 */
export function Pill() {
  const [state, setState] = useState<PillState>({ state: "hidden" });
  const [levels, setLevels] = useState<number[]>([]);
  const [partial, setPartial] = useState("");
  const [now, setNow] = useState(() => Date.now());
  const theme = useTheme();
  // 화면 언어가 바뀌면 다시 그린다(D-70).
  const text = useT().pill;
  // 상태가 바뀐 뒤 도착한 앞 상태의 읽기 결과는 버린다(앞 녹음의 조각이 새 녹음에 남지 않게).
  const generation = useRef(0);
  const recordingId = useRef<string | null>(null);
  // 조각 텍스트가 한 줄을 넘쳤는지. 넘치면 앞을 잘라 끝을 보이고, 아니면 왼쪽부터 보인다.
  const partialBox = useRef<HTMLDivElement>(null);
  const partialLine = useRef<HTMLSpanElement>(null);
  const [overflowing, setOverflowing] = useState(false);
  useLayoutEffect(() => {
    const box = partialBox.current;
    const line = partialLine.current;
    setOverflowing(!!box && !!line && line.offsetWidth > box.clientWidth);
  }, [partial, state]);

  useEffect(() => {
    const readPartial = () => {
      const asked = generation.current;
      void commands.pillTranscript().then((r) => {
        if (r.status === "ok" && asked === generation.current) setPartial(r.data ?? "");
      });
    };
    const offState = events.pillState.listen((e) => {
      generation.current += 1;
      setState(e.payload);
      // 새 녹음이면 앞 녹음의 조각을 지우고, 이벤트보다 먼저 붙은 조각이 있으면 읽는다. 같은 녹음의 상태가 다시 온
      // 것이면(「미리보기」를 누름, 선택 텍스트가 붙음) 두어 깜박이지 않게 한다.
      const id = e.payload.state === "recording" ? e.payload.utterance_id : null;
      if (id === null || id !== recordingId.current) setPartial("");
      recordingId.current = id;
      if (id !== null) readPartial();
    });
    const offLevels = events.audioLevels.listen((e) => setLevels(e.payload.map((v) => v ?? 0)));
    const offPartial = events.pillTranscriptChanged.listen(readPartial);
    void commands.pillState().then((r) => {
      if (r.status !== "ok") return;
      setState(r.data);
      if (r.data.state !== "recording") return;
      recordingId.current = r.data.utterance_id;
      readPartial();
    });
    return () => {
      void offState.then((off) => off());
      void offLevels.then((off) => off());
      void offPartial.then((off) => off());
    };
  }, []);

  useEffect(() => {
    if (state.state !== "recording") return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 250);
    return () => window.clearInterval(timer);
  }, [state.state]);

  const view = pillView(state, theme, MAC);
  if (view.kind === "hidden") return null;
  if (view.kind === "notice") {
    return (
      <div className={`pill pill-notice tone-${view.tone}`} role="status">
        <span className="pill-notice-icon" aria-hidden>
          <Icon name={view.icon} />
        </span>
        <span className="pill-notice-body">
          <span className="pill-notice-text">{view.text}</span>
          {view.hint && (
            <small className="pill-notice-hint">
              {view.hint.keys && <kbd>{view.hint.keys}</kbd>}
              {view.hint.keys ? ` ${view.hint.text}` : view.hint.text}
            </small>
          )}
        </span>
      </div>
    );
  }
  if (view.kind === "processing") {
    return (
      <div
        className="pill pill-processing"
        style={{ "--profile": view.head.accent } as CSSProperties}
        role="status"
        aria-label={[view.head.name, view.stage, view.model].filter(Boolean).join(" · ")}
      >
        <div className="pill-row">
          <span className="pill-spinner" aria-hidden />
          <Head head={view.head} />
          <span className="pill-stage">{view.stage}</span>
          {view.model && <span className="pill-model">· {view.model}</span>}
        </div>
        <Progress step={view.progress.step} steps={view.progress.steps} />
      </div>
    );
  }
  return (
    // `key`: 앞 녹음의 단추에서 누르기 시작한 클릭이 다음 녹음의 단추에서 끝나지 않게 녹음마다 새로 그린다. 오른쪽 클릭의
    // 웹뷰 메뉴(다시 읽기 등)는 띄우지 않는다.
    <div
      key={view.utteranceId}
      className="pill pill-recording"
      style={{ "--profile": view.head.accent } as CSSProperties}
      role="status"
      onContextMenu={(e) => e.preventDefault()}
    >
      <div className="pill-row">
        <span className="pill-rec" role="img" aria-label={text.recording} />
        <Head head={view.head} />
        <span className="pill-levels" aria-hidden>
          {levelBars(levels, BARS).map((h, i) => (
            <i key={i} className={h > 40 ? "loud" : undefined} style={{ height: `${h}%` }} />
          ))}
        </span>
        <span className="pill-time" aria-label={text.elapsed}>
          {elapsed(now - (view.startedAt ?? now))}
        </span>
        <PillActions
          preview={view.preview}
          finishKeys={view.finishKeys}
          onTogglePreview={() => void commands.pillTogglePreview(view.utteranceId)}
          onFinish={() => void commands.pillFinish(view.utteranceId)}
        />
      </div>
      <div className="pill-row">
        <div ref={partialBox} className={overflowing ? "pill-partial overflowing" : "pill-partial"} aria-label={text.partial}>
          <span ref={partialLine}>
            {tailText(partial) || view.selection?.notice || (view.warming ? text.stage.loadingModel : text.listening)}
          </span>
        </div>
        {view.previewWaiting && <PillWaiting />}
        {view.selection && (
          <span className="pill-selection" title={view.selection.label} aria-label={view.selection.label}>
            <Icon name={view.selection.icon} />
            {view.selection.mark}
          </span>
        )}
      </div>
    </div>
  );
}

/** 조각 텍스트 곁에 따로 두어 말하는 동안에도 남는다. */
export function PillWaiting() {
  return <span className="pill-waiting">{useT().pill.previewWaiting}</span>;
}

/** 녹음 중 단추. 켜진 모양은 누른 순간이 아니라 다시 온 알약 상태를 따른다 — 단축키로 바꿔도 같다. */
export function PillActions({
  preview,
  finishKeys,
  onTogglePreview,
  onFinish,
}: {
  preview: PillPreview | null;
  finishKeys: string | null;
  onTogglePreview: () => void;
  onFinish: () => void;
}) {
  const text = useT().pill;
  return (
    <span className="pill-actions">
      {preview?.kind === "always" && <span className="pill-always">{text.opensInPreview}</span>}
      {preview?.kind === "toggle" && (
        <button type="button" className="pill-button" aria-pressed={preview.on} onClick={onTogglePreview}>
          {text.preview} {preview.keys && <kbd>{preview.keys}</kbd>}
        </button>
      )}
      <button type="button" className="pill-button" onClick={onFinish}>
        {text.done} {finishKeys && <kbd>{finishKeys}</kbd>}
      </button>
    </span>
  );
}

/**
 * 진행선: 끝난 단계는 채우고, 지금 단계 칸에서는 짧은 빛이 오간다(멈췄는지 도는지 보이게). 움직임 줄이기면 빛을 없애고
 * 지금 단계 칸을 옅게 채운 채 둔다(styles.css `.pill-progress`).
 */
function Progress({ step, steps }: { step: number; steps: number }) {
  const done = ((step - 1) / steps) * 100;
  return (
    <span className="pill-progress" aria-hidden>
      <span className="pill-progress-done" style={{ width: `${done}%` }} />
      <span className="pill-progress-current" style={{ left: `${done}%`, width: `${100 / steps}%` }} />
    </span>
  );
}

function Head({ head }: { head: PillHead }) {
  return (
    <span className="pill-head">
      <span className="pill-name" style={{ color: head.nameColor }}>
        {head.name}
      </span>
      <span className="pill-dot" aria-hidden />
      {head.pick && (
        <span className="pill-pick" title={head.pick.label} aria-label={head.pick.label}>
          {head.pick.mark}
        </span>
      )}
    </span>
  );
}
