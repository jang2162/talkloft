import { useState } from "react";
import { Empty, ErrorState, Header, Loading } from "./shared";
import { SaveNote, type SaveResult, useScreen } from "./useScreen";

/**
 * 「사전」(config.md 「1단계 설정 화면」, 「dictionary.yaml」): 용어 목록과 치환 규칙을 하나씩 더하고 지운다. 항목의
 * 자리(`position`)는 쓰기 경로가 정한다 — 더한 것은 끝에 붙는다.
 */
export function Dictionary() {
  const { load, read, save } = useScreen();
  const [term, setTerm] = useState("");
  const [rule, setRule] = useState({ pattern: "", to: "", regex: false, particles: true });
  const [result, setResult] = useState<{ where: "terms" | "rules"; result: SaveResult } | null>(null);

  if (load.state === "loading") return <Loading label="사전을 읽는 중이에요" />;
  if (load.state === "error") return <ErrorState message={load.message} onRetry={read} />;
  const view = load.data;
  const run = (where: "terms" | "rules", edit: Parameters<typeof save>[0], after?: () => void) =>
    void save(edit).then((r) => {
      setResult({ where, result: r });
      if (r.status === "saved") after?.();
    });
  const noteFor = (where: "terms" | "rules") => (result?.where === where ? result.result : null);

  return (
    <section>
      <Header title="사전">받아쓰기에 자주 나오는 낱말을 알려 주고, 잘못 들은 말을 고쳐 넣어요.</Header>

      <h2>용어</h2>
      <p className="hint">STT 와 LLM 정리에 함께 알려 주는 낱말이에요. 앞에 있는 것이 먼저예요.</p>
      {view.vocabulary.length === 0 ? (
        <Empty title="아직 용어가 없어요" />
      ) : (
        <ul className="chips" aria-label="용어 목록">
          {view.vocabulary.map((t) => (
            <li key={t}>
              <span>{t}</span>
              <button type="button" className="chip-remove" aria-label={`${t} 지우기`} onClick={() => run("terms", { kind: "remove_term", term: t })}>
                ×
              </button>
            </li>
          ))}
        </ul>
      )}
      <form
        className="inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          run("terms", { kind: "add_term", term }, () => setTerm(""));
        }}
      >
        <input type="text" aria-label="더할 용어" placeholder="예: Kubernetes" value={term} onChange={(e) => setTerm(e.target.value)} />
        <button type="submit" disabled={!term.trim()}>
          더하기
        </button>
      </form>
      <SaveNote result={noteFor("terms")} />

      <h2>치환 규칙</h2>
      <p className="hint">받아쓴 말에서 「찾을 말」을 「바꿀 말」로 바꿔요. 긴 것부터 적용하고, 조사가 붙어도 바꿔요(「리액트를」 → 「React를」).</p>
      {view.replacements.length === 0 ? (
        <Empty title="아직 치환 규칙이 없어요" />
      ) : (
        <table className="rules">
          <thead>
            <tr>
              <th scope="col">찾을 말</th>
              <th scope="col">바꿀 말</th>
              <th scope="col">방식</th>
              <th scope="col">
                <span className="visually-hidden">지우기</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {view.replacements.map((r) => (
              <tr key={r.match}>
                <td>
                  <code>{r.match}</code>
                </td>
                <td>{r.to}</td>
                <td className="hint">
                  {[r.regex ? "정규식" : "글자 그대로", r.particles ? "조사 살림" : "조사 안 살림"].join(" · ")}
                </td>
                <td>
                  <button
                    type="button"
                    className="secondary"
                    onClick={() => run("rules", { kind: "remove_replacement", pattern: r.match })}
                  >
                    지우기
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <form
        className="rule-form"
        onSubmit={(e) => {
          e.preventDefault();
          run(
            "rules",
            { kind: "put_replacement", replacement: { match: rule.pattern, to: rule.to, regex: rule.regex, particles: rule.particles } },
            () => setRule({ pattern: "", to: "", regex: false, particles: true }),
          );
        }}
      >
        <input type="text" aria-label="찾을 말" placeholder="찾을 말 (예: 리액트)" value={rule.pattern} onChange={(e) => setRule({ ...rule, pattern: e.target.value })} />
        <input type="text" aria-label="바꿀 말" placeholder="바꿀 말 (예: React)" value={rule.to} onChange={(e) => setRule({ ...rule, to: e.target.value })} />
        <label className="check">
          <input type="checkbox" checked={rule.regex} onChange={(e) => setRule({ ...rule, regex: e.target.checked })} />
          정규식
        </label>
        <label className="check">
          <input type="checkbox" checked={rule.particles} onChange={(e) => setRule({ ...rule, particles: e.target.checked })} />
          조사 살리기
        </label>
        <button type="submit" disabled={!rule.pattern.trim()}>
          더하기
        </button>
      </form>
      <p className="hint">찾을 말이 이미 있는 규칙이면 그 규칙을 바꿔요.</p>
      <SaveNote result={noteFor("rules")} />
    </section>
  );
}
