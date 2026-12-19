// 추론 서버 항목 하나: 목록의 줄과 그 아래의 폼. 편집은 곧바로 초안에 담긴다.
import { useRef, useState } from "react";
import { errorText } from "./format";
import { type Key, t } from "./i18n/index.ts";
import {
  canKeepSaved,
  confirmCloud,
  DEFAULT_URL,
  endpointOf,
  hostOf,
  isByName,
  isCloud,
  isCloudKind,
  isConfirmed,
  issuesOf,
  isUnchanged,
  isUnreadable,
  issueText,
  type Item,
  keepSaved,
  keyMustBeReentered,
  kindOf,
  KINDS,
  move,
  type Role,
  savedOf,
  setField,
  setType,
  typeKey,
} from "./relayLogic";
import { testLine } from "./relayRequests";
import { problemsAt, testOf, type Tested } from "./relayState";
import type { ScreenProps } from "./Relay";
import type { RelayEntry, RelayView } from "./types";

const KIND_NAMES: Record<string, string> = {
  openai_compatible: "OpenAI compatible",
  deepgram: "Deepgram",
  elevenlabs: "ElevenLabs",
  anthropic: "Anthropic",
};

const DEFAULT_MODEL: Record<string, string> = { deepgram: "nova-3", elevenlabs: "scribe_v2" };

const REASONING = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];
const EFFORT = ["low", "medium", "high", "xhigh", "max"];

type RowProps = ScreenProps & { role: Role; item: Item; index: number };

function keyLabel(view: RelayView, role: Role, saved: RelayEntry | undefined, item: Item): Key {
  if (item.newKey.trim()) return "relayScreen.keyNew";
  if (isUnreadable(view, role, item)) return "relayScreen.keyUnreadable";
  const kept = saved && saved.key !== "none" && !item.dropKey && !keyMustBeReentered(saved, item.settings);
  if (!kept) return "relayScreen.keyNone";
  return saved.key === "server" ? "relayScreen.keyServer" : "relayScreen.keySaved";
}

/** 저장한 그대로일 때만 상태를 보인다. 클라우드는 서버가 확인하지 않는다. */
function statusOf(saved: RelayEntry | undefined, item: Item): [string, Key] {
  if (!saved || !isUnchanged(saved, item)) return ["info", "relayScreen.notSaved"];
  if (saved.status === "up") return ["ok", "relayScreen.statusUp"];
  if (saved.status === "down") return ["error", "relayScreen.statusDown"];
  return ["info", saved.place.cloud ? "relayScreen.notChecked" : "relayScreen.checking"];
}

export function UpstreamRow(props: RowProps) {
  const { state, open, onOpen, onEdit, onTest, role, item, index } = props;
  const view = state.view!;
  const draft = state.draft!;
  const saved = savedOf(view, role, item);
  const list = draft[role];
  const expanded = open === item.uid;
  const tested = testOf(state, item);
  const running = tested !== undefined && !tested.reply && !tested.failure;
  const issues = issuesOf(saved, item);
  const noTest = running || issues.includes("reenterKey");
  const [tone, status] = statusOf(saved, item);
  const of = (label: string) => `${label}: ${item.id}`;
  // 줄은 `uid` 로 남으므로 여기 적은 말이 옮긴 뒤에 읽힌다.
  const [moved, setMoved] = useState("");
  const reorder = (to: number) => {
    const next = move(list, index, to);
    if (next === list) return;
    setMoved(t("relayScreen.moved", { id: item.id, n: to + 1 }));
    onEdit({ ...draft, [role]: next });
  };
  const model = typeof item.settings.model === "string" ? item.settings.model : DEFAULT_MODEL[kindOf(item.settings)];

  return (
    <li id={`item-${item.uid}`} tabIndex={-1}>
      <div className="what">
        <strong>
          {index + 1}. <bdi>{item.id}</bdi>
        </strong>
        <span className="hint">
          {[KIND_NAMES[kindOf(item.settings)] ?? kindOf(item.settings), hostOf(item.settings), model]
            .filter(Boolean)
            .join(" · ")}
        </span>
        <span className="badges">
          <span className={`badge tone-${tone}`}>{t(status)}</span>
          {isCloud(item.settings) && <span className="badge tone-warn">{t("relayScreen.cloud")}</span>}
          <span className="badge tone-info">{t(keyLabel(view, role, saved, item))}</span>
        </span>
      </div>
      <div className="actions">
        <button
          type="button"
          className="secondary"
          aria-label={of(t("relayScreen.up"))}
          aria-disabled={index === 0}
          onClick={() => reorder(index - 1)}
        >
          ↑
        </button>
        <button
          type="button"
          className="secondary"
          aria-label={of(t("relayScreen.down"))}
          aria-disabled={index === list.length - 1}
          onClick={() => reorder(index + 1)}
        >
          ↓
        </button>
        <button
          type="button"
          className="secondary"
          aria-label={of(t("relayScreen.test"))}
          aria-disabled={noTest}
          onClick={() => !noTest && onTest(role, item)}
        >
          {t("relayScreen.test")}
        </button>
        <button
          type="button"
          className="secondary"
          aria-label={of(t(expanded ? "relayScreen.fold" : "relayScreen.edit"))}
          aria-expanded={expanded}
          onClick={() => onOpen(expanded ? null : item.uid)}
        >
          {t(expanded ? "relayScreen.fold" : "relayScreen.edit")}
        </button>
        <button
          type="button"
          className="secondary"
          aria-label={of(t("relayScreen.remove"))}
          onClick={(e) => {
            // 지운 줄의 초점은 `body` 로 떨어진다.
            e.currentTarget.closest("section")?.querySelector("h2")?.focus();
            onEdit({ ...draft, [role]: list.filter((other) => other !== item) });
          }}
        >
          {t("relayScreen.remove")}
        </button>
      </div>
      <span className="visually-hidden" role="status">
        {moved}
      </span>
      <div className="notes">
        {isCloud(item.settings) && <p className="hint">{t("relayScreen.fee")}</p>}
        {issues.map((issue) => (
          <p className="callout tone-warn" key={issue}>
            {t(issueText(saved, item, issue))}
          </p>
        ))}
        {problemsAt(state, item).map((place) => (
          <p className="callout tone-error" key={place.line}>
            {errorText(state.failure!.code)} <code>{place.line}</code>
          </p>
        ))}
        {/* 읽는 도구가 결과를 알도록 자리를 늘 둔다. */}
        <div role="status">{tested && <Result tested={tested} />}</div>
      </div>
      {expanded && <UpstreamForm role={role} item={item} saved={saved} onChange={(next) => onEdit({ ...draft, [role]: list.map((other) => (other === item ? next : other)) })} />}
    </li>
  );
}

function Result({ tested }: { tested: Tested }) {
  const { reply, failure } = tested;
  if (failure) {
    return (
      <p className="callout tone-error">
        {errorText(failure.code)}{" "}
        {failure.places.map((place) => {
          // 자리만 있는 거절(`llm[0]`)은 번호를 떼면 남는 글이 없다.
          const line = testLine(place);
          return line && <code key={place.line}>{line}</code>;
        })}
      </p>
    );
  }
  if (!reply) return <p className="hint">{t("relayScreen.testing")}</p>;
  return (
    <p className={`callout tone-${reply.ok ? "ok" : "error"}`}>
      {t(`relayScreen.result.${reply.code}`, { ms: reply.elapsed_ms })}
    </p>
  );
}

type FormProps = { role: Role; item: Item; saved: RelayEntry | undefined; onChange: (item: Item) => void };

export function UpstreamForm({ role, item, saved, onChange }: FormProps) {
  const key = useRef<HTMLInputElement>(null);
  const { settings } = item;
  const kind = kindOf(settings);
  const kinds = KINDS[role].includes(kind) ? KINDS[role] : [...KINDS[role], kind];
  const value = (field: string) => String(settings[field] ?? "");
  const savedKey = saved !== undefined && saved.key !== "none";
  const reenter = issuesOf(saved, item).includes("reenterKey");

  const text = (field: "base_url" | "model" | "language", placeholder?: string, type = "text") => (
    <label className="field">
      {t(`relayScreen.field.${field}`)}
      <input
        type={type}
        value={value(field)}
        placeholder={placeholder}
        autoComplete="off"
        spellCheck={false}
        onChange={(e) => onChange(setField(item, field, e.target.value))}
      />
    </label>
  );
  const choice = (field: "reasoning_effort" | "effort", values: string[]) => (
    <label className="field">
      {field}
      <select value={value(field)} onChange={(e) => onChange(setField(item, field, e.target.value))}>
        <option value="">{t("relayScreen.unset")}</option>
        {values.map((v) => (
          <option key={v} value={v}>
            {v}
          </option>
        ))}
      </select>
    </label>
  );

  return (
    <div className="upstream-form">
      <label className="field">
        {t("relayScreen.field.id")}
        <input
          type="text"
          value={item.id}
          autoComplete="off"
          spellCheck={false}
          onChange={(e) => onChange({ ...item, id: e.target.value })}
        />
        <span className="hint">{t("relayScreen.idHint")}</span>
      </label>
      <label className="field">
        {t("relayScreen.field.type")}
        <select value={kind} onChange={(e) => onChange(setType(item, e.target.value, saved))}>
          {kinds.map((k) => (
            <option key={k} value={k}>
              {KIND_NAMES[k] ?? k}
            </option>
          ))}
        </select>
        <span className="hint">{t("relayScreen.kindHint")}</span>
      </label>
      {text("base_url", DEFAULT_URL[kind], "url")}
      {isByName(settings) && <p className="hint">{t("relayScreen.byName")}</p>}
      {text("model", DEFAULT_MODEL[kind])}
      <label className="field">
        {t("relayScreen.field.timeout_ms")}
        <input
          type="text"
          inputMode="numeric"
          value={value("timeout_ms")}
          autoComplete="off"
          onChange={(e) => {
            const digits = e.target.value.replace(/\D/g, "");
            onChange(setField(item, "timeout_ms", digits ? Number(digits) : undefined));
          }}
        />
      </label>

      <label className="field">
        {t("relayScreen.field.api_key")} · {t("relayScreen.keyInput")}
        {/* 값을 묶지 않는다(묶으면 키가 DOM 의 `value` 속성에 남는다). 주소가 바뀌면 새 빈 칸이 된다. */}
        <input
          ref={key}
          key={endpointOf(settings) ?? ""}
          type="password"
          autoComplete="new-password"
          spellCheck={false}
          onChange={(e) => onChange(typeKey(item, e.target.value))}
        />
      </label>
      {saved?.key === "server" && <p className="hint">{t("relayScreen.keyServerNote")}</p>}
      {saved?.key === "saved" && !item.newKey && !reenter && <p className="hint">{t("relayScreen.keyHidden")}</p>}
      {item.newKey && (
        <p className="hint">
          {t("relayScreen.keyTyped")}{" "}
          <button
            type="button"
            className="secondary"
            onClick={() => {
              if (key.current) key.current.value = "";
              onChange(typeKey(item, ""));
            }}
          >
            {t("relayScreen.keyForget")}
          </button>
        </p>
      )}
      {canKeepSaved(saved, item) && (
        <p>
          <button
            type="button"
            className="secondary"
            onClick={() => {
              // 누른 단추가 사라진다.
              key.current?.focus();
              onChange(keepSaved(item));
            }}
          >
            {t("relayScreen.keyKeep")}
          </button>
        </p>
      )}
      {(savedKey || item.keyDiscarded) && !item.newKey && (
        <label className="check">
          <input type="checkbox" checked={item.dropKey} onChange={(e) => onChange({ ...item, dropKey: e.target.checked })} />
          {t("relayScreen.keyDrop")}
        </label>
      )}

      {role === "stt" && (
        <label className="check">
          <input
            type="checkbox"
            checked={settings.vocabulary === true}
            onChange={(e) => onChange(setField(item, "vocabulary", e.target.checked ? true : undefined))}
          />
          {t("relayScreen.field.vocabulary")}
        </label>
      )}
      {role === "stt" && (isCloudKind(settings) || "language" in settings) && text("language")}
      {role === "llm" && kind === "openai_compatible" && choice("reasoning_effort", REASONING)}
      {role === "llm" && kind === "anthropic" && choice("effort", EFFORT)}

      {isCloud(settings) && (
        <label className="check callout tone-warn">
          <input type="checkbox" checked={isConfirmed(item)} onChange={(e) => onChange(confirmCloud(item, e.target.checked))} />
          {t("relayScreen.confirm")}
        </label>
      )}
    </div>
  );
}
