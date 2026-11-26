import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { commands } from "../bindings";
import type { Tone } from "../format";
import { t } from "../i18n/index.ts";
import { capturedHotkey, captureSession, hotkeyRecordingText } from "./logic";
import type { RowNote } from "./prefsLogic";
import { Row } from "./ui";

/**
 * 「누른 키를 그대로 기록」(onboarding.md 「단축키 연습」). 기록한 표기를 `onKeys` 로, 기록 중 Delete(「없음」, D-68)를
 * `onNone` 으로 넘기고, 저장은 부른 화면이 자기 쓰기 경로 길로 한다. `onNone` 이 없는 칸(녹음 단축키)이면 기록기가 Delete 를
 * 무시하고 기록을 이어 간다. 기록하는 동안 전역 단축키는 풀려 있다(src-tauri `shell::key_capture`).
 *
 * 화면을 떠나면(언마운트) 기록을 멈추고, 그 뒤 돌아온 결과는 넘기지 않는다 — 떠난 뒤 다른 앱에서 친 키가 단축키로
 * 저장되면 안 된다.
 */
export function useHotkeyRecording({
  onKeys,
  onNone,
}: {
  onKeys: (keys: string) => Promise<void>;
  onNone?: () => Promise<void>;
}) {
  const [recording, setRecording] = useState(false);
  const [note, setNote] = useState<{ text: string; tone: Tone } | null>(null);
  // 세션은 효과 안에서 만든다. StrictMode 가 효과를 두 번 돌려도(만들기 → 정리 → 만들기) 살아 있는 세션이 남는다.
  const session = useRef<ReturnType<typeof captureSession> | null>(null);
  useEffect(() => {
    const current = captureSession(() => void commands.cancelHotkeyRecording());
    session.current = current;
    return () => current.dispose();
  }, []);
  const allowNone = onNone != null;
  const start = async () => {
    const current = session.current;
    if (!current) return;
    setNote(null);
    setRecording(true);
    const result = await current.run(() => commands.recordHotkey(allowNone));
    if (result == null) return;
    setRecording(false);
    const captured = capturedHotkey(result);
    if ("keys" in captured) await onKeys(captured.keys);
    else if ("none" in captured) await onNone?.();
    else setNote(captured);
  };
  return {
    recording,
    note,
    /** 기록 중 문구. 「없음」이 있는 칸이면 Delete 도 알린다. */
    recordingText: hotkeyRecordingText(allowNone),
    start: () => void start(),
    stop: () => void commands.cancelHotkeyRecording(),
  };
}

/** 단추 하나로 기록을 시작·그만두는 꼴(첫 실행 안내·프로필). 기본 설정은 키캡을 누르는 꼴이다(`Preferences` 의 `HotkeyRow`). */
export function HotkeyRecorder({
  onKeys,
  onNone,
  label = t().common.hotkey.change,
}: {
  onKeys: (keys: string) => Promise<void>;
  onNone?: () => Promise<void>;
  label?: string;
}) {
  const recorder = useHotkeyRecording({ onKeys, onNone });
  return (
    <div className="hotkey-recorder">
      <div className="actions">
        {recorder.recording ? (
          <button type="button" className="secondary" onClick={recorder.stop}>
            {t().common.hotkey.stop}
          </button>
        ) : (
          <button type="button" className="secondary" onClick={recorder.start}>
            {label}
          </button>
        )}
      </div>
      {recorder.recording && (
        <p className="tone-text tone-info" role="status">
          {recorder.recordingText}
        </p>
      )}
      {recorder.note && (
        <p className={`tone-text tone-${recorder.note.tone}`} role="status">
          {recorder.note.text}
        </p>
      )}
    </div>
  );
}

/**
 * 키캡을 누르는 꼴의 단축키 줄(기본 설정의 단축키 칸, 프로필 대상 탭의 전용 단축키, D-68). 키캡을 누르면 `useHotkeyRecording`
 * 으로 기록을 시작하고 다시 누르면 그만둔다. `onNone` 이 있으면 기록 중 Delete 가 「없음」이다. 저장과 그 결과(`saved`·`note`)는
 * 부른 화면이 자기 쓰기 경로로 한다. `shown` 은 저장된 키의 표기(없으면 `null`), `spoken` 은 키캡의 접근성 이름에 넣을 지금
 * 값, `empty` 는 키가 없을 때 키캡 안의 것이다.
 */
export function KeycapRow({
  label,
  hint,
  shown,
  spoken,
  empty,
  saved,
  note,
  changed,
  below,
  onKeys,
  onNone,
}: {
  label: string;
  hint?: ReactNode;
  shown: string | null;
  spoken: string;
  empty: ReactNode;
  saved?: number | null;
  note: RowNote | null;
  changed?: Parameters<typeof Row>[0]["changed"];
  below?: ReactNode;
  onKeys: (keys: string) => Promise<void>;
  onNone?: () => Promise<void>;
}) {
  const recorder = useHotkeyRecording({ onKeys, onNone });
  // 기록 중 문구는 늘 그려 두는 자리(아래 `live`)가 읽게 하고, 보이는 줄은 live region 으로 두지 않는다 — 새로 붙은 live
  // region 은 읽지 않는 보조기술이 있어 「Delete 를 누르면 「없음」」을 놓친다(ui.tsx 「Toast」와 같은 까닭).
  const live = useId();
  const shownNote = recorder.note ? { ...recorder.note, details: [] } : note;
  return (
    <Row
      label={label}
      hint={hint}
      saved={saved}
      note={recorder.recording ? null : shownNote}
      below={
        <>
          {recorder.recording && (
            <div className="row-error tone-text tone-info" aria-hidden="true">
              {recorder.recordingText}
            </div>
          )}
          {below}
        </>
      }
      changed={changed}
    >
      <span id={live} className="visually-hidden" role="status">
        {recorder.recording ? recorder.recordingText : ""}
      </span>
      <button
        type="button"
        className={recorder.recording ? "keycap recording" : shown ? "keycap" : "keycap empty"}
        aria-label={recorder.recording ? t().common.hotkey.stopLabel(label) : t().common.hotkey.changeLabel(label, spoken)}
        aria-describedby={live}
        onClick={recorder.recording ? recorder.stop : recorder.start}
      >
        {recorder.recording ? t().common.hotkey.pressKeys : shown ? <kbd>{shown}</kbd> : empty}
      </button>
    </Row>
  );
}
