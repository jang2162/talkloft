import { Alert, Badge, Button, Card, CardBody, CardHeader, DescriptionItem, DescriptionList, Heading, Stack, Text } from "@develma/ui";
import { useCallback, useEffect, useState } from "react";
import { api, ApiError } from "./api";
import { errorText, relaySummary } from "./format";
import { lang, t } from "./i18n/index.ts";
import { alertColor, badgeColor, Loading, PageHead, Problems } from "./Page";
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
    <Stack>
      <PageHead title={t("nav.overview")}>
        {/* 네이티브 `disabled` 는 초점을 `body` 로 보낸다. */}
        <Button color="neutral" onClick={onRefresh} disabled={busy} disabledMode="aria">
          {t("overview.refresh")}
        </Button>
      </PageHead>
      {failed && (
        <Alert color="danger" live="assertive">
          {errorText(failed)}
        </Alert>
      )}
      {!data && busy && <Loading />}
      {data && relay && (
        <>
          <div className="cards">
            <Card>
              <CardHeader>
                <Heading level={2} size="title">
                  {t("overview.server")}
                </Heading>
              </CardHeader>
              <CardBody>
                <DescriptionList>
                  <DescriptionItem term={t("overview.version")}>{data.version}</DescriptionItem>
                  {(["sync", "relay"] as const).map((role) => (
                    <DescriptionItem key={role} term={t(`overview.${role}`)}>
                      <Badge color={badgeColor[data.roles[role] ? "ok" : "info"]}>
                        {t(data.roles[role] ? "overview.on" : "overview.off")}
                      </Badge>
                    </DescriptionItem>
                  ))}
                  <DescriptionItem term={t("overview.publicUrl")}>
                    {data.public_url || t("overview.noPublicUrl")}
                  </DescriptionItem>
                </DescriptionList>
              </CardBody>
            </Card>
            <Card>
              <CardHeader>
                <Heading level={2} size="title">
                  {t("overview.usage")}
                </Heading>
              </CardHeader>
              <CardBody>
                <DescriptionList>
                  <DescriptionItem term={t("overview.accounts")}>{number.format(data.accounts)}</DescriptionItem>
                  <DescriptionItem term={t("overview.devices")}>{number.format(data.devices)}</DescriptionItem>
                </DescriptionList>
              </CardBody>
            </Card>
          </div>
          <Card>
            <CardHeader>
              <Heading level={2} size="title">
                {t("overview.relay")}
              </Heading>
              <Badge color={badgeColor[relay.tone]}>{relay.label}</Badge>
            </CardHeader>
            <CardBody>
              <Stack gap="sm">
                <Text as="p">
                  {t("overview.upstreams", { configured: data.relay.configured, running: data.relay.running })}
                </Text>
                {relay.hint && <Text as="p">{relay.hint}</Text>}
                {relay.problems.length > 0 && (
                  <Alert color={alertColor[relay.tone]}>
                    <Problems lines={relay.problems} />
                  </Alert>
                )}
              </Stack>
            </CardBody>
          </Card>
        </>
      )}
    </Stack>
  );
}
