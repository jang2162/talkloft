import { Button, Field, Kbd, Link, Textarea } from "@develma/ui";
import { useCallback, useEffect, useState } from "react";
import { commands, type EditSource, type HistoryDetail, ROUTES } from "../bindings";
import { formatWhen, historyStatus, saveMessage, type Tone } from "../format";
import { t } from "../i18n/index.ts";
import { fromResult, hrefOf, type Load } from "./logic";
import { isMac } from "./shared";
import { Badge, Callout, Empty, ErrorState, Header, Loading } from "./uikit";

/** 결과 편집 창. 기록 화면과 `fix_last` 가 같은 창을 쓰고 `source` 만 다르다. */
export function Editor({ id, source }: { id: string; source: EditSource }) {
  const [detail, setDetail] = useState<Load<HistoryDetail | null>>({ state: "loading" });
  const [text, setText] = useState("");
  const [message, setMessage] = useState<{ text: string; tone: Tone } | null>(null);
  const [saving, setSaving] = useState(false);

  const load = useCallback(() => {
    setDetail({ state: "loading" });
    setMessage(null);
    void commands.historyDetail(id).then((r) => {
      setDetail(fromResult(r));
      if (r.status === "ok" && r.data) {
        setText(r.data.corrected_text ?? r.data.final_text ?? r.data.replaced_text ?? "");
      }
    });
  }, [id]);

  useEffect(load, [load]);

  const save = () => {
    if (saving) return;
    setSaving(true);
    void commands.saveCorrection(id, text, source).then((r) => {
      setSaving(false);
      setMessage(saveMessage(r));
    });
  };

  if (detail.state === "loading") return <Loading label={t().history.loading} />;
  if (detail.state === "error") return <ErrorState message={detail.message} onRetry={load} />;
  if (!detail.data) {
    return (
      <Empty title={t().history.editor.notFound} action={<Link href={hrefOf(ROUTES.history)}>{t().history.editor.back}</Link>}>
        {t().history.editor.notFoundBody}
      </Empty>
    );
  }
  const d = detail.data;
  const status = historyStatus(d.item.status);
  return (
    <section>
      <p className="crumb">
        <Link href={hrefOf(ROUTES.history)}>{t().history.editor.breadcrumb}</Link>
      </p>
      <Header title={source === "fix_last" ? t().history.editor.titleLast : t().history.editor.title}>
        {t().history.editor.intro}
      </Header>
      <p className="kit-meta kit-hint">
        <time>{formatWhen(d.item.created_at_ms, Date.now())}</time>
        <Badge tone={status.tone}>{status.label}</Badge>
        {d.item.app_id && <span>{d.item.app_id}</span>}
        {d.stt_model && <span>{d.stt_model}</span>}
        {d.latency_ms != null && <span>{d.latency_ms} ms</span>}
      </p>
      <Field label={t().history.editor.raw} className="kit-top">
        <Textarea readOnly value={d.raw_text ?? ""} rows={3} />
      </Field>
      <Field label={t().history.editor.wanted} className="kit-top">
        <Textarea
          autoFocus
          value={text}
          rows={5}
          onChange={(e) => {
            setText(e.target.value);
            setMessage(null);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
              e.preventDefault();
              save();
            }
          }}
        />
      </Field>
      <div className="kit-form kit-actions kit-top">
        <Button disabled={saving} onClick={save}>
          {saving ? t().history.editor.saving : t().history.editor.save}
        </Button>
        <Kbd>{isMac ? "⌘" : "Ctrl"}+Enter</Kbd>
      </div>
      {message && (
        <Callout tone={message.tone} live>
          {message.text}
        </Callout>
      )}
    </section>
  );
}
