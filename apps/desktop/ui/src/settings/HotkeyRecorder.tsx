import { useState } from "react";
import { commands } from "../bindings";
import type { Tone } from "../format";
import { capturedHotkey, HOTKEY_RECORDING_TEXT } from "./logic";

/**
 * 「누른 키를 그대로 기록」하는 단추(onboarding.md 「단축키 연습」). 기록한 표기를 `onKeys` 로 넘기고, 저장은 부른 화면이
 * 자기 쓰기 경로 길로 한다. 기록하는 동안 전역 단축키는 풀려 있다(src-tauri `shell::key_capture`).
 */
export function HotkeyRecorder({ onKeys, label = "단축키 바꾸기" }: { onKeys: (keys: string) => Promise<void>; label?: string }) {
  const [recording, setRecording] = useState(false);
  const [note, setNote] = useState<{ text: string; tone: Tone } | null>(null);
  const record = async () => {
    setNote(null);
    setRecording(true);
    const captured = capturedHotkey(await commands.recordHotkey());
    setRecording(false);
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
