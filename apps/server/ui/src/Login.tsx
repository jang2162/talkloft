import { Alert, Button, Card, CardBody, CardHeader, Field, Heading, Stack } from "@develma/ui";
import { type FormEvent, useRef, useState } from "react";
import { api, ApiError, sendKey } from "./api";
import { errorText } from "./format";
import { t } from "./i18n/index.ts";
import { KeyInput } from "./KeyInput";

/** 관리자 키는 입력 칸에만 있고 상태로 옮기지 않는다. */
export function Login({ onLogin, lost = false }: { onLogin: () => void; lost?: boolean }) {
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const wrongKey = failed === "bad_key";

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
    <form className="login" onSubmit={submit}>
      <Card>
        <CardHeader>
          <Heading level={1} size="md">
            {t("login.title")}
          </Heading>
        </CardHeader>
        <CardBody>
          <Stack>
            {lost && (
              <Alert color="warn" live="assertive">
                {t("login.lost")}
              </Alert>
            )}
            <Field
              label={t("login.key")}
              description={t("login.help")}
              isInvalid={wrongKey}
              errorMessage={wrongKey && <span role="alert">{errorText(failed)}</span>}
            >
              <KeyInput ref={input} required autoFocus />
            </Field>
            {failed && !wrongKey && (
              <Alert color="danger" live="assertive">
                {errorText(failed)}
              </Alert>
            )}
            <Button type="submit" loading={busy} disabledMode="aria">
              {t("login.submit")}
            </Button>
          </Stack>
        </CardBody>
      </Card>
    </form>
  );
}
