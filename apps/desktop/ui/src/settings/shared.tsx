import { type ReactNode, useCallback, useEffect, useState } from "react";
import { commands, events, type Readiness } from "../bindings";
import { todoText, type Tone } from "../format";
import { t } from "../i18n/index.ts";
import { listenForAttentionRefresh } from "./historyLogic";
import { hrefOf, onboardingRoute } from "./logic";

/** 설정 창 안에서 경로를 옮긴다. 경로 모양은 src-tauri `events::route` 와 같다. */
export function go(route: string) {
  window.location.hash = route;
}

/**
 * 「주의 필요」 수(`attention_count`). 설정 창이 한 번 읽어 내비 배지와 기록 화면 필터 칩에 같은 값을 준다 — 둘이 따로
 * 세면 읽는 때가 달라 수가 갈린다. `key` 가 바뀌면(절을 옮길 때) 다시 센다. 못 읽으면 `null`(배지를 숨긴다).
 */
export function useAttentionCount(key: string): number | null {
  const [count, setCount] = useState<number | null>(null);
  const read = useCallback(() => {
    void commands.attentionCount().then((r) => setCount(r.status === "ok" ? r.data : null));
  }, []);
  useEffect(() => listenForAttentionRefresh(events, window, read), [read]);
  useEffect(read, [read, key]);
  return count;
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

/** 준비 상태의 할 일 목록. 누르면 그 안내 단계(동기화 할 일은 「동기화」 화면)로 간다. */
export function ReadinessList({ readiness }: { readiness: Readiness | null }) {
  if (!readiness) return <Loading label={t().common.readinessChecking} />;
  if (readiness.ready) return <p className="callout tone-ok">{t().common.readyToDictate}</p>;
  return (
    <ul className="todos">
      {readiness.todos.map((todo, i) => (
        <li key={i}>
          <a href={hrefOf(todo.route ?? onboardingRoute(todo.step))}>{todoText(todo.item)}</a>
        </li>
      ))}
    </ul>
  );
}

export function Loading({ label = t().common.loading }: { label?: string }) {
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
          {t().common.retry}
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
