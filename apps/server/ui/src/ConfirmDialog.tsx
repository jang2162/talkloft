// 콘솔의 창. `window.confirm` 대신 `<dialog>` 의 `showModal` 이라 초점이 안에 머물고 Esc 로 닫힌다.
import { type FormEvent, type ReactNode, useEffect, useId, useRef, useState } from "react";
import { oneAtATime } from "./accountsLogic";
import type { ApiError } from "./api";
import { errorText } from "./format";
import { t } from "./i18n/index.ts";

type DialogProps = { labelledBy: string; busy?: boolean; onClose: () => void; children: ReactNode };

/** 바깥을 눌러서는 닫히지 않는다. 처리 중에는 Esc 로도 닫지 않는다. */
export function Dialog({ labelledBy, busy = false, onClose, children }: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    if (!dialog?.open) dialog?.showModal();
    return () => dialog?.close();
  }, []);

  return (
    <dialog
      ref={ref}
      aria-labelledby={labelledBy}
      onCancel={(e) => {
        e.preventDefault();
        if (!busy) onClose();
      }}
      // Chrome 은 Esc 를 거듭 누르면 `cancel` 을 막아도 닫는다.
      onClose={() => {
        if (ref.current?.open) return;
        if (busy) ref.current?.showModal();
        else onClose();
      }}
    >
      {children}
    </dialog>
  );
}

type Props = {
  title: string;
  confirmLabel: string;
  danger?: boolean;
  /** 참이면 확인 단추가 꺼져 있다. */
  blocked?: boolean;
  /** 실패하면 `ApiError` 를 던진다. 창과 입력이 남고 까닭이 보인다. 성공한 뒤 닫는 것은 부른 쪽이다. */
  onConfirm: () => Promise<void>;
  onClose: () => void;
  children?: ReactNode;
};

/** 확인 창이자 입력 창. 「취소」가 앞이라 입력이 없으면 처음 초점이 취소다. */
export function ConfirmDialog({ title, confirmLabel, danger, blocked, onConfirm, onClose, children }: Props) {
  const id = useId();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const [once] = useState(oneAtATime);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (blocked) return;
    void once(async () => {
      setBusy(true);
      setFailed(null);
      try {
        await onConfirm();
      } catch (error) {
        setFailed((error as ApiError).code);
      }
      setBusy(false);
    });
  };

  return (
    <Dialog labelledBy={id} busy={busy} onClose={onClose}>
      <form onSubmit={submit}>
        <h2 id={id}>{title}</h2>
        {children}
        {failed && (
          <p className="callout tone-error" role="alert">
            {errorText(failed)}
          </p>
        )}
        <div className="actions end">
          <button type="button" className="secondary" onClick={() => !busy && onClose()} aria-disabled={busy}>
            {t("dialog.cancel")}
          </button>
          <button type="submit" className={danger ? "danger" : undefined} aria-disabled={busy || blocked}>
            {confirmLabel}
          </button>
        </div>
      </form>
    </Dialog>
  );
}
