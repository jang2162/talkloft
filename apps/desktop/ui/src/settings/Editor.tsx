import { useCallback, useEffect, useState } from "react";
import { commands, type EditSource, type HistoryDetail, ROUTES } from "../bindings";
import { formatWhen, historyStatus, saveMessage, type Tone } from "../format";
import { t } from "../i18n/index.ts";
import { fromResult, hrefOf, type Load } from "./logic";
import { Badge, Empty, ErrorState, Header, isMac, Loading } from "./shared";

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
      <Empty title={t().history.editor.notFound}>
        <p>{t().history.editor.notFoundBody}</p>
        <a href={hrefOf(ROUTES.history)}>{t().history.editor.back}</a>
      </Empty>
    );
  }
  const d = detail.data;
  const status = historyStatus(d.item.status);
  return (
    <section>
      <p className="crumb">
        <a href={hrefOf(ROUTES.history)}>{t().history.editor.breadcrumb}</a>
      </p>
      <Header title={source === "fix_last" ? t().history.editor.titleLast : t().history.editor.title}>
        {t().history.editor.intro}
      </Header>
      <p className="history-meta">
        <time>{formatWhen(d.item.created_at_ms, Date.now())}</time>
        <Badge tone={status.tone}>{status.label}</Badge>
        {d.item.app_id && <span className="app">{d.item.app_id}</span>}
        {d.stt_model && <span className="app">{d.stt_model}</span>}
        {d.latency_ms != null && <span className="app">{d.latency_ms} ms</span>}
      </p>
      <label className="field">
        <span>{t().history.editor.raw}</span>
        <textarea readOnly value={d.raw_text ?? ""} rows={3} />
      </label>
      <label className="field">
        <span>{t().history.editor.wanted}</span>
        <textarea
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
      </label>
      <div className="actions">
        <button type="button" disabled={saving} onClick={save}>
          {saving ? t().history.editor.saving : t().history.editor.save}
        </button>
        <span className="hint">{isMac ? "⌘" : "Ctrl"}+Enter</span>
      </div>
      {message && (
        <p className={`callout tone-${message.tone}`} role="status">
          {message.text}
        </p>
      )}
    </section>
  );
}
