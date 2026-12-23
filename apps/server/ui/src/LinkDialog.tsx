// 만든 때 한 번만 받는 링크와 QR. 값은 받은 props 에만 있고 주소·저장소·로그에 남기지 않는다.
import { Alert, Button, CopyField, Dialog, Field, Stack } from "@develma/ui";
import { useReturnFocus } from "./ConfirmDialog";
import { t } from "./i18n/index.ts";
import type { LinkReply } from "./types";

/** QR 둘레의 빈 칸 수. */
const QUIET = 4;

type Props = { title: string; reply: LinkReply; note: string | null; onClose: () => void };

export function LinkDialog({ title, reply, note, onClose }: Props) {
  const returnFocusRef = useReturnFocus();
  return (
    <Dialog
      isOpen
      onOpenChange={(open) => !open && onClose()}
      title={title}
      showCloseButton={false}
      returnFocusRef={returnFocusRef}
      footer={<Button onClick={onClose}>{t("dialog.close")}</Button>}
    >
      <LinkBody reply={reply} note={note} />
    </Dialog>
  );
}

export function LinkBody({ reply, note }: Pick<Props, "reply" | "note">) {
  const side = reply.qr.size + QUIET * 2;
  return (
    <Stack gap="sm">
      <Alert color="warn">{t("link.once")}</Alert>
      {note && <Alert color="warn">{note}</Alert>}
      {/* 색을 고정한다. 어두운 모양을 따르면 휴대폰이 읽지 못한다. */}
      <svg className="qr" role="img" aria-label={t("link.qr")} viewBox={`${-QUIET} ${-QUIET} ${side} ${side}`}>
        <rect x={-QUIET} y={-QUIET} width={side} height={side} fill="#ffffff" />
        <path d={reply.qr.path} fill="#000000" />
      </svg>
      <Field label={t("link.field")}>
        <CopyField
          value={reply.link}
          copyLabel={t("link.copy")}
          copiedLabel={t("link.copied")}
          failedLabel={t("link.copyByHand")}
          spellCheck={false}
          autoFocus
        />
      </Field>
    </Stack>
  );
}
