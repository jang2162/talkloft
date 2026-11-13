import { type CSSProperties, useEffect, useLayoutEffect, useRef, useState } from "react";
import { commands, events, type PillState } from "../bindings";
import { elapsed } from "../format";
import { useTheme } from "../theme";
import { levelBars, pillView, tailText, type PillHead } from "./view";

const BARS = 14;

/**
 * 녹음 알약. 상태는 `pill-state`, 음량은 `audio-levels` 이벤트로 온다. 조각 텍스트는 이벤트에 싣지 않으므로
 * `pill-transcript-changed` 를 받으면 `pill_transcript` 명령으로 읽는다. 키 입력은 받지 않는다(포커스를 갖지 않는 창).
 */
export function Pill() {
  const [state, setState] = useState<PillState>({ state: "hidden" });
  const [levels, setLevels] = useState<number[]>([]);
  const [partial, setPartial] = useState("");
  const [now, setNow] = useState(() => Date.now());
  const theme = useTheme();
  // 상태가 바뀐 뒤 도착한 앞 상태의 읽기 결과는 버린다(앞 녹음의 조각이 새 녹음에 남지 않게).
  const generation = useRef(0);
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
      // 새 녹음이면 앞 녹음의 조각을 지우고, 이벤트보다 먼저 붙은 조각이 있으면 읽는다.
      setPartial("");
      if (e.payload.state === "recording") readPartial();
    });
    const offLevels = events.audioLevels.listen((e) => setLevels(e.payload.map((v) => v ?? 0)));
    const offPartial = events.pillTranscriptChanged.listen(readPartial);
    void commands.pillState().then((r) => {
      if (r.status !== "ok") return;
      setState(r.data);
      if (r.data.state === "recording") readPartial();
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

  const view = pillView(state, theme);
  if (view.kind === "hidden") return null;
  if (view.kind === "notice") {
    return (
      <div className={`pill pill-notice tone-${view.tone}`} role="status">
        <span className="pill-notice-mark" aria-hidden />
        <span className="pill-notice-text">{view.text}</span>
      </div>
    );
  }
  const recording = view.kind === "recording";
  return (
    <div
      className={`pill ${recording ? "pill-recording" : "pill-processing"}`}
      style={{ "--profile": view.head.accent, "--bars": view.head.barColor } as CSSProperties}
      role="status"
    >
      <div className="pill-row">
        <Head head={view.head} />
        {recording ? (
          <>
            <span className="pill-levels" aria-hidden>
              {levelBars(levels, BARS).map((h, i) => (
                <i key={i} style={{ height: `${h}%` }} />
              ))}
            </span>
            {view.selection && (
              <span className="pill-selection" title={view.selection.label} aria-label={view.selection.label}>
                {view.selection.mark}
              </span>
            )}
            <span className="pill-time" aria-label="녹음한 시간">
              {elapsed(now - (view.startedAt ?? now))}
            </span>
          </>
        ) : (
          <>
            <span className="pill-working">
              {view.kind === "processing" ? view.working : "정리 중"}
              <span className="pill-dots" aria-hidden />
            </span>
            {view.kind === "processing" && view.llmProvider && (
              <span className="pill-provider" aria-label="정리하는 LLM 제공자">
                {view.llmProvider}
              </span>
            )}
          </>
        )}
      </div>
      {recording && (
        <div
          ref={partialBox}
          className={overflowing ? "pill-partial overflowing" : "pill-partial"}
          aria-label="지금까지 받아쓴 것"
        >
          <span ref={partialLine}>
            {tailText(partial) || (view.kind === "recording" && view.selection?.notice) || "듣고 있어요"}
          </span>
        </div>
      )}
    </div>
  );
}

function Head({ head }: { head: PillHead }) {
  return (
    <span className="pill-head">
      <span className="pill-dot" aria-hidden />
      {head.icon && (
        <span className="pill-icon" aria-hidden>
          {head.icon}
        </span>
      )}
      <span className="pill-name" style={{ color: head.nameColor }}>
        {head.name}
      </span>
      {head.pick && (
        <span className="pill-pick" title={head.pick.label} aria-label={head.pick.label}>
          {head.pick.mark}
        </span>
      )}
    </span>
  );
}
