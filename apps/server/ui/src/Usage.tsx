import { Alert, Badge, Field, Stack, Text, TextInput } from "@develma/ui";
import { useState } from "react";
import { api } from "./api";
import { FormDialog } from "./ConfirmDialog";
import { t } from "./i18n/index.ts";
import { Hint } from "./Page";
import type { Account } from "./types";
import {
  FIELDS,
  fieldNotes,
  inputOf,
  type LimitInput,
  limitsBody,
  overLines,
  resetText,
  usageFacts,
} from "./usageLogic";

/** 계정 카드의 사용량. 한도를 정하지 않은 계정은 한 줄뿐이다. */
export function AccountUsage({ account, resetsAt }: { account: Account; resetsAt: number }) {
  const facts = usageFacts(account);
  const over = overLines(account, resetsAt);
  return (
    <>
      {facts.length > 0 && (
        <ul className={Object.keys(account.limits).length > 0 ? "facts stacked" : "facts"}>
          {facts.map((fact) => (
            <li key={fact.key}>
              {fact.text}{" "}
              {fact.badge && <Badge color={fact.level === "over" ? "danger" : "warn"}>{fact.badge}</Badge>}
            </li>
          ))}
        </ul>
      )}
      {over.length > 0 && (
        <Alert color="warn">
          <Stack gap="xs">
            {over.map((line) => (
              <Text as="p" key={line} color="inherit">
                {line}
              </Text>
            ))}
          </Stack>
        </Alert>
      )}
    </>
  );
}

type LimitProps = { account: Account; resetsAt: number; onClose: () => void; onDone: () => Promise<void> };

export function LimitDialog({ account, resetsAt, onClose, onDone }: LimitProps) {
  const [input, setInput] = useState(() => inputOf(account.limits));
  return (
    <FormDialog
      size="lg"
      title={`${t("limits.title")} · ${account.name}`}
      confirmLabel={t("accounts.save")}
      onClose={onClose}
      onConfirm={async () => {
        await api.post(`/api/accounts/${encodeURIComponent(account.id)}/limits`, limitsBody(input));
        await onDone();
      }}
    >
      <LimitFields account={account} resetsAt={resetsAt} input={input} onChange={setInput} />
    </FormDialog>
  );
}

/** 창은 서버에서 그려지지 않아 시험은 이것을 본다. */
export function LimitFields(props: {
  account: Account;
  resetsAt: number;
  input: LimitInput;
  onChange: (next: LimitInput) => void;
}) {
  const { account, resetsAt, input, onChange } = props;
  const notes = fieldNotes(account, input, resetsAt);
  const warnings = notes.flatMap(({ kind, warning }) => (warning ? [{ kind, warning }] : []));
  return (
    <>
      <Hint>{t("limits.help", { when: resetText(resetsAt) })}</Hint>
      <div className="limits">
        {FIELDS.map(({ kind }, i) => (
          <Field key={kind} label={t(`limits.${kind}`)} description={kind === "requests_per_minute" ? t("limits.requestsHint") : notes[i].current}>
            <TextInput
              type="number"
              min={0}
              max={1_000_000_000}
              placeholder={t("limits.none")}
              value={input[kind]}
              onChange={(e) => onChange({ ...input, [kind]: e.target.value })}
              autoFocus={i === 0}
            />
          </Field>
        ))}
      </div>
      <div role="status">
        {warnings.length > 0 && (
          <Alert color="warn">
            <Stack gap="xs">
              {warnings.map(({ kind, warning }) => (
                <Text as="p" key={kind} color="inherit">
                  <strong>{t(`limits.short.${kind as "audio_ms"}`)}</strong> {warning}
                </Text>
              ))}
            </Stack>
          </Alert>
        )}
      </div>
      <Hint>{t("limits.oldApp")}</Hint>
    </>
  );
}
