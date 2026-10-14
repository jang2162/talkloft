import { useEffect, useState } from "react";
import { commands, events, type Readiness } from "../bindings";
import { todoText } from "../format";

/** 설정 창 안에서 경로를 옮긴다. 경로 모양은 src-tauri `events::route` 와 같다. */
export function go(route: string) {
  window.location.hash = route;
}

export function useReadiness(): Readiness | null {
  const [readiness, setReadiness] = useState<Readiness | null>(null);
  useEffect(() => {
    void commands.readiness().then((r) => {
      if (r.status === "ok") setReadiness(r.data);
    });
    const off = events.readinessChanged.listen((e) => setReadiness(e.payload));
    return () => void off.then((f) => f());
  }, []);
  return readiness;
}

export function ReadinessList({ readiness }: { readiness: Readiness | null }) {
  if (!readiness) return <p>준비 상태 확인 중…</p>;
  if (readiness.ready) return <p className="ok">준비됨</p>;
  return (
    <ul className="todos">
      {readiness.todos.map((todo, i) => (
        <li key={i}>
          <a href={`#/onboarding/${todo.step}`}>{todoText(todo.item)}</a>
        </li>
      ))}
    </ul>
  );
}
