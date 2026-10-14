import { useEffect, useState } from "react";
import { commands, type EditSource, type HistoryDetail } from "../bindings";
import { statusText } from "../format";

/** 결과 편집 창. 기록 화면과 `fix_last` 가 같은 창을 쓰고 `source` 만 다르다. */
export function Editor({ id, source }: { id: string; source: EditSource }) {
  const [detail, setDetail] = useState<HistoryDetail | null>(null);
  const [text, setText] = useState("");
  const [message, setMessage] = useState<string | null>(null);

  useEffect(() => {
    setMessage(null);
    void commands.historyDetail(id).then((r) => {
      if (r.status !== "ok") return setMessage(r.error);
      setDetail(r.data);
      const d = r.data;
      setText(d?.corrected_text ?? d?.final_text ?? d?.replaced_text ?? "");
    });
  }, [id]);

  if (!detail) return <section>{message ?? "불러오는 중…"}</section>;
  return (
    <section>
      <h1>결과 고치기</h1>
      <p className="meta">
        {statusText[detail.item.status] ?? detail.item.status}
        {detail.item.app_id ? ` · ${detail.item.app_id}` : ""}
        {detail.stt_model ? ` · ${detail.stt_model}` : ""}
      </p>
      <label>
        STT 원문
        <textarea readOnly value={detail.raw_text ?? ""} rows={3} />
      </label>
      <label>
        내가 원한 결과
        <textarea autoFocus value={text} onChange={(e) => setText(e.target.value)} rows={5} />
      </label>
      <div className="row">
        <button
          onClick={() =>
            void commands.saveCorrection(id, text, source).then((r) =>
              setMessage(r.status === "ok" ? "저장했어요." : r.error),
            )
          }
        >
          저장
        </button>
        <a href="#/history">기록으로</a>
      </div>
      {message && <p>{message}</p>}
    </section>
  );
}
