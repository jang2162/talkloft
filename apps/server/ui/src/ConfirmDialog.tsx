// 콘솔의 창. 모양과 초점 가두기, Esc 는 @develma/ui 가 맡고, 여기서는 돌아갈 초점과 서버 오류의 문구를 잇는다.
import { Alert, Button, ConfirmDialog as UiConfirmDialog, Dialog, Stack } from "@develma/ui";
import { type FormEvent, type ReactNode, type RefObject, useEffect, useId, useRef, useState } from "react";
import { oneAtATime } from "./accountsLogic";
import { ApiError } from "./api";
import { errorText } from "./format";
import { t } from "./i18n/index.ts";
import { pageTitle, Problems } from "./Page";

type Target = { isConnected: boolean };

/** 창이 닫힌 뒤 초점이 갈 곳: 누른 것, 사라졌으면 화면 제목. 알림처럼 이미 다른 곳으로 옮겼으면 두고 온다. */
export function returnTarget<T extends Target>(moved: boolean, opener: T | null, title: T | null): T | null {
  if (moved) return null;
  return opener?.isConnected ? opener : title;
}

let lastOpener: HTMLElement | null = null;

/** 창에서 곧바로 뜬 창(초대 → 링크)은 앞 창을 연 것을 이어받는다. 앞 창의 단추는 곧 사라진다. */
function openerNow(): HTMLElement | null {
  const active = document.activeElement as HTMLElement | null;
  if (!active?.closest('[role="dialog"], [role="alertdialog"]')) lastOpener = active === document.body ? null : active;
  return lastOpener;
}

/** `Dialog` 는 `current` 를 창이 사라진 뒤에 읽으므로 그때의 화면을 보고 정한다. */
export function useReturnFocus(): RefObject<HTMLElement | null> {
  const [ref] = useState(() => {
    const opener = openerNow();
    return {
      get current() {
        const active = document.activeElement;
        return returnTarget(active !== null && active !== document.body, opener, pageTitle());
      },
    };
  });
  return ref;
}

export type Failed = { code: string; problems: string[] };

/** `ApiError` 가 아닌 예외의 글은 보이지 않는다. */
export function failureOf(error: unknown): Failed {
  return error instanceof ApiError
    ? { code: error.code, problems: error.problems }
    : { code: "unexpected", problems: [] };
}

/** `problems` 는 서버가 쓴 문장이다(자리와 까닭). */
export function Failure({ failure, live }: { failure: Failed; live?: "assertive" }) {
  return (
    <Alert color="danger" live={live}>
      {errorText(failure.code)}
      {failure.problems.length > 0 && <Problems lines={failure.problems} />}
    </Alert>
  );
}

type Props = {
  title: string;
  confirmLabel: string;
  /** 참이면 확인 단추가 꺼져 있다. */
  blocked?: boolean;
  /** 실패하면 던진다(`ApiError` 면 그 코드와 `problems` 를 보인다). 창과 입력이 남고 까닭이 보인다. 성공한 뒤 닫는 것은 부른 쪽이다. */
  onConfirm: () => Promise<void>;
  onClose: () => void;
  children?: ReactNode;
};

/** 되돌릴 수 없거나 알리고 할 일을 묻는다. 입력이 없으면 처음 초점이 취소다. */
export function ConfirmDialog({
  title,
  description,
  confirmLabel,
  danger,
  blocked,
  onConfirm,
  onClose,
  children,
}: Props & { description: string; danger?: boolean }) {
  const returnFocusRef = useReturnFocus();
  // ui 는 `onConfirm` 이 끝나면 창이 이미 사라졌어도 닫으라고 부른다. 그사이 연 다른 창을 닫으면 안 된다.
  const shown = useRef(false);
  useEffect(() => {
    shown.current = true;
    return () => {
      shown.current = false;
    };
  }, []);

  return (
    <UiConfirmDialog
      isOpen
      onOpenChange={(open) => {
        if (!open && shown.current) onClose();
      }}
      title={title}
      description={description}
      tone={danger ? "danger" : "default"}
      confirmLabel={confirmLabel}
      cancelLabel={t("dialog.cancel")}
      isConfirmDisabled={blocked}
      onConfirm={onConfirm}
      errorMessage={(error) => <Failure failure={failureOf(error)} />}
      returnFocusRef={returnFocusRef}
    >
      {children && (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            // ui 의 확인 창에는 폼이 없어 입력의 Enter 가 아무 일도 하지 않는다. 확인은 아래 줄의 마지막 단추다.
            const buttons = event.currentTarget.closest('[role$="dialog"]')?.querySelectorAll("button");
            buttons?.[buttons.length - 1]?.click();
          }}
        >
          <Stack gap="sm">{children}</Stack>
        </form>
      )}
    </UiConfirmDialog>
  );
}

/** 입력 창. 처음 초점은 `autoFocus` 를 준 첫 입력이다. 브라우저의 입력 검사를 거친 뒤에만 `onConfirm` 을 부른다. */
export function FormDialog({ title, confirmLabel, blocked, onConfirm, onClose, children }: Props) {
  const form = useId();
  const returnFocusRef = useReturnFocus();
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
    <Dialog
      isOpen
      onOpenChange={(open) => !open && onClose()}
      onRequestClose={() => !busy}
      title={title}
      size="sm"
      showCloseButton={false}
      returnFocusRef={returnFocusRef}
      footer={
        <>
          <Button color="neutral" disabled={busy} disabledMode="aria" onClick={onClose}>
            {t("dialog.cancel")}
          </Button>
          <Button type="submit" form={form} loading={busy} disabled={blocked} disabledMode="aria">
            {confirmLabel}
          </Button>
        </>
      }
    >
      <form id={form} onSubmit={submit}>
        <Stack gap="sm">
          {children}
          {failed && <Failure failure={failed} live="assertive" />}
        </Stack>
      </form>
    </Dialog>
  );
}
