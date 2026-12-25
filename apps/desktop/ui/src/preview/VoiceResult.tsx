import type { ReactNode, Ref } from "react";
import type { EditPurpose } from "../bindings";
import { useT } from "../i18n/react";
import type { Place } from "./SelectionBar";
import { failureText, retryPurposes, type VoiceFailed } from "./view";

/** 실패한 음성 수정: 까닭, 알아들은 말, 그 말로 다시 실행할 목적. 글은 그대로다. `place` 는 [`VoiceStatus`] 와 같다. */
export function VoiceFailure({
  note,
  place,
  onRetry,
  ref,
}: {
  note: VoiceFailed;
  place: Place | null;
  onRetry: (purpose: EditPurpose) => void;
  ref: Ref<HTMLDivElement>;
}): ReactNode {
  const text = useT().preview.failed;
  return (
    <div ref={ref} className={place ? "preview-failed floating" : "preview-failed"} style={place ?? undefined} role="alert">
      <p className="preview-failed-reason">{failureText(note.reason)}</p>
      <p className="preview-failed-heard">
        <b>{text.heard}</b> {note.heard}
      </p>
      <div className="preview-failed-buttons">
        {retryPurposes(note).map(({ purpose, label }) => (
          <button key={purpose} type="button" tabIndex={-1} className="pill-button" onClick={() => onRetry(purpose)}>
            {label}
          </button>
        ))}
      </div>
    </div>
  );
}

/** 글을 바꾼 음성 수정: 무엇으로 적용했는지와 「되돌리기」. */
export function VoiceApplied({
  purpose,
  place,
  onUndo,
  ref,
}: {
  purpose: EditPurpose;
  place: Place | null;
  onUndo: () => void;
  ref: Ref<HTMLDivElement>;
}): ReactNode {
  const text = useT().preview;
  return (
    <div ref={ref} className={place ? "preview-applied floating" : "preview-applied"} style={place ?? undefined} role="status">
      <span>{text.applied(text.purposes[purpose])}</span>
      <button type="button" tabIndex={-1} className="pill-button" onClick={onUndo}>
        {text.keys.undo}
      </button>
    </div>
  );
}
