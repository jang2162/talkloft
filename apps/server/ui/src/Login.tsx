import { type FormEvent, useRef, useState } from "react";
import { api, ApiError, sendKey } from "./api";
import { errorText } from "./format";
import { t } from "./i18n/index.ts";

/** 관리자 키는 입력 칸에만 있고 상태로 옮기지 않는다. */
export function Login({ onLogin, lost = false }: { onLogin: () => void; lost?: boolean }) {
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!input.current || busy) return;
    setBusy(true);
    setFailed(null);
    try {
      if (await sendKey(api, input.current)) return onLogin();
    } catch (error) {
      setFailed((error as ApiError).code);
    }
    setBusy(false);
    input.current?.focus();
  };

  return (
    <form className="card login" onSubmit={submit}>
      <h1>{t("login.title")}</h1>
      {lost && (
        <p className="callout tone-warn" role="alert">
          {t("login.lost")}
        </p>
      )}
      <label className="field">
        {t("login.key")}
        <input ref={input} type="password" autoComplete="new-password" spellCheck={false} required autoFocus />
      </label>
      <p className="hint">{t("login.help")}</p>
      {failed && (
        <p className="callout tone-error" role="alert">
          {errorText(failed)}
        </p>
      )}
      <button type="submit" aria-disabled={busy}>
        {t("login.submit")}
      </button>
    </form>
  );
}
