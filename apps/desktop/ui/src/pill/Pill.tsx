import { useEffect, useState } from "react";
import { commands, events, type PillState } from "../bindings";
import { elapsed, noticeText } from "../format";

/** 녹음 알약. 상태는 `pill-state` 이벤트, 음량은 `audio-levels` 이벤트로 온다. 키 입력은 받지 않는다. */
export function Pill() {
  const [state, setState] = useState<PillState>({ state: "hidden" });
  const [levels, setLevels] = useState<number[]>([]);
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    const offState = events.pillState.listen((e) => setState(e.payload));
    const offLevels = events.audioLevels.listen((e) => setLevels(e.payload.map((v) => v ?? 0)));
    void commands.pillState().then((r) => {
      if (r.status === "ok") setState(r.data);
    });
    return () => {
      void offState.then((off) => off());
      void offLevels.then((off) => off());
    };
  }, []);

  useEffect(() => {
    if (state.state !== "recording") return;
    const timer = window.setInterval(() => setNow(Date.now()), 250);
    return () => window.clearInterval(timer);
  }, [state.state]);

  if (state.state === "hidden") return null;
  if (state.state === "notice") {
    return <div className="pill notice">{noticeText(state.notice)}</div>;
  }
  const profile = state.profile;
  const color = profile?.color ?? "#7c5cff";
  return (
    <div className="pill" style={{ borderColor: color }}>
      <span className="pill-profile" style={{ color }}>
        {profile?.icon ? `${profile.icon} ` : ""}
        {profile?.name ?? "받아쓰기"}
        {profile?.source === "hotkey" ? " ⌨" : ""}
      </span>
      {state.state === "recording" ? (
        <>
          <span className="pill-levels" aria-hidden>
            {levels.slice(0, 12).map((v, i) => (
              <i key={i} style={{ height: `${Math.max(8, Math.min(100, v * 100))}%` }} />
            ))}
          </span>
          <span className="pill-time">{elapsed(now - (state.started_at_ms ?? now))}</span>
        </>
      ) : (
        <span className="pill-processing">정리 중…</span>
      )}
    </div>
  );
}
