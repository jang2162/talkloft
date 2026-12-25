import {
  Alert,
  Badge,
  Button,
  Card,
  CardBody,
  CardHeader,
  Code,
  DescriptionItem,
  DescriptionList,
  EmptyState,
  Heading,
  List,
  Stack,
  Text,
} from "@develma/ui";
import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import { oneAtATime } from "./accountsLogic";
import { api } from "./api";
import { ConfirmDialog, failureOf } from "./ConfirmDialog";
import { errorText, relaySummary } from "./format";
import { t } from "./i18n/index.ts";
import { alertColor, badgeColor, Hint, Loading, PageHead, pageTitle } from "./Page";
import {
  type Draft,
  isDirty,
  issuesOf,
  isUnchanged,
  issueText,
  type Item,
  newItem,
  type Role,
  ROLES,
  savedOf,
} from "./relayLogic";
import { placeName, restoreRelay, saveRelay, testUpstream } from "./relayRequests";
import { initial, locate, reduceRelay, type State } from "./relayState";
import type { RelayView, UpstreamUsage } from "./types";
import { upstreamText } from "./usageLogic";
import { UpstreamRow } from "./UpstreamForm";

/** 열 때, 「새로 고침」을 누를 때만 읽는다. 편집이 있으면 읽거나 되돌리기 전에 묻는다. */
export function Relay({ onDirty }: { onDirty: (dirty: boolean) => void }) {
  const [state, dispatch] = useReducer(reduceRelay, initial);
  const [open, setOpen] = useState<string | null>(null);
  const [goto, setGoto] = useState<string | null>(null);
  const [asking, setAsking] = useState<"reload" | "restore" | null>(null);
  const [once] = useState(oneAtATime);
  const [usage, setUsage] = useState<UpstreamUsage[] | "failed" | null>(null);
  const latest = useRef(0);
  const { view, draft, announced } = state;
  const dirty = view !== null && draft !== null && isDirty(view, draft);

  useEffect(() => {
    onDirty(dirty);
    return () => onDirty(false);
  }, [dirty, onDirty]);

  const load = useCallback(async () => {
    const turn = ++latest.current;
    dispatch({ type: "loading" });
    // 사용량을 읽지 못해도 설정은 고칠 수 있다.
    api
      .get<{ upstreams: UpstreamUsage[] }>("/api/relay/usage")
      .then((found) => turn === latest.current && setUsage(found.upstreams))
      .catch(() => turn === latest.current && setUsage("failed"));
    try {
      const next = await api.get<RelayView>("/api/relay");
      if (turn !== latest.current) return;
      // 새로 읽으면 거절 알림이 사라진다. 그 안의 「다시 읽기」에 있던 초점이 `body` 로 떨어지지 않게 먼저 옮긴다.
      if (document.getElementById("relay-result")?.contains(document.activeElement)) pageTitle.current?.focus();
      dispatch({ type: "loaded", view: next });
    } catch (error) {
      if (turn === latest.current) dispatch({ type: "loadFailed", code: failureOf(error).code });
    }
  }, []);

  useEffect(() => void load(), [load]);

  useEffect(() => {
    if (!goto) return;
    document.getElementById(`item-${goto}`)?.focus();
    // 초점은 항목의 제목 줄로 가서, 그 아래 열린 폼은 화면 밖에 남을 수 있다.
    document.getElementById(`form-${goto}`)?.scrollIntoView({ block: "nearest" });
    setGoto(null);
  }, [goto]);

  // 긴 화면 아래에서 누른 뒤에도 결과가 보인다. 창이 닫히며 돌려준 초점 뒤에 옮기고, 창만 닫은 것은 옮기지 않는다.
  useEffect(() => {
    if (announced) document.getElementById("relay-result")?.focus();
  }, [announced]);

  const save = () =>
    void once(async () => {
      if (!view || !draft) return;
      latest.current++;
      dispatch({ type: "saving" });
      dispatch(await saveRelay(api, view, draft));
    });

  const test = async (role: Role, item: Item) => {
    if (!view) return;
    dispatch({ type: "testing", item });
    dispatch(await testUpstream(api, view, role, item));
  };

  const restore = async () => {
    if (!view?.previous) return;
    const next = await restoreRelay(api, view);
    latest.current++;
    dispatch({ type: "saved", view: next, notice: "restored" });
    setAsking(null);
  };

  return (
    <>
      <RelayScreen
        state={state}
        usage={usage}
        open={open}
        onOpen={setOpen}
        onEdit={(next: Draft) => dispatch({ type: "edit", draft: next })}
        onTest={(role, item) => void test(role, item)}
        onSave={save}
        onRefresh={() => {
          if (state.loading || state.saving) return;
          if (dirty) setAsking("reload");
          else void load();
        }}
        onRestore={() => setAsking("restore")}
        onGoto={(uid) => {
          setOpen(uid);
          setGoto(uid);
        }}
      />
      {asking === "reload" && (
        <ConfirmDialog
          title={t("reload.title")}
          description={t("reload.body")}
          confirmLabel={t("reload.go")}
          danger
          onClose={() => setAsking(null)}
          onConfirm={async () => {
            setAsking(null);
            await load();
          }}
        />
      )}
      {asking === "restore" && view?.previous && (
        <ConfirmDialog
          title={t("relayScreen.restoreTitle")}
          description={t("relayScreen.restoreBody")}
          confirmLabel={t("relayScreen.restoreGo")}
          danger
          onClose={() => setAsking(null)}
          onConfirm={restore}
        >
          <DescriptionList size="sm">
            {ROLES.map((role) => (
              <DescriptionItem key={role} term={t(`relayScreen.${role}`)}>
                {view.previous![role].join(", ") || t("relayScreen.none")}
              </DescriptionItem>
            ))}
          </DescriptionList>
          {dirty && <Alert color="warn">{t("relayScreen.restoreLost")}</Alert>}
        </ConfirmDialog>
      )}
    </>
  );
}

export type ScreenProps = {
  state: State;
  /** 이번 달에 부른 것. 읽는 중이면 없다. */
  usage?: UpstreamUsage[] | "failed" | null;
  /** 폼이 열린 항목. */
  open: string | null;
  onOpen: (uid: string | null) => void;
  onEdit: (draft: Draft) => void;
  onTest: (role: Role, item: Item) => void;
  onSave: () => void;
  onRefresh: () => void;
  onRestore: () => void;
  onGoto: (uid: string) => void;
};

export function RelayScreen(props: ScreenProps) {
  const { state, onEdit, onSave, onRefresh, onRestore, onGoto } = props;
  const { view, draft, loading, loadFailed, saving, failure, notice } = state;
  const summary = view && relaySummary({ ...view, configured: 0, running: 0 });
  const dirty = view !== null && draft !== null && isDirty(view, draft);
  const pending =
    view && draft
      ? ROLES.flatMap((role) =>
          draft[role].flatMap((item, index) =>
            issuesOf(savedOf(view, role, item), item).map((issue) => ({ role, index, item, issue })),
          ),
        )
      : [];
  const checking =
    view !== null &&
    draft !== null &&
    ROLES.some((role) =>
      draft[role].some((item) => {
        const saved = savedOf(view, role, item);
        return saved?.status === "unchecked" && !saved.place.cloud && isUnchanged(saved, item);
      }),
    );
  const saveOff = !dirty || pending.length > 0 || saving || loading;
  const off = loadFailed === "relay_off";

  return (
    <Stack>
      <PageHead
        title={t("nav.relay")}
        badge={summary && summary.tone !== "ok" && <Badge color={badgeColor[summary.tone]}>{summary.label}</Badge>}
      >
        {!off && (
          <>
            <Button color="neutral" onClick={onRefresh} disabled={loading || saving} disabledMode="aria">
              {t("overview.refresh")}
            </Button>
            {view && (
              <Button
                color="neutral"
                disabled={!view.previous}
                aria-describedby={view.previous ? undefined : "no-previous"}
                onClick={onRestore}
              >
                {t("relayScreen.restore")}
              </Button>
            )}
            {view?.editable && (
              <Button onClick={onSave} loading={saving} disabled={saveOff} disabledMode="aria">
                {t("relayScreen.save")}
              </Button>
            )}
          </>
        )}
      </PageHead>
      {loadFailed && (
        <Alert color={off ? "info" : "danger"} live={off ? undefined : "assertive"}>
          {errorText(loadFailed)}
        </Alert>
      )}
      {!view && loading && <Loading />}
      {view && draft && !off && (
        <>
          {notice && (
            <Alert id="relay-result" tabIndex={-1} color="success" live="polite">
              {t(`relayScreen.${notice}`)}
            </Alert>
          )}
          {failure && (
            <Alert
              id="relay-result"
              tabIndex={-1}
              color="danger"
              live="assertive"
              action={
                (failure.code === "stale" || failure.code === "network") && (
                  <Button size="sm" color="neutral" onClick={onRefresh}>
                    {t("relayScreen.reload")}
                  </Button>
                )
              }
            >
              {failure.code === "network" ? t("relayScreen.saveUnknown") : errorText(failure.code)}
              {failure.places.length > 0 && (
                <ul className="problems">
                  {failure.places.map((place, i) => (
                    <li key={i}>
                      {place.role && <>{placeName(place)} </>}
                      <Code size="sm" color="inherit">
                        {place.line}
                      </Code>{" "}
                      {place.uid && draft[place.role!].some((item) => item.uid === place.uid) && (
                        <Button size="sm" color="neutral" onClick={() => onGoto(place.uid!)}>
                          {t("relayScreen.goto")}
                        </Button>
                      )}
                    </li>
                  ))}
                </ul>
              )}
            </Alert>
          )}
          {!view.editable && <Alert color="warn">{t("relayScreen.notEditable")}</Alert>}
          {!view.previous && <Hint id="no-previous">{t("relayScreen.noPrevious")}</Hint>}
          {(view.state === "invalid" || view.state === "missing_keys") && (
            <Alert color={alertColor[summary!.tone]}>
              {view.state === "missing_keys" && t("relay.hint.missing_keys")}
              <ul className="problems">
                {locate(view.problems, {
                  stt: view.stt.map((entry) => entry.id),
                  llm: view.llm.map((entry) => entry.id),
                }).map((place, i) => (
                  <li key={i}>
                    {place.role && <>{placeName(place)} </>}
                    <Code size="sm" color="inherit">
                      {place.line}
                    </Code>
                  </li>
                ))}
              </ul>
            </Alert>
          )}
          {dirty && <Alert color="info">{t("relayScreen.unsaved")}</Alert>}
          {pending.length > 0 && (
            <Alert color="warn">
              {t("relayScreen.blocked")}
              <ul className="problems">
                {pending.map(({ role, index, item, issue }) => (
                  <li key={`${item.uid}-${issue}`}>
                    {t("relayScreen.place", { role: t(`relayScreen.${role}`), n: index + 1, id: item.id })}:{" "}
                    {t(issueText(savedOf(view!, role, item), item, issue))}{" "}
                    <Button size="sm" color="neutral" onClick={() => onGoto(item.uid)}>
                      {t("relayScreen.goto")}
                    </Button>
                  </li>
                ))}
              </ul>
            </Alert>
          )}
          {props.usage === "failed" && <Hint>{t("usage.loadFailed")}</Hint>}
          {checking && <Hint>{t("relayScreen.checkingHint")}</Hint>}
          {view.editable && (
            // `inert`: 읽거나 저장하는 동안의 편집은 답이 덮는다.
            <Stack inert={loading || saving}>
              {ROLES.map((role) => (
                <Card key={role}>
                  <CardHeader>
                    <Heading level={2} size="title" id={`list-${role}`} tabIndex={-1}>
                      {t(`relayScreen.${role}`)}
                    </Heading>
                    <Text size="sm" color="muted" weight="regular">
                      {t("relayScreen.order")}
                    </Text>
                  </CardHeader>
                  <CardBody>
                    <Stack gap="sm">
                      {draft[role].length === 0 ? (
                        <EmptyState size="sm" title={t("relayScreen.empty")} />
                      ) : (
                        <List as="ol" wrap divider flush>
                          {draft[role].map((item, index) => (
                            <UpstreamRow key={item.uid} {...props} role={role} item={item} index={index} />
                          ))}
                        </List>
                      )}
                      <Gone usage={props.usage} role={role} ids={view[role].map((entry) => entry.id)} />
                      <Stack direction="row">
                        <Button
                          size="sm"
                          color="neutral"
                          aria-label={`${t("relayScreen.add")}: ${t(`relayScreen.${role}`)}`}
                          onClick={() => {
                            const item = newItem(role, draft);
                            onEdit({ ...draft, [role]: [...draft[role], item] });
                            onGoto(item.uid);
                          }}
                        >
                          {t("relayScreen.add")}
                        </Button>
                      </Stack>
                    </Stack>
                  </CardBody>
                </Card>
              ))}
            </Stack>
          )}
        </>
      )}
    </Stack>
  );
}

/** 이번 달에 불렀지만 지금 설정에 없는 추론 서버. 빼면 합계가 말없이 줄어든다. */
function Gone({ usage, role, ids }: { usage: ScreenProps["usage"]; role: Role; ids: string[] }) {
  const rows = Array.isArray(usage) ? usage.filter((row) => row.role === role && !ids.includes(row.upstream)) : [];
  if (rows.length === 0) return null;
  return (
    <div>
      <Hint>{t("usage.gone")}</Hint>
      {rows.map((row) => (
        <Hint key={row.upstream}>
          <bdi>{row.upstream}</bdi>: {upstreamText(row)}
        </Hint>
      ))}
    </div>
  );
}
