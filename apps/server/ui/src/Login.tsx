import { Alert, Button, Card, CardBody, CardHeader, Field, Heading, Stack } from "@develma/ui";
import { type FormEvent, useEffect, useRef, useState } from "react";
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

  // `autoFocus` 는 너무 이르다. 창에서 로그인이 끊기면 그때까지 화면이 `inert` 라 초점을 받지 못한다.
  // TODO(develma-ui): 창이 치워지며 그린 화면에서도 `autoFocus` 가 들으면 지운다. 0.12.0 에서도 듣지 않는다(그 README).
  useEffect(() => input.current?.focus(), []);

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
              <KeyInput ref={input} required />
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
