// 추론 서버 항목 하나: 목록의 줄과 그 아래의 폼. 편집은 곧바로 초안에 담긴다.
import { Alert, Badge, Button, Checkbox, Code, Field, IconButton, ListItem, NativeSelect, Stack, SystemIcon, TextInput } from "@develma/ui";
import { useRef, useState } from "react";
import { errorText, type Tone } from "./format";
import { type Key, t } from "./i18n/index.ts";
import { KeyInput } from "./KeyInput";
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
import { badgeColor, Hint } from "./Page";
import { testLine } from "./relayRequests";
import { problemsAt, testOf, type Tested } from "./relayState";
import type { ScreenProps } from "./Relay";
import type { RelayEntry, RelayView } from "./types";
import { upstreamText } from "./usageLogic";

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
function statusOf(saved: RelayEntry | undefined, item: Item): [Tone, Key] {
  if (!saved || !isUnchanged(saved, item)) return ["info", "relayScreen.notSaved"];
  if (saved.status === "up") return ["ok", "relayScreen.statusUp"];
  if (saved.status === "down") return ["error", "relayScreen.statusDown"];
  return ["info", saved.place.cloud ? "relayScreen.notChecked" : "relayScreen.checking"];
}

const KEY_EXCEPTIONS = new Set<Key>(["relayScreen.keyUnreadable", "relayScreen.keyNew"]);

export function UpstreamRow(props: RowProps) {
  const { state, open, onOpen, onEdit, onTest, role, item, index } = props;
  const view = state.view!;
  const draft = state.draft!;
  const saved = savedOf(view, role, item);
  const list = draft[role];
  const expanded = open === item.uid;
  const tested = testOf(state, item);
  // 저장한 ID 로 찾는다. 고치는 중인 ID 로는 아직 부른 적이 없다.
  const called = Array.isArray(props.usage)
    ? props.usage.find((row) => row.role === role && row.upstream === saved?.id)
    : undefined;
  const running = tested !== undefined && !tested.reply && !tested.failure;
  const issues = issuesOf(saved, item);
  const noTest = running || issues.includes("reenterKey");
  const [tone, status] = statusOf(saved, item);
  const key = keyLabel(view, role, saved, item);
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
    <ListItem
      id={`item-${item.uid}`}
      tabIndex={-1}
      title={
        <strong>
          {index + 1}. <bdi>{item.id}</bdi>
        </strong>
      }
      action={
        <>
          <IconButton
            size="sm"
            color="neutral"
            icon={<SystemIcon name="arrowUp" />}
            label={of(t("relayScreen.up"))}
            tooltip={t("relayScreen.up")}
            disabled={index === 0}
            disabledMode="aria"
            onClick={() => reorder(index - 1)}
          />
          <IconButton
            size="sm"
            color="neutral"
            icon={<SystemIcon name="arrowDown" />}
            label={of(t("relayScreen.down"))}
            tooltip={t("relayScreen.down")}
            disabled={index === list.length - 1}
            disabledMode="aria"
            onClick={() => reorder(index + 1)}
          />
          <Button
            size="sm"
            color="neutral"
            aria-label={of(t("relayScreen.test"))}
            disabled={noTest}
            disabledMode="aria"
            onClick={() => onTest(role, item)}
          >
            {t("relayScreen.test")}
          </Button>
          <Button
            size="sm"
            color="neutral"
            aria-label={of(t(expanded ? "relayScreen.fold" : "relayScreen.edit"))}
            aria-expanded={expanded}
            onClick={() => onOpen(expanded ? null : item.uid)}
          >
            {t(expanded ? "relayScreen.fold" : "relayScreen.edit")}
          </Button>
          <Button
            size="sm"
            color="danger"
            aria-label={of(t("relayScreen.remove"))}
            onClick={() => {
              // 지운 줄의 초점은 `body` 로 떨어진다.
              document.getElementById(`list-${role}`)?.focus();
              onEdit({ ...draft, [role]: list.filter((other) => other !== item) });
            }}
          >
            {t("relayScreen.remove")}
          </Button>
        </>
      }
      footer={
        <>
          <span className="visually-hidden" role="status">
            {moved}
          </span>
          <Stack gap="xs">
            {isCloud(item.settings) && <Hint>{t("relayScreen.fee")}</Hint>}
            {issues.map((issue) => (
              <Alert color="warn" key={issue}>
                {t(issueText(saved, item, issue))}
              </Alert>
            ))}
            {problemsAt(state, item).map((place) => (
              <Alert color="danger" key={place.line}>
                {errorText(state.failure!.code)}{" "}
                <Code size="sm" color="inherit">
                  {place.line}
                </Code>
              </Alert>
            ))}
            {/* 읽는 도구가 결과를 알도록 자리를 늘 둔다. */}
            <div role="status">{tested && <Result tested={tested} />}</div>
          </Stack>
          {expanded && (
            <UpstreamForm
              role={role}
              item={item}
              saved={saved}
              onChange={(next) => onEdit({ ...draft, [role]: list.map((other) => (other === item ? next : other)) })}
            />
          )}
        </>
      }
    >
      {[KIND_NAMES[kindOf(item.settings)] ?? kindOf(item.settings), hostOf(item.settings), model]
        .filter(Boolean)
        .join(" · ")}
      {called && <span className="used">{upstreamText(called)}</span>}
      <span className="badges">
        {tone !== "ok" && status !== "relayScreen.notChecked" && <Badge color={badgeColor[tone]}>{t(status)}</Badge>}
        {isCloud(item.settings) && <Badge color="warn">{t("relayScreen.cloud")}</Badge>}
        {/* 저장된 키와 키 없음은 정상이라 폼에서만 보인다. */}
        {KEY_EXCEPTIONS.has(key) && <Badge color={key === "relayScreen.keyUnreadable" ? "warn" : "default"}>{t(key)}</Badge>}
      </span>
    </ListItem>
  );
}

function Result({ tested }: { tested: Tested }) {
  const { reply, failure } = tested;
  if (failure) {
    return (
      <Alert color="danger">
        {errorText(failure.code)}{" "}
        {failure.places.map((place) => {
          // 자리만 있는 거절(`llm[0]`)은 번호를 떼면 남는 글이 없다.
          const line = testLine(place);
          return (
            line && (
              <Code key={place.line} size="sm" color="inherit">
                {line}
              </Code>
            )
          );
        })}
      </Alert>
    );
  }
  if (!reply) return <Hint>{t("relayScreen.testing")}</Hint>;
  return (
    <Alert color={reply.ok ? "success" : "danger"}>
      {t(`relayScreen.result.${reply.code}`, { ms: reply.elapsed_ms })}
    </Alert>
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
    <Field label={t(`relayScreen.field.${field}`)}>
      <TextInput
        type={type}
        value={value(field)}
        placeholder={placeholder}
        autoComplete="off"
        spellCheck={false}
        onChange={(e) => onChange(setField(item, field, e.target.value))}
      />
    </Field>
  );
  const choice = (field: "reasoning_effort" | "effort", values: string[]) => (
    <Field label={t("relayScreen.field.effort")}>
      <NativeSelect value={value(field)} onChange={(e) => onChange(setField(item, field, e.target.value))}>
        <option value="">{t("relayScreen.unset")}</option>
        {values.map((v) => (
          <option key={v} value={v}>
            {v}
          </option>
        ))}
      </NativeSelect>
    </Field>
  );

  return (
    <Stack gap="sm" id={`form-${item.uid}`} className="upstream-form">
      <Field label={t("relayScreen.field.id")} description={t("relayScreen.idHint")}>
        <TextInput
          value={item.id}
          autoComplete="off"
          spellCheck={false}
          onChange={(e) => onChange({ ...item, id: e.target.value })}
        />
      </Field>
      <Field label={t("relayScreen.field.type")} description={t("relayScreen.kindHint")}>
        <NativeSelect value={kind} onChange={(e) => onChange(setType(item, e.target.value, saved))}>
          {kinds.map((k) => (
            <option key={k} value={k}>
              {KIND_NAMES[k] ?? k}
            </option>
          ))}
        </NativeSelect>
      </Field>
      {text("base_url", DEFAULT_URL[kind], "url")}
      {isByName(settings) && <Hint>{t("relayScreen.byName")}</Hint>}
      {text("model", DEFAULT_MODEL[kind])}
      <Field label={t("relayScreen.field.timeout_ms")}>
        <TextInput
          inputMode="numeric"
          value={value("timeout_ms")}
          autoComplete="off"
          onChange={(e) => {
            const digits = e.target.value.replace(/\D/g, "");
            onChange(setField(item, "timeout_ms", digits ? Number(digits) : undefined));
          }}
        />
      </Field>

      <Field label={`${t("relayScreen.field.api_key")} · ${t("relayScreen.keyInput")}`}>
        {/* 주소가 바뀌면 새 빈 칸이 된다. */}
        <KeyInput
          ref={key}
          key={endpointOf(settings) ?? ""}
          onChange={(e) => onChange(typeKey(item, e.target.value))}
        />
      </Field>
      {saved?.key === "server" && <Hint>{t("relayScreen.keyServerNote")}</Hint>}
      {saved?.key === "saved" && !item.newKey && !reenter && <Hint>{t("relayScreen.keyHidden")}</Hint>}
      {item.newKey && (
        <Stack direction="row" align="center" gap="sm" wrap>
          <Hint>{t("relayScreen.keyTyped")}</Hint>
          <Button
            size="sm"
            color="neutral"
            onClick={() => {
              if (key.current) key.current.value = "";
              onChange(typeKey(item, ""));
            }}
          >
            {t("relayScreen.keyForget")}
          </Button>
        </Stack>
      )}
      {canKeepSaved(saved, item) && (
        <Stack direction="row">
          <Button
            size="sm"
            color="neutral"
            onClick={() => {
              // 누른 단추가 사라진다.
              key.current?.focus();
              onChange(keepSaved(item));
            }}
          >
            {t("relayScreen.keyKeep")}
          </Button>
        </Stack>
      )}
      {(savedKey || item.keyDiscarded) && !item.newKey && (
        <Checkbox isSelected={item.dropKey} onChange={(dropKey) => onChange({ ...item, dropKey })}>
          {t("relayScreen.keyDrop")}
        </Checkbox>
      )}

      {role === "stt" && (
        <Checkbox
          isSelected={settings.vocabulary === true}
          onChange={(on) => onChange(setField(item, "vocabulary", on ? true : undefined))}
        >
          {t("relayScreen.field.vocabulary")}
        </Checkbox>
      )}
      {role === "stt" && (isCloudKind(settings) || "language" in settings) && text("language")}
      {role === "llm" && kind === "openai_compatible" && choice("reasoning_effort", REASONING)}
      {role === "llm" && kind === "anthropic" && choice("effort", EFFORT)}

      {isCloud(settings) && (
        <Alert color="warn" icon={null}>
          <Checkbox isSelected={isConfirmed(item)} onChange={(on) => onChange(confirmCloud(item, on))}>
            {t("relayScreen.confirm")}
          </Checkbox>
        </Alert>
      )}
    </Stack>
  );
}
