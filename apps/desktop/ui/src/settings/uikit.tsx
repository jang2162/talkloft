import {
  Alert,
  Badge as UiBadge,
  Button,
  Checkbox,
  Code,
  CodeBlock,
  ConfirmDialog,
  EmptyState,
  Field,
  Heading,
  IconButton as UiIconButton,
  Progress,
  Segment,
  SegmentedControl,
  SettingsGroup,
  SettingsRow,
  Spinner,
  Stack,
  Switch as UiSwitch,
  Tab,
  TabList,
  TabPanel as UiTabPanel,
  Tabs as UiTabs,
  Text,
  TextInput,
  type TextInputProps,
  Tooltip,
} from "@develma/ui";
import { type ReactNode, type RefObject, useEffect, useId, useRef, useState } from "react";
import type { Origin } from "../bindings";
import type { Tone } from "../format";
import { t } from "../i18n/index.ts";
import { Icon } from "../Icon";
import type { IconName } from "../iconPaths";
import { isChanged, navCountText, SAVED_CHECK_MS } from "./frame";
import type { RowNote } from "./prefsLogic";

// 설정 창의 부품을 @develma/ui 로 그린 것. 이름과 props 는 `ui.tsx`·`shared.tsx` 와 같아, 옮긴 화면은 불러오는 곳만 바꾼다.
// 화면을 모두 옮기면 `ui.tsx` 의 같은 부품을 지운다. 저장 시점(고르면 바로, Enter·칸을 떠날 때)은 여기서도 앱이 갖는다.

const COLOR = { ok: "success", info: "info", warn: "warn", error: "danger" } as const;

/** 토스트의 색. 실패(`danger`)는 저절로 닫히지 않는다. */
export const TOAST_COLOR = COLOR;

/** 설정 줄을 담는 카드. `Group bare` 안에서 줄과 다른 것을 나눌 때 쓴다. */
export const Rows = SettingsGroup;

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
  const id = useId();
  return (
    <section className="kit-group" aria-labelledby={title ? id : undefined}>
      {(title || action) && (
        <div className="kit-group-head">
          {title && (
            <Heading level={2} size="title" id={id}>
              {title}{" "}
              {count != null && (
                <Text color="muted" weight="regular">
                  {count}
                </Text>
              )}
            </Heading>
          )}
          {action}
        </div>
      )}
      {hint && (
        <Text as="p" size="sm" color="muted">
          {hint}
        </Text>
      )}
      {bare ? children : <SettingsGroup aria-labelledby={title ? id : undefined}>{children}</SettingsGroup>}
    </section>
  );
}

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
  const showSaved = useShown(saved ?? null);
  const failed = error ?? (note?.tone === "error" ? <NoteText note={note} /> : null);
  return (
    <div className={dimmed ? "kit-row dimmed" : "kit-row"}>
      <SettingsRow
        label={label}
        description={hint}
        error={failed}
        status={showSaved ? "saved" : undefined}
        statusLabel={t().common.savedCheck}
        onReset={changed && isChanged(changed.origin) ? changed.onReset : undefined}
        resetLabel={changed && t().common.resetField(changed.field)}
      >
        {children}
      </SettingsRow>
      {note && note.tone !== "error" && <RowNoteView note={note} />}
      {below}
    </div>
  );
}

function NoteText({ note }: { note: RowNote }) {
  return (
    <span role={note.tone === "error" ? "alert" : "status"}>
      {note.text}
      {note.details.length > 0 && <span className="kit-details">{note.details.join("\n")}</span>}
    </span>
  );
}

/** 줄 아래에 고정하는 안내와 진단 줄. */
export function RowNoteView({ note }: { note: RowNote }) {
  return (
    <div className={`kit-note tone-${note.tone}`}>
      <NoteText note={note} />
    </div>
  );
}

export function CommitInput({
  value,
  onCommit,
  ...rest
}: { value: string | null; onCommit: (draft: string) => void } & Omit<
  TextInputProps,
  "value" | "onChange" | "onBlur" | "onKeyDown"
>) {
  const [draft, setDraft] = useState(value ?? "");
  // `Enter` 로 넘긴 값을 칸을 떠날 때 다시 넘기지 않는다.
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
    <TextInput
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

/** 내비 항목 옆 숫자(기록의 「주의 필요」 수). 값이 없으면 아무것도 그리지 않는다. */
export function NavCount({ count, label }: { count: number | null | undefined; label: string }) {
  const text = navCountText(count);
  if (text == null) return null;
  return (
    <span className="nav-count">
      <span aria-hidden="true">{text}</span>
      <span className="visually-hidden">{t().common.navCount(label, count ?? 0)}</span>
    </span>
  );
}

/** 상태 점. 색만으로 뜻을 전하지 않도록 늘 글자와 함께 쓴다. */
export function StatusDot({ tone }: { tone: Tone }) {
  return <span className={`status-dot tone-${tone}`} aria-hidden="true" />;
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
  return <UiIconButton size="sm" icon={<Icon name={icon} />} label={label} onClick={onClick} className={className} />;
}

/** `hideLabel`: 설정 줄 안에서는 줄의 라벨이 이름이라 같은 말을 되풀이하지 않는다. */
export function Switch({
  checked,
  onChange,
  label,
  hideLabel,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
  hideLabel?: boolean;
}) {
  return hideLabel ? (
    <UiSwitch aria-label={label} isSelected={checked} onChange={onChange} />
  ) : (
    <UiSwitch isSelected={checked} onChange={onChange}>
      {label}
    </UiSwitch>
  );
}

/** `at` 이 바뀔 때마다 잠깐 참이다. */
function useShown(at: number | null): boolean {
  const [shown, setShown] = useState(false);
  useEffect(() => {
    if (at == null) return;
    setShown(true);
    const timer = window.setTimeout(() => setShown(false), SAVED_CHECK_MS);
    return () => window.clearTimeout(timer);
  }, [at]);
  return shown;
}

/**
 * 저장 체크 표시를 띄우는 값. `mark()` 를 부를 때마다 새 값이 되고 `SavedCheck` 가 1.5초 보인다. 저장하지 않았으면(값이
 * 같거나 오류) 부르지 않는다.
 */
export function useSavedCheck(): [number | null, () => void] {
  const [at, setAt] = useState<number | null>(null);
  return [at, () => setAt((n) => (n ?? 0) + 1)];
}

/** 설정 줄 밖(사전의 더하는 칸, 프로필 머리)의 「저장됨」. */
export function SavedCheck({ at }: { at: number | null }) {
  const shown = useShown(at);
  return (
    <span className="kit-saved" role="status">
      {shown && t().common.savedCheck}
    </span>
  );
}

export function Tabs<T extends string>({
  tabs,
  current,
  onChange,
  label,
  children,
}: {
  tabs: { id: T; label: string }[];
  current: T;
  onChange: (id: T) => void;
  label: string;
  children: ReactNode;
}) {
  return (
    <UiTabs selectedKey={current} onSelectionChange={(key) => onChange(key as T)}>
      <TabList aria-label={label}>
        {tabs.map((tab) => (
          <Tab key={tab.id} id={tab.id}>
            {tab.label}
          </Tab>
        ))}
      </TabList>
      {children}
    </UiTabs>
  );
}

export function TabPanel({ id, children }: { id: string; children: ReactNode }) {
  return <UiTabPanel id={id}>{children}</UiTabPanel>;
}

/** 막힌 칸(`disabled` 는 이유)은 포커스를 받고, 이유를 툴팁과 설명으로 읽는다. */
export function Split<T extends string>({
  options,
  value,
  onChange,
  label,
  size,
}: {
  options: { value: T; label: string; disabled?: string }[];
  value: T;
  onChange: (value: T) => void;
  label: string;
  size?: "sm" | "md";
}) {
  return (
    <SegmentedControl aria-label={label} size={size} value={value} onChange={(next) => next !== value && onChange(next as T)}>
      {options.map((option) => {
        const segment = (
          <Segment key={option.value} value={option.value} isDisabled={!!option.disabled} disabledMode="aria">
            {option.label}
          </Segment>
        );
        return option.disabled ? (
          <Tooltip key={option.value} content={option.disabled}>
            {segment}
          </Tooltip>
        ) : (
          segment
        );
      })}
    </SegmentedControl>
  );
}

/** 결과 한 줄(저장·연결·해제 등). 오류는 바로 읽히게 `alert`, 나머지는 `status`. */
export type Notice = { tone: "ok" | "warn" | "error"; text: string };

export function NoticeLine({ notice }: { notice: Notice | null }) {
  if (!notice) return null;
  return (
    <Callout tone={notice.tone} live>
      {notice.text}
    </Callout>
  );
}

/** 화면 안의 안내. `details` 는 진단 줄이다. `live` 를 주면 새로 뜰 때 읽는다(오류는 바로). */
export function Callout({
  tone,
  live,
  action,
  details,
  children,
}: {
  tone: Tone;
  live?: boolean;
  action?: ReactNode;
  details?: readonly string[];
  children?: ReactNode;
}) {
  return (
    <Alert color={COLOR[tone]} live={live ? (tone === "error" ? "assertive" : "polite") : undefined} action={action}>
      {children}
      {details && details.length > 0 && (
        <CodeBlock variant="plain" className="kit-diagnostics">
          {details.join("\n")}
        </CodeBlock>
      )}
    </Alert>
  );
}

/** 상태를 색과 글로 알리는 한 줄. */
export function ToneText({ tone, live, children }: { tone: Tone; live?: boolean; children: ReactNode }) {
  return (
    <Text
      as="p"
      size="sm"
      color={tone === "info" ? "muted" : COLOR[tone]}
      role={live ? (tone === "error" ? "alert" : "status") : undefined}
    >
      {children}
    </Text>
  );
}

/** 흐린 설명 한 줄. */
export function Hint({ id, children }: { id?: string; children: ReactNode }) {
  return (
    <p className="kit-hint" id={id}>
      {children}
    </p>
  );
}

/** 켜고 끄는 칸과 그 아래 설명. 설명은 `aria-describedby` 로 이어진다. */
export function Check({
  checked,
  onChange,
  disabled,
  hint,
  children,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
  hint?: ReactNode;
  children: ReactNode;
}) {
  const id = useId();
  return (
    <div className="kit-check">
      <Checkbox isSelected={checked} isDisabled={disabled} onChange={onChange} aria-describedby={hint ? id : undefined}>
        {children}
      </Checkbox>
      {hint && <Hint id={id}>{hint}</Hint>}
    </div>
  );
}

/** 보이는 이름이 있는 입력칸. */
export function LabeledInput({ label, hint, ...rest }: { label: string; hint?: ReactNode } & TextInputProps) {
  return (
    <Field label={label} description={hint} className="kit-field">
      <TextInput spellCheck={false} {...rest} />
    </Field>
  );
}

/** 문장 안의 백틱으로 감싼 명령을 고정폭으로 보인다. */
export function Codes({ text }: { text: string }) {
  return text.split("`").map((part, i) => (i % 2 ? <Code key={i} size="sm">{part}</Code> : part));
}

/** 설정 줄 아래에 붙는 것(진행, 안내). 줄의 안쪽 여백에 맞춘다. 안이 비면 자리도 없다. */
export function Below({ children }: { children: ReactNode }) {
  return <div className="kit-below">{children}</div>;
}

/** 기본 방식을 따르지 않는 프로필의 안내와 목록(음성 인식, 정리). */
export function OwnMethodProfiles({
  label,
  lines,
  children,
}: {
  label: string;
  lines: { id: string; text: string }[];
  children: ReactNode;
}) {
  return (
    <div className="kit-top">
      <Hint>{children}</Hint>
      <ul className="kit-hint kit-bullets" aria-label={label}>
        {lines.map((line) => (
          <li key={line.id}>{line.text}</li>
        ))}
      </ul>
    </div>
  );
}

/** 버튼 줄. */
export function Actions({ children }: { children: ReactNode }) {
  return <div className="kit-form kit-actions">{children}</div>;
}

/** 진행률. `percent` 가 없으면 얼마나 남았는지 모르는 진행이다. */
export function ProgressBar({ percent, label }: { percent: number | null; label: string }) {
  return <Progress aria-label={label} value={percent ?? undefined} isIndeterminate={percent == null} />;
}

/** 확인 문장을 창의 제목(묻는 말까지)과 설명(나머지)으로 나눈다. */
export function askParts(message: string): { title: string; description?: string } {
  const at = message.indexOf("?");
  if (at < 0) return { title: message };
  return { title: message.slice(0, at + 1), description: message.slice(at + 1).trim() || undefined };
}

/** 누르면 확인 창을 여는 버튼. 처음 포커스는 취소다. */
export function ConfirmButton({
  label,
  message,
  confirm,
  disabled = false,
  size,
  onConfirm,
}: {
  label: string;
  message: string;
  confirm: string;
  disabled?: boolean;
  size?: "sm" | "md";
  onConfirm: () => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button size={size} color="danger" disabled={disabled} aria-haspopup="dialog" onClick={() => setOpen(true)}>
        {label}
      </Button>
      <Ask isOpen={open} message={message} confirm={confirm} onConfirm={onConfirm} onClose={() => setOpen(false)} />
    </>
  );
}

export function Ask({
  isOpen,
  message,
  confirm,
  busy,
  waiting,
  returnFocus,
  onConfirm,
  onClose,
  children,
}: {
  isOpen: boolean;
  message: string;
  confirm: string;
  busy?: boolean;
  waiting?: boolean;
  returnFocus?: RefObject<HTMLElement | null>;
  onConfirm: () => void;
  onClose: () => void;
  children?: ReactNode;
}) {
  return (
    <ConfirmDialog
      isOpen={isOpen}
      onOpenChange={(open) => !open && onClose()}
      {...askParts(message)}
      tone="danger"
      confirmLabel={confirm}
      cancelLabel={t().common.cancel}
      isPending={busy}
      isConfirmDisabled={waiting}
      onConfirm={onConfirm}
      fallbackFocusRef={returnFocus}
    >
      {children}
    </ConfirmDialog>
  );
}

export function Loading({ label = t().common.loading }: { label?: string }) {
  return (
    <div role="status">
      <Stack direction="row" align="center" gap="sm">
        <Spinner decorative size="sm" />
        <Text color="muted">{label}</Text>
      </Stack>
    </div>
  );
}

export function ErrorState({ message, onRetry }: { message: string; onRetry?: () => void }) {
  return (
    <Alert
      color="danger"
      live="assertive"
      action={
        onRetry && (
          <Button size="sm" color="neutral" onClick={onRetry}>
            {t().common.retry}
          </Button>
        )
      }
    >
      <span className="error-text">{message}</span>
    </Alert>
  );
}

export function Empty({ title, action, children }: { title: string; action?: ReactNode; children?: ReactNode }) {
  return (
    <EmptyState size="sm" title={title} action={action}>
      {children}
    </EmptyState>
  );
}

export function Badge({ tone, children }: { tone: Tone; children: ReactNode }) {
  return <UiBadge color={tone === "info" ? "default" : COLOR[tone]}>{children}</UiBadge>;
}

export function Header({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <header className="kit-header">
      <Heading level={1} size="md">
        {title}
      </Heading>
      {children && (
        <Text as="p" color="muted">
          {children}
        </Text>
      )}
    </header>
  );
}
