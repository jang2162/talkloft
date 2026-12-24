// 콘솔의 창. 모양, 초점, Esc 는 @develma/ui 가 맡고, 여기서는 서버 오류의 문구를 잇는다.
import { Alert, Button, ConfirmDialog as UiConfirmDialog, Dialog, Stack } from "@develma/ui";
import { type FormEvent, type ReactNode, useId, useState } from "react";
import { oneAtATime } from "./accountsLogic";
import { ApiError } from "./api";
import { errorText } from "./format";
import { t } from "./i18n/index.ts";
import { pageTitle, Problems } from "./Page";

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
  return (
    <UiConfirmDialog
      isOpen
      onOpenChange={(open) => !open && onClose()}
      title={title}
      description={description}
      tone={danger ? "danger" : "default"}
      confirmLabel={confirmLabel}
      cancelLabel={t("dialog.cancel")}
      isConfirmDisabled={blocked}
      // 계정 삭제는 이름을 똑같이 넣어야 단추가 켜진다. 그 칸의 Enter 도 확인이다(`danger` 의 기본은 아니다).
      confirmsOnEnter
      onConfirm={onConfirm}
      errorMessage={(error) => <Failure failure={failureOf(error)} />}
      fallbackFocusRef={pageTitle}
    >
      {children}
    </UiConfirmDialog>
  );
}

/** 입력 창. 처음 초점은 `autoFocus` 를 준 첫 입력이다. 브라우저의 입력 검사를 거친 뒤에만 `onConfirm` 을 부른다. */
export function FormDialog({ title, confirmLabel, blocked, onConfirm, onClose, children }: Props) {
  const form = useId();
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
      fallbackFocusRef={pageTitle}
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
