import { useCallback, useEffect, useState } from "react";
import { commands, events, type HistoryItem } from "../bindings";
import { formatWhen, historyStatus } from "../format";
import { editRoute, fromResult, hrefOf, type Load } from "./logic";
import { Badge, Empty, ErrorState, Header, Loading } from "./shared";

/**
 * 기록 화면: 최근 발화 목록. 누르면 편집 창(storage.md 「수정을 어떻게 수집하나」).
 *
 * 클립보드에만 남았거나 입력하지 못한 발화는 눈에 띄게 표시한다. 알약 알림은 한 번에 하나라, 다음 발화의 알림에 밀린
 * 알림도 여기서는 사라지지 않는다(text-insertion.md 「붙여넣을 수 없는 경우」).
 */
export function History() {
  const [items, setItems] = useState<Load<HistoryItem[]>>({ state: "loading" });

  const load = useCallback(() => {
    void commands.recentHistory(100).then((r) => setItems(fromResult(r)));
  }, []);

  useEffect(() => {
    load();
    const off = events.dictationFinished.listen(load);
    return () => void off.then((f) => f());
  }, [load]);

  return (
    <section>
      <Header title="기록">최근 받아쓴 것이에요. 누르면 결과를 고쳐 수정 기록에 남길 수 있어요.</Header>
      {items.state === "loading" && <Loading label="기록을 읽는 중이에요" />}
      {items.state === "error" && <ErrorState message={items.message} onRetry={load} />}
      {items.state === "ready" && items.data.length === 0 && (
        <Empty title="아직 기록이 없어요">
          <p>단축키를 누르고 말하면 여기에 남아요.</p>
        </Empty>
      )}
      {items.state === "ready" && items.data.length > 0 && (
        <ul className="history">
          {items.data.map((item) => (
            <Row key={item.id} item={item} />
          ))}
        </ul>
      )}
    </section>
  );
}

function Row({ item }: { item: HistoryItem }) {
  const status = historyStatus(item.status);
  const attention = status.tone === "warn" || status.tone === "error" ? `attention-${status.tone}` : undefined;
  return (
    <li className={attention}>
      <a href={hrefOf(editRoute(item.id, "history_edit"))}>
        <span className="history-meta">
          <time>{formatWhen(item.created_at_ms, Date.now())}</time>
          <Badge tone={status.tone}>{status.label}</Badge>
          {item.corrected && <Badge tone="info">고침</Badge>}
          {item.app_id && <span className="app">{item.app_id}</span>}
        </span>
        <span className={item.text ? "history-text" : "history-text none"}>{item.text ?? "받아쓴 내용이 없어요"}</span>
        {status.hint && <span className="history-hint">{status.hint}</span>}
      </a>
    </li>
  );
}
