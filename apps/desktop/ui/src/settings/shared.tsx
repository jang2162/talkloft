import { type ReactNode, useEffect, useState } from "react";
import { commands, events, type Readiness } from "../bindings";
import { todoText, type Tone } from "../format";
import { hrefOf, onboardingRoute } from "./logic";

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

/** 준비 상태의 할 일 목록. 누르면 그 안내 단계로 간다. */
export function ReadinessList({ readiness }: { readiness: Readiness | null }) {
  if (!readiness) return <Loading label="준비 상태를 확인하는 중이에요" />;
  if (readiness.ready) return <p className="callout tone-ok">받아쓸 준비가 됐어요.</p>;
  return (
    <ul className="todos">
      {readiness.todos.map((todo, i) => (
        <li key={i}>
          <a href={hrefOf(onboardingRoute(todo.step))}>{todoText(todo.item)}</a>
        </li>
      ))}
    </ul>
  );
}

export function Loading({ label = "불러오는 중이에요" }: { label?: string }) {
  return (
    <p className="loading" role="status">
      <span className="spinner" aria-hidden />
      {label}
    </p>
  );
}

/** 읽기·저장이 실패했을 때. 다시 해 볼 수 있으면 버튼을 둔다. */
export function ErrorState({ message, onRetry }: { message: string; onRetry?: () => void }) {
  return (
    <div className="callout tone-error" role="alert">
      <p className="error-text">{message}</p>
      {onRetry && (
        <button type="button" className="secondary" onClick={onRetry}>
          다시 시도
        </button>
      )}
    </div>
  );
}

export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="empty">
      <p className="empty-title">{title}</p>
      {children}
    </div>
  );
}

export function Badge({ tone, children }: { tone: Tone; children: ReactNode }) {
  return <span className={`badge tone-${tone}`}>{children}</span>;
}

/** 절 머리. 제목 하나와, 있으면 그 절이 하는 일 한 줄. */
export function Header({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <header className="section-header">
      <h1>{title}</h1>
      {children && <p className="lede">{children}</p>}
    </header>
  );
}

export const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.userAgent);
