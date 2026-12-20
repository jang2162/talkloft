import { useCallback, useEffect, useState } from "react";
import { api, ApiError } from "./api";
import { errorText, relaySummary } from "./format";
import { lang, t } from "./i18n/index.ts";
import type { Overview as Data } from "./types";

/** 열 때와 「새로 고침」을 누를 때만 읽는다(되풀이해 읽으면 로그인이 끝나지 않는다). */
export function Overview() {
  const [data, setData] = useState<Data | null>(null);
  const [busy, setBusy] = useState(true);
  const [failed, setFailed] = useState<string | null>(null);

  const load = useCallback(() => {
    setBusy(true);
    api
      .get<Data>("/api/overview")
      .then(
        (next) => {
          setData(next);
          setFailed(null);
        },
        (error: ApiError) => setFailed(error.code),
      )
      .finally(() => setBusy(false));
  }, []);

  useEffect(load, [load]);

  return <OverviewView data={data} busy={busy} failed={failed} onRefresh={() => !busy && load()} />;
}

type Props = { data: Data | null; busy: boolean; failed: string | null; onRefresh: () => void };

export function OverviewView({ data, busy, failed, onRefresh }: Props) {
  const number = new Intl.NumberFormat(lang());
  const relay = data && relaySummary(data.relay);

  return (
    <>
      <div className="page-head">
        <h1 tabIndex={-1}>{t("nav.overview")}</h1>
        {/* `disabled` 는 초점을 `body` 로 보낸다. */}
        <button type="button" className="secondary" onClick={onRefresh} aria-disabled={busy}>
          {t("overview.refresh")}
        </button>
      </div>
      {failed && (
        <p className="callout tone-error" role="alert">
          {errorText(failed)}
        </p>
      )}
      {!data && busy && <p className="hint">{t("app.loading")}</p>}
      {data && relay && (
        <div className="cards">
          <section className="card">
            <h2>{t("overview.server")}</h2>
            <dl>
              <dt>{t("overview.version")}</dt>
              <dd>{data.version}</dd>
              {(["sync", "relay"] as const).map((role) => (
                <div className="pair" key={role}>
                  <dt>{t(`overview.${role}`)}</dt>
                  <dd>
                    <span className={`badge tone-${data.roles[role] ? "ok" : "info"}`}>
                      {t(data.roles[role] ? "overview.on" : "overview.off")}
                    </span>
                  </dd>
                </div>
              ))}
              <dt>{t("overview.publicUrl")}</dt>
              <dd>{data.public_url || t("overview.noPublicUrl")}</dd>
            </dl>
          </section>
          <section className="card">
            <h2>{t("overview.usage")}</h2>
            <dl>
              <dt>{t("overview.accounts")}</dt>
              <dd>{number.format(data.accounts)}</dd>
              <dt>{t("overview.devices")}</dt>
              <dd>{number.format(data.devices)}</dd>
            </dl>
          </section>
          <section className="card wide">
            <h2>
              {t("overview.relay")} <span className={`badge tone-${relay.tone}`}>{relay.label}</span>
            </h2>
            <p>{t("overview.upstreams", { configured: data.relay.configured, running: data.relay.running })}</p>
            {relay.hint && <p>{relay.hint}</p>}
            {relay.problems.length > 0 && (
              <ul className={`callout tone-${relay.tone}`}>
                {relay.problems.map((line, i) => (
                  <li key={i}>
                    <code>{line}</code>
                  </li>
                ))}
              </ul>
            )}
          </section>
        </div>
      )}
    </>
  );
}
