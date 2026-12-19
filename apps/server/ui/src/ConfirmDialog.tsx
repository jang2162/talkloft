// 콘솔의 창. `window.confirm` 대신 `<dialog>` 의 `showModal` 이라 초점이 안에 머물고 Esc 로 닫힌다.
import { type FormEvent, type ReactNode, useEffect, useId, useRef, useState } from "react";
import { oneAtATime } from "./accountsLogic";
import { ApiError } from "./api";
import { errorText } from "./format";
import { t } from "./i18n/index.ts";

type DialogProps = { labelledBy: string; busy?: boolean; onClose: () => void; children: ReactNode };

type Target = { isConnected: boolean; focus: () => void };

/** 누른 것이 사라졌으면 화면 제목으로. */
export function returnFocus(opener: Target | null, heading: Target | null) {
  (opener?.isConnected ? opener : heading)?.focus();
}

/** 바깥을 눌러서는 닫히지 않는다. 처리 중에는 Esc 로도 닫지 않는다. 닫히면 열 때 초점이 있던 곳으로 돌려준다 —
 * 창을 DOM 에서 뺀 뒤라 네이티브 `<dialog>` 는 돌려주지 못한다. */
export function Dialog({ labelledBy, busy = false, onClose, children }: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    const opener = document.activeElement === document.body ? null : (document.activeElement as HTMLElement | null);
    if (!dialog?.open) dialog?.showModal();
    return () => {
      dialog?.close();
      returnFocus(opener, document.querySelector<HTMLElement>("main h1"));
    };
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

export type Failed = { code: string; problems: string[] };

/** `ApiError` 가 아닌 예외의 글은 보이지 않는다. */
export function failureOf(error: unknown): Failed {
  return error instanceof ApiError
    ? { code: error.code, problems: error.problems }
    : { code: "unexpected", problems: [] };
}

/** `problems` 는 서버가 쓴 문장이다(자리와 까닭). */
export function Failure({ failure }: { failure: Failed }) {
  return (
    <div className="callout tone-error" role="alert">
      <p>{errorText(failure.code)}</p>
      {failure.problems.length > 0 && (
        <ul>
          {failure.problems.map((line, i) => (
            <li key={i}>
              <code>{line}</code>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

type Props = {
  title: string;
  confirmLabel: string;
  danger?: boolean;
  /** 참이면 확인 단추가 꺼져 있다. */
  blocked?: boolean;
  /** 실패하면 던진다(`ApiError` 면 그 코드와 `problems` 를 보인다). 창과 입력이 남고 까닭이 보인다. 성공한 뒤 닫는 것은 부른 쪽이다. */
  onConfirm: () => Promise<void>;
  onClose: () => void;
  children?: ReactNode;
};

/** 확인 창이자 입력 창. 「취소」가 앞이라 입력이 없으면 처음 초점이 취소다. */
export function ConfirmDialog({ title, confirmLabel, danger, blocked, onConfirm, onClose, children }: Props) {
  const id = useId();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<Failed | null>(null);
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
        setFailed(failureOf(error));
      }
      setBusy(false);
    });
  };

  return (
    <Dialog labelledBy={id} busy={busy} onClose={onClose}>
      <form onSubmit={submit}>
        <h2 id={id}>{title}</h2>
        {children}
        {failed && <Failure failure={failed} />}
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
