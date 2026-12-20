import type { ReactNode, Ref } from "react";
import type { EditPurpose, PreviewKeys } from "../bindings";
import { useT } from "../i18n/react";
import { shortcutLabel } from "./panelKeys";

/** 패널 안에서 띄우는 자리(패널 기준). */
export type Place = { left: number; top: number };

/** 말로 고치기를 시작하는 단추. 포커스를 받지 않아 에디터가 계속 키를 받는다(`Preview.tsx` 의 `onMouseDown`). */
export function VoiceButton({
  purpose,
  label,
  keys,
  mac,
  disabled,
  reason,
  onStart,
}: {
  purpose: EditPurpose;
  label: string;
  keys: string | null;
  mac: boolean;
  disabled: boolean;
  /** 누를 수 없는 까닭. 화면 낭독기가 읽는다. 눈에는 아래쪽 줄에 보인다. */
  reason: string | null;
  onStart: (purpose: EditPurpose) => void;
}): ReactNode {
  const shown = shortcutLabel(keys, mac);
  return (
    <button
      type="button"
      tabIndex={-1}
      className="pill-button"
      disabled={disabled}
      title={reason ?? undefined}
      onClick={() => onStart(purpose)}
    >
      {label} {shown && <kbd>{shown}</kbd>}
    </button>
  );
}

/**
 * 선택한 글 옆의 단추 둘: 「수정」과 「다시 녹음」. 자리를 잴 수 없으면(선택이 스크롤해 나감) 숨긴다 — 크기는 재야 하므로 그려 둔다.
 */
export function SelectionBar({
  keys,
  mac,
  llmOff,
  place,
  onStart,
  ref,
}: {
  keys: PreviewKeys;
  mac: boolean;
  llmOff: boolean;
  place: Place | null;
  onStart: (purpose: EditPurpose) => void;
  ref: Ref<HTMLDivElement>;
}): ReactNode {
  const text = useT().preview;
  return (
    <div
      ref={ref}
      className="preview-bar floating"
      style={place ?? { left: 0, top: 0, visibility: "hidden" }}
      role="group"
      aria-label={text.ui.selectionBar}
    >
      <VoiceButton
        purpose="edit_selection"
        label={text.ui.editSelection}
        keys={keys.edit_selection}
        mac={mac}
        disabled={llmOff}
        reason={llmOff ? text.notes.llm_off : null}
        onStart={onStart}
      />
      <VoiceButton
        purpose="respeak"
        label={text.purposes.respeak}
        keys={keys.respeak}
        mac={mac}
        disabled={false}
        reason={null}
        onStart={onStart}
      />
    </div>
  );
}
