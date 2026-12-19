import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { commands } from "../bindings";
import type { Tone } from "../format";
import { t } from "../i18n/index.ts";
import { capturedHotkey, captureSession, keycapKeyBlocked, removeHotkey } from "./logic";
import type { RowNote } from "./prefsLogic";
import { IconButton, Row } from "./ui";

/**
 * 「누른 키를 그대로 기록」(onboarding.md 「단축키 연습」). 기록한 표기를 `onKeys` 로 넘기고, 저장은 부른 화면이 자기 쓰기 경로
 * 길로 한다. 기록하는 동안 전역 단축키는 풀려 있다(src-tauri `shell::key_capture`).
 *
 * 화면을 떠나면(언마운트) 기록을 멈추고, 그 뒤 돌아온 결과는 넘기지 않는다 — 떠난 뒤 다른 앱에서 친 키가 단축키로
 * 저장되면 안 된다.
 */
export function useHotkeyRecording(onKeys: (keys: string) => Promise<void>) {
  const [recording, setRecording] = useState(false);
  const [note, setNote] = useState<{ text: string; tone: Tone } | null>(null);
  // 세션은 효과 안에서 만든다. StrictMode 가 효과를 두 번 돌려도(만들기 → 정리 → 만들기) 살아 있는 세션이 남는다.
  const session = useRef<ReturnType<typeof captureSession> | null>(null);
  useEffect(() => {
    const current = captureSession(() => void commands.cancelHotkeyRecording());
    session.current = current;
    return () => current.dispose();
  }, []);
  const start = async () => {
    const current = session.current;
    if (!current) return;
    setNote(null);
    setRecording(true);
    const result = await current.run(() => commands.recordHotkey());
    if (result == null) return;
    setRecording(false);
    const captured = capturedHotkey(result);
    if ("keys" in captured) await onKeys(captured.keys);
    else setNote(captured);
  };
  return {
    recording,
    note,
    recordingText: t().common.hotkey.recording,
    start: () => void start(),
    stop: () => void commands.cancelHotkeyRecording(),
  };
}

/** 단추 하나로 기록을 시작·그만두는 꼴(첫 실행 안내·프로필). 기본 설정은 키캡을 누르는 꼴이다(`Preferences` 의 `HotkeyRow`). */
export function HotkeyRecorder({
  onKeys,
  label = t().common.hotkey.change,
}: {
  onKeys: (keys: string) => Promise<void>;
  label?: string;
}) {
  const recorder = useHotkeyRecording(onKeys);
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
 * 으로 기록을 시작하고 다시 누르면 그만둔다. `onRemove` 가 있고 키가 정해져 있으면 키캡 오른쪽에 제거 단추를 둔다(기록 중에는
 * 숨긴다). `removeLabel` 은 어느 단축키인지 넣은 그 단추의 이름이다. 저장과 그 결과(`saved`·`note`)는 부른 화면이 자기 쓰기
 * 경로로 한다. `shown` 은 저장된 키의 표기(없으면 `null`), `spoken` 은 키캡의 접근성 이름에 넣을 지금 값, `empty` 는 키가 없을
 * 때 키캡 안의 것이다.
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
  onRemove,
  removeLabel = t().common.hotkey.remove(label),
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
  onRemove?: () => Promise<void>;
  removeLabel?: string;
}) {
  const recorder = useHotkeyRecording(onKeys);
  const keycap = useRef<HTMLButtonElement>(null);
  // 기록 중 문구는 늘 그려 두는 자리(아래 `live`)가 읽게 하고, 보이는 줄은 live region 으로 두지 않는다 — 새로 붙은 live
  // region 은 읽지 않는 보조기술이 있어 기록하는 법을 놓친다(ui.tsx 「Toast」와 같은 까닭).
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
      <span className="keycap-group">
        <button
          ref={keycap}
          type="button"
          className={recorder.recording ? "keycap recording" : shown ? "keycap" : "keycap empty"}
          aria-label={recorder.recording ? t().common.hotkey.stopLabel(label) : t().common.hotkey.changeLabel(label, spoken)}
          aria-describedby={live}
          onClick={recorder.recording ? recorder.stop : recorder.start}
          onKeyDown={(e) => {
            if (keycapKeyBlocked(recorder.recording, e.repeat)) e.preventDefault();
          }}
        >
          {recorder.recording ? t().common.hotkey.pressKeys : shown ? <kbd>{shown}</kbd> : empty}
        </button>
        {onRemove && shown && !recorder.recording && (
          <IconButton icon="x" label={removeLabel} onClick={() => void removeHotkey(keycap.current, onRemove)} />
        )}
      </span>
    </Row>
  );
}
