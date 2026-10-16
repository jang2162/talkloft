import { useEffect, useRef, useState } from "react";
import { commands } from "../bindings";
import type { Tone } from "../format";
import { capturedHotkey, captureSession, HOTKEY_RECORDING_TEXT } from "./logic";

/**
 * 「누른 키를 그대로 기록」하는 단추(onboarding.md 「단축키 연습」). 기록한 표기를 `onKeys` 로 넘기고, 저장은 부른 화면이
 * 자기 쓰기 경로 길로 한다. 기록하는 동안 전역 단축키는 풀려 있다(src-tauri `shell::key_capture`).
 *
 * 화면을 떠나면(언마운트) 기록을 멈추고, 그 뒤 돌아온 결과는 넘기지 않는다 — 떠난 뒤 다른 앱에서 친 키가 단축키로
 * 저장되면 안 된다.
 */
export function HotkeyRecorder({ onKeys, label = "단축키 바꾸기" }: { onKeys: (keys: string) => Promise<void>; label?: string }) {
  const [recording, setRecording] = useState(false);
  const [note, setNote] = useState<{ text: string; tone: Tone } | null>(null);
  // 세션은 효과 안에서 만든다. StrictMode 가 효과를 두 번 돌려도(만들기 → 정리 → 만들기) 살아 있는 세션이 남는다.
  const session = useRef<ReturnType<typeof captureSession> | null>(null);
  useEffect(() => {
    const current = captureSession(() => void commands.cancelHotkeyRecording());
    session.current = current;
    return () => current.dispose();
  }, []);
  const record = async () => {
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
  return (
    <div className="hotkey-recorder">
      <div className="actions">
        {recording ? (
          <button type="button" className="secondary" onClick={() => void commands.cancelHotkeyRecording()}>
            그만두기
          </button>
        ) : (
          <button type="button" className="secondary" onClick={() => void record()}>
            {label}
          </button>
        )}
      </div>
      {recording && (
        <p className="tone-text tone-info" role="status">
          {HOTKEY_RECORDING_TEXT}
        </p>
      )}
      {note && (
        <p className={`tone-text tone-${note.tone}`} role="status">
          {note.text}
        </p>
      )}
    </div>
  );
}
