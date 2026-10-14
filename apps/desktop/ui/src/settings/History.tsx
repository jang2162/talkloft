import { useEffect, useState } from "react";
import { commands, events, type HistoryItem } from "../bindings";
import { statusText } from "../format";

/** 기록 화면: 최근 발화 목록. 누르면 편집 창(storage.md 「수정을 어떻게 수집하나」). */
export function History() {
  const [items, setItems] = useState<HistoryItem[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const load = () =>
      void commands.recentHistory(100).then((r) => {
        if (r.status === "ok") setItems(r.data);
        else setError(r.error);
      });
    load();
    const off = events.dictationFinished.listen(load);
    return () => void off.then((f) => f());
  }, []);

  return (
    <section>
      <h1>기록</h1>
      {error && <p className="error">{error}</p>}
      {items.length === 0 && !error && <p>아직 기록이 없어요.</p>}
      <ul className="history">
        {items.map((item) => (
          <li key={item.id}>
            <a href={`#/edit/${item.id}/history_edit`}>
              <span className="meta">
                {item.created_at_ms ? new Date(item.created_at_ms).toLocaleString() : ""} ·{" "}
                {statusText[item.status] ?? item.status}
                {item.app_id ? ` · ${item.app_id}` : ""}
                {item.corrected ? " · 고침" : ""}
              </span>
              <span className="text">{item.text ?? "(내용 없음)"}</span>
            </a>
          </li>
        ))}
      </ul>
    </section>
  );
}
