// 만든 때 한 번만 받는 링크와 QR. 값은 받은 props 에만 있고 주소·저장소·로그에 남기지 않는다.
import { useId, useRef, useState } from "react";
import { Dialog } from "./ConfirmDialog";
import { t } from "./i18n/index.ts";
import type { LinkReply } from "./types";

/** `navigator.clipboard` 는 https 와 localhost 에만 있다. 못 쓰면 거짓이다. */
export async function copyLink(clipboard: Pick<Clipboard, "writeText"> | undefined, text: string): Promise<boolean> {
  if (!clipboard) return false;
  try {
    await clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** QR 둘레의 빈 칸 수. */
const QUIET = 4;

type Props = { title: string; reply: LinkReply; note: string | null; onClose: () => void };

export function LinkDialog({ title, reply, note, onClose }: Props) {
  const id = useId();
  const field = useRef<HTMLTextAreaElement>(null);
  const [copied, setCopied] = useState<boolean | null>(null);
  const side = reply.qr.size + QUIET * 2;

  const copy = async () => {
    const done = await copyLink(navigator.clipboard, reply.link);
    if (!done) {
      field.current?.focus();
      field.current?.select();
    }
    setCopied(done);
  };

  return (
    <Dialog labelledBy={id} onClose={onClose}>
      <h2 id={id}>{title}</h2>
      <p className="callout tone-warn">{t("link.once")}</p>
      {note && <p className="callout tone-warn">{note}</p>}
      {/* 색을 고정한다. 어두운 모양을 따르면 휴대폰이 읽지 못한다. */}
      <svg className="qr" role="img" aria-label={t("link.qr")} viewBox={`${-QUIET} ${-QUIET} ${side} ${side}`}>
        <rect x={-QUIET} y={-QUIET} width={side} height={side} fill="#ffffff" />
        <path d={reply.qr.path} fill="#000000" />
      </svg>
      <label className="field">
        {t("link.field")}
        <textarea ref={field} readOnly rows={3} spellCheck={false} value={reply.link} onFocus={(e) => e.target.select()} />
      </label>
      <p className="hint" role="status">
        {copied === null ? "" : t(copied ? "link.copied" : "link.copyByHand")}
      </p>
      <div className="actions end">
        <button type="button" className="secondary" onClick={copy}>
          {t("link.copy")}
        </button>
        <button type="button" onClick={onClose}>
          {t("dialog.close")}
        </button>
      </div>
    </Dialog>
  );
}
