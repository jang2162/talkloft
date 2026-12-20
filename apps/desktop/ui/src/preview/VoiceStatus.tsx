import { type ReactNode, type Ref, useEffect, useState } from "react";
import { commands, events, type EditPurpose, type VoiceStage } from "../bindings";
import { elapsed } from "../format";
import { useT } from "../i18n/react";
import { levelBars, pillKeys } from "../pill/view";
import { voiceText } from "./view";

const BARS = 14;

/**
 * 음성 수정의 상태: 녹음 중이면 음량·경과 시간·「완료」, 그 뒤에는 단계. 알약이 보이던 것이고 모양도 알약의 것을 쓴다.
 * `place` 가 있으면 그 자리(패널 기준)에 띄우고, 없으면 놓인 자리의 한 줄이다.
 */
export function VoiceStatus({
  purpose,
  stage,
  mac,
  place,
  ref,
}: {
  purpose: EditPurpose;
  stage: VoiceStage;
  mac: boolean;
  place: { left: number; top: number } | null;
  ref: Ref<HTMLDivElement>;
}): ReactNode {
  const text = useT().pill;
  const recording = stage.kind === "recording";
  const keys = recording ? pillKeys(stage.finish_key, mac) : null;
  return (
    <div
      ref={ref}
      className={place ? "preview-voice floating" : "preview-voice"}
      style={place ? { left: place.left, top: place.top } : undefined}
      role="status"
    >
      {recording ? (
        <span className="pill-rec" role="img" aria-label={text.recording} />
      ) : (
        <span className="pill-spinner" aria-hidden />
      )}
      <span className="preview-voice-text">{voiceText(purpose, stage)}</span>
      {recording && (
        <>
          <Meter startedAt={stage.started_at_ms} />
          <button type="button" tabIndex={-1} className="pill-button" onClick={() => void commands.previewVoiceStop()}>
            {text.done} {keys && <kbd>{keys}</kbd>}
          </button>
        </>
      )}
    </div>
  );
}

/** 음량과 경과 시간. 초당 여러 번 바뀌어 패널 전체를 다시 그리지 않게 따로 둔다. */
function Meter({ startedAt }: { startedAt: number | null }) {
  const [levels, setLevels] = useState<number[]>([]);
  const [now, setNow] = useState(() => Date.now());
  const text = useT().pill;
  useEffect(() => {
    const off = events.audioLevels.listen((e) => setLevels(e.payload.map((v) => v ?? 0)));
    const timer = window.setInterval(() => setNow(Date.now()), 250);
    return () => {
      void off.then((unlisten) => unlisten());
      window.clearInterval(timer);
    };
  }, []);
  return (
    <>
      <span className="pill-levels" aria-hidden>
        {levelBars(levels, BARS).map((h, i) => (
          <i key={i} className={h > 40 ? "loud" : undefined} style={{ height: `${h}%` }} />
        ))}
      </span>
      {/* 초마다 바뀌는 시간을 화면 낭독기가 되풀이해 읽지 않게 한다. */}
      <span className="pill-time" aria-label={text.elapsed} aria-live="off">
        {elapsed(now - (startedAt ?? now))}
      </span>
    </>
  );
}
