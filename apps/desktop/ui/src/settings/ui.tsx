import { type InputHTMLAttributes, type KeyboardEvent, type ReactNode, type RefObject, useEffect, useId, useRef, useState } from "react";
import type { Origin } from "../bindings";
import type { Tone } from "../format";
import { t } from "../i18n/index.ts";
import { isChanged, navCountText, type ReloadToast, SAVED_CHECK_MS, tabKeyTarget } from "./frame";
import { Icon } from "../Icon";
import type { IconName } from "../iconPaths";
import type { RowNote } from "./prefsLogic";

// 설정 창의 공통 부품(config.md 「설정 창의 틀」, D-68 「공통 원칙」). 모양은 styles.css 「공통 부품」.

export { Icon };

/** 상태 점. 색만으로 뜻을 전하지 않도록 늘 글자와 함께 쓴다. */
export function StatusDot({ tone }: { tone: Tone }) {
  return <span className={`status-dot tone-${tone}`} aria-hidden="true" />;
}

/** 내비 항목 옆 숫자 배지(기록의 「주의 필요」 수). 값이 없으면 아무것도 그리지 않는다. */
export function NavCount({ count, label }: { count: number | null | undefined; label: string }) {
  const text = navCountText(count);
  if (text == null) return null;
  return (
    <span className="nav-count">
      <span aria-hidden="true">{text}</span>
      <span className="visually-hidden">
        {t().common.navCount(label, count ?? 0)}
      </span>
    </span>
  );
}

/**
 * 묶음 카드. 제목은 카드 위에 작게, 오른쪽에 「모두 보기」 같은 곁 동작을 둘 수 있다. `count` 는 제목 옆 개수 칩(「용어 7」),
 * `hint` 는 제목 줄의 짧은 설명이다. `bare` 면 같은 머리 아래 자식을 카드로 감싸지 않는다(단추 줄처럼 카드가 어울리지 않는 묶음).
 */
export function Group({
  title,
  count,
  hint,
  action,
  bare,
  children,
}: {
  title?: string;
  count?: number;
  hint?: ReactNode;
  action?: ReactNode;
  bare?: boolean;
  children: ReactNode;
}) {
  return (
    <section className="group-block">
      {(title || action) && (
        <div className="group-title">
          {title && (
            <h2>
              {title}
              {count != null && <span className="chip tone-muted">{count}</span>}
            </h2>
          )}
          {hint && <small className="group-hint">{hint}</small>}
          {action && <span className="group-action">{action}</span>}
        </div>
      )}
      {bare ? children : <div className="group">{children}</div>}
    </section>
  );
}

/**
 * 묶음 카드 안의 한 줄: 라벨 왼쪽, 값 오른쪽. 값 앞에 저장 체크 표시·바뀜 표시가 붙고, 오류는 줄 아래에 고정한다.
 * `saved` 는 `useSavedCheck` 의 값, `changed` 는 칸의 `origin` 과 되돌리기(키 지우기) 동작이다. `note` 는 줄 아래에 고정하는
 * 오류·경고·안내(진단 줄을 붙일 수 있다), `below` 는 줄 아래에 붙는 그 밖의 것(진행 막대 등)이다.
 */
export function Row({
  label,
  hint,
  error,
  note,
  saved,
  changed,
  below,
  dimmed,
  children,
}: {
  label: ReactNode;
  hint?: ReactNode;
  error?: ReactNode;
  note?: RowNote | null;
  saved?: number | null;
  changed?: { origin: Origin; onReset: () => void; field: string };
  below?: ReactNode;
  dimmed?: boolean;
  children?: ReactNode;
}) {
  return (
    <div className={dimmed ? "row dimmed" : "row"}>
      <div className="row-main">
        <div className="row-label">
          <span className="row-name">{label}</span>
          {hint && <small>{hint}</small>}
        </div>
        <div className="row-value">
          {saved !== undefined && <SavedCheck at={saved} />}
          {changed && <ChangedMark origin={changed.origin} onReset={changed.onReset} field={changed.field} />}
          {children}
        </div>
      </div>
      {error && (
        <div className="row-error tone-text tone-error" role="alert">
          {error}
        </div>
      )}
      {note && <RowNoteView note={note} />}
      {below}
    </div>
  );
}

/** 줄 아래에 고정하는 한 줄과 진단 줄. 오류만 바로 읽히게 `alert` 다. */
export function RowNoteView({ note }: { note: RowNote }) {
  return (
    <div className={`row-error tone-text tone-${note.tone}`} role={note.tone === "error" ? "alert" : "status"}>
      <span>{note.text}</span>
      {note.details.length > 0 && <pre>{note.details.join("\n")}</pre>}
    </div>
  );
}

/**
 * 글칸. `Enter`·칸을 떠날 때 `onCommit` 을 부른다(config.md 「설정 창의 틀」 「저장은 한 가지다」). 값을 바꿨는지는 부르는 쪽이
 * 가린다(`commitText`). 저장된 값이 바뀌면(저장·다른 곳에서 바뀜) 칸도 따라간다. `Esc` 는 고치던 것을 버린다.
 */
export function CommitInput({
  value,
  onCommit,
  ...rest
}: { value: string | null; onCommit: (draft: string) => void } & Omit<
  InputHTMLAttributes<HTMLInputElement>,
  "value" | "onChange" | "onBlur" | "onKeyDown"
>) {
  const [draft, setDraft] = useState(value ?? "");
  // `Enter` 로 넘긴 값을 칸을 떠날 때 다시 넘기지 않는다 — 저장된 값이 돌아오기 전이라 부르는 쪽이 같은 값을 또 쓴다.
  const committed = useRef<string | null>(null);
  useEffect(() => {
    setDraft(value ?? "");
    committed.current = null;
  }, [value]);
  const commit = () => {
    if (committed.current === draft) return;
    committed.current = draft;
    onCommit(draft);
  };
  return (
    <input
      type="text"
      spellCheck={false}
      {...rest}
      value={draft}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          commit();
        } else if (e.key === "Escape") {
          setDraft(value ?? "");
        }
      }}
    />
  );
}

/**
 * 바뀐 칸 표시: 점과 되돌리기 아이콘. 설정 DB에 사용자 값이 있을 때(`origin` 이 `stored`)만 그린다. 되돌리기는 「기본값으로」와
 * 같은 쓰기(키 지우기)다. 내장 기본값이 없는 칸에는 이 부품을 붙이지 않는다(config.md 「설정 창의 틀」).
 */
export function ChangedMark({ origin, onReset, field }: { origin: Origin; onReset: () => void; field: string }) {
  if (!isChanged(origin)) return null;
  return (
    <>
      <span className="changed-dot" title={t().common.changedTitle}>
        <span className="visually-hidden">{t().common.changed}</span>
      </span>
      <IconButton icon="reset" label={t().common.resetField(field)} onClick={onReset} />
    </>
  );
}

export function IconButton({
  icon,
  label,
  onClick,
  className,
}: {
  icon: IconName;
  label: string;
  onClick: () => void;
  className?: string;
}) {
  return (
    <button
      type="button"
      className={className ? `icon-button ${className}` : "icon-button"}
      aria-label={label}
      title={label}
      onClick={onClick}
    >
      <Icon name={icon} />
    </button>
  );
}

/**
 * 켜고 끄는 스위치. 누르면 바로 `onChange`(저장)다 — 「고르면 즉시」(config.md 「설정 창의 틀」). 글자 라벨을 함께 둬 켜짐을
 * 색만으로 전하지 않는다(보조기술은 `role="switch"` 의 `aria-checked` 로 읽는다).
 */
export function Switch({ checked, onChange, label }: { checked: boolean; onChange: (next: boolean) => void; label: string }) {
  return (
    <button type="button" role="switch" aria-checked={checked} className="switch" onClick={() => onChange(!checked)}>
      <span className="switch-track" aria-hidden="true">
        <span className="switch-thumb" />
      </span>
      {label}
    </button>
  );
}

/**
 * 저장 체크 표시를 띄우는 값. `mark()` 를 부를 때마다 새 값이 되고 `SavedCheck` 가 1.5초 보인다. 저장하지 않았으면(값이
 * 같거나 오류) 부르지 않는다.
 */
export function useSavedCheck(): [number | null, () => void] {
  const [at, setAt] = useState<number | null>(null);
  return [at, () => setAt((n) => (n ?? 0) + 1)];
}

/** 「저장됨」 체크. 자리는 늘 잡아 두어 나타나고 사라질 때 줄이 밀리지 않는다. */
export function SavedCheck({ at }: { at: number | null }) {
  const [visible, setVisible] = useState(false);
  useEffect(() => {
    if (at == null) return;
    setVisible(true);
    const timer = window.setTimeout(() => setVisible(false), SAVED_CHECK_MS);
    return () => window.clearTimeout(timer);
  }, [at]);
  return (
    <span className={visible ? "saved-check visible" : "saved-check"} role="status">
      {visible && (
        <>
          <Icon name="check" />
          {t().common.savedCheck}
        </>
      )}
    </span>
  );
}

export type TabItem<T extends string> = { id: T; label: string };

/** 긴 화면을 나누는 탭 줄. 패널은 `TabPanel` 로 짝을 맞춘다. 좌우·Home·End 로 옮기고 고른 탭만 Tab 순서에 든다. */
export function Tabs<T extends string>({
  tabs,
  current,
  onChange,
  label,
  idPrefix,
}: {
  tabs: TabItem<T>[];
  current: T;
  onChange: (id: T) => void;
  label: string;
  idPrefix: string;
}) {
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const onKeyDown = (e: KeyboardEvent, index: number) => {
    const next = tabKeyTarget(e.key, index, tabs.length);
    if (next == null) return;
    e.preventDefault();
    onChange(tabs[next].id);
    refs.current[next]?.focus();
  };
  return (
    <div className="tabbar" role="tablist" aria-label={label}>
      {tabs.map((tab, i) => (
        <button
          key={tab.id}
          ref={(el) => {
            refs.current[i] = el;
          }}
          type="button"
          role="tab"
          id={`${idPrefix}-tab-${tab.id}`}
          // 쓰는 쪽은 고른 탭의 패널만 그리므로, 없는 패널을 가리키지 않게 고른 탭에만 붙인다.
          aria-controls={tab.id === current ? `${idPrefix}-panel-${tab.id}` : undefined}
          aria-selected={tab.id === current}
          tabIndex={tab.id === current ? 0 : -1}
          onClick={() => onChange(tab.id)}
          onKeyDown={(e) => onKeyDown(e, i)}
        >
          {tab.label}
        </button>
      ))}
    </div>
  );
}

export function TabPanel({ idPrefix, id, children }: { idPrefix: string; id: string; children: ReactNode }) {
  return (
    <div role="tabpanel" id={`${idPrefix}-panel-${id}`} aria-labelledby={`${idPrefix}-tab-${id}`}>
      {children}
    </div>
  );
}

/**
 * 2~4개 중 하나를 고르는 분할 버튼. 고르면 바로 `onChange`(저장)다. 화살표는 포커스만 옮기고 Space·Enter 로 고른다 — 고르기가
 * 곧 저장이라, 라디오처럼 화살표마다 고르면 지나가는 값이 차례로 설정 DB에 쓰인다.
 */
export function Split<T extends string>({
  options,
  value,
  onChange,
  label,
}: {
  /** `disabled` 는 막힌 까닭이다(마우스를 올리면 보이고 보조기술은 `aria-disabled` 와 설명으로 읽는다). 막힌 칸도 화살표로
   * 지나갈 수 있어야 까닭을 읽을 수 있으므로 포커스는 받는다. */
  options: { value: T; label: string; disabled?: string }[];
  value: T;
  onChange: (value: T) => void;
  label: string;
}) {
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const onKeyDown = (e: KeyboardEvent, index: number) => {
    const key = e.key === "ArrowDown" ? "ArrowRight" : e.key === "ArrowUp" ? "ArrowLeft" : e.key;
    const next = tabKeyTarget(key, index, options.length);
    if (next == null) return;
    e.preventDefault();
    refs.current[next]?.focus();
  };
  // 고른 것이 목록에 없으면(모르는 값) 첫 칸이 Tab 순서를 받는다.
  const focusable = options.some((o) => o.value === value) ? value : options[0]?.value;
  return (
    <div className="split" role="radiogroup" aria-label={label}>
      {options.map((option, i) => (
        <button
          key={option.value}
          ref={(el) => {
            refs.current[i] = el;
          }}
          type="button"
          role="radio"
          aria-checked={option.value === value}
          aria-disabled={option.disabled ? true : undefined}
          aria-description={option.disabled}
          title={option.disabled}
          tabIndex={option.value === focusable ? 0 : -1}
          onClick={() => !option.disabled && option.value !== value && onChange(option.value)}
          onKeyDown={(e) => onKeyDown(e, i)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

/**
 * 창 아래 토스트 자리. 자리(live region)는 늘 그려 두고 안의 내용만 바꾼다 — 새로 붙은 live region 은 읽지 않는 보조기술이
 * 있다. 고정이 아닌 것은 부르는 쪽이 `RELOAD_TOAST_MS` 뒤 지운다. 진단 줄은 CLI 와 같은 모양 그대로 붙인다.
 */
export function Toast({ toast, onClose }: { toast: ReloadToast | null; onClose: () => void }) {
  return (
    <div className="toast-region" role="status">
      {toast && (
        <div className={`toast tone-${toast.tone}`} role={toast.tone === "error" ? "alert" : undefined}>
          <div className="toast-head">
            <Icon name={toast.tone === "ok" ? "check" : "alert"} className="toast-icon" />
            <span>{toast.text}</span>
            <IconButton icon="x" label={t().common.closeNotice} onClick={onClose} />
          </div>
          {toast.details.length > 0 && <pre>{toast.details.join("\n")}</pre>}
        </div>
      )}
    </div>
  );
}

/** 결과 한 줄(저장·연결·끊기 등). 오류는 바로 읽히게 `alert`, 나머지는 `status`. */
export type Notice = { tone: "ok" | "warn" | "error"; text: string };

export function NoticeLine({ notice }: { notice: Notice | null }) {
  if (!notice) return null;
  return (
    <p className={`callout tone-${notice.tone}`} role={notice.tone === "error" ? "alert" : "status"}>
      {notice.text}
    </p>
  );
}

/**
 * 되돌릴 수 없는 동작의 확인 단계: 묻는 문장, 빨간 동작 단추, 「취소」. 창 위 대화상자 대신 그 자리에서 한 번 더 묻는다 —
 * 프로필 지우기(`Profiles.tsx` 의 `⋯` 메뉴 확인 단계)와 같은 모양이다. 열리면 포커스가 「취소」로 가서 Enter·Space 를 한 번
 * 더 눌러도 동작하지 않고, Esc 는 취소다. 열고 닫는 것은 부르는 쪽이 정한다(단추 하나면 `ConfirmButton`).
 *
 * 단계를 연 단추는 대개 단계가 열린 동안 사라지므로, 닫힐 때 포커스가 갈 곳을 잃는다. 그때(포커스가 문서 몸으로 떨어졌을
 * 때)만 `returnFocus` 로 돌려준다 — 닫는 사이 사람이 다른 곳을 눌렀으면 건드리지 않는다.
 */
export function ConfirmStep({
  message,
  confirm,
  cancel = t().common.cancel,
  busy = false,
  waiting = false,
  returnFocus,
  onConfirm,
  onCancel,
}: {
  message: string;
  confirm: string;
  cancel?: string;
  busy?: boolean;
  /** 확인 단추만 잠근다(알릴 것을 읽는 중). 「취소」는 눌리고 포커스를 받는다. */
  waiting?: boolean;
  returnFocus?: RefObject<HTMLElement | null>;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const id = useId();
  const cancelRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    cancelRef.current?.focus();
    return () => {
      const lost = !document.activeElement || document.activeElement === document.body;
      if (lost) returnFocus?.current?.focus();
    };
  }, [returnFocus]);
  return (
    <div
      className="actions confirm-step"
      role="alertdialog"
      aria-labelledby={`${id}-message`}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || busy) return;
        // 창의 Esc(설정 창 닫기 등)로 번지지 않게 여기서 멈춘다.
        e.preventDefault();
        e.stopPropagation();
        onCancel();
      }}
    >
      <span id={`${id}-message`}>{message}</span>
      <button type="button" className="danger" disabled={busy || waiting} onClick={onConfirm}>
        {confirm}
      </button>
      <button ref={cancelRef} type="button" className="secondary" disabled={busy} onClick={onCancel}>
        {cancel}
      </button>
    </div>
  );
}

/** 누르면 `ConfirmStep` 으로 바뀌는 단추. 확인하면 단계를 닫고 `onConfirm` 을 부른다. */
export function ConfirmButton({
  label,
  message,
  confirm,
  cancel,
  disabled = false,
  onConfirm,
}: {
  label: string;
  message: string;
  confirm: string;
  cancel?: string;
  disabled?: boolean;
  onConfirm: () => void;
}) {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  if (open) {
    return (
      <ConfirmStep
        message={message}
        confirm={confirm}
        cancel={cancel}
        returnFocus={trigger}
        onConfirm={() => {
          setOpen(false);
          onConfirm();
        }}
        onCancel={() => setOpen(false)}
      />
    );
  }
  return (
    <button
      ref={trigger}
      type="button"
      className="secondary"
      aria-haspopup="dialog"
      disabled={disabled}
      onClick={() => setOpen(true)}
    >
      {label}
    </button>
  );
}
