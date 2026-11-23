import { useEffect, useRef, useState } from "react";
import { commands } from "../bindings";
import type { Tone } from "../format";
import { capturedHotkey, captureSession, hotkeyRecordingText } from "./logic";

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
  label = "단축키 바꾸기",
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
            그만두기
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
