import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import { oneAtATime } from "./accountsLogic";
import { api } from "./api";
import { ConfirmDialog, failureOf } from "./ConfirmDialog";
import { errorText, relaySummary } from "./format";
import { t } from "./i18n/index.ts";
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
import type { RelayView } from "./types";
import { UpstreamRow } from "./UpstreamForm";

/** 열 때, 「새로 고침」을 누를 때만 읽는다. 편집이 있으면 읽거나 되돌리기 전에 묻는다. */
export function Relay({ onDirty }: { onDirty: (dirty: boolean) => void }) {
  const [state, dispatch] = useReducer(reduceRelay, initial);
  const [open, setOpen] = useState<string | null>(null);
  const [goto, setGoto] = useState<string | null>(null);
  const [asking, setAsking] = useState<"reload" | "restore" | null>(null);
  const [once] = useState(oneAtATime);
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
    try {
      const next = await api.get<RelayView>("/api/relay");
      if (turn === latest.current) dispatch({ type: "loaded", view: next });
    } catch (error) {
      if (turn === latest.current) dispatch({ type: "loadFailed", code: failureOf(error).code });
    }
  }, []);

  useEffect(() => void load(), [load]);

  useEffect(() => {
    if (!goto) return;
    const row = document.getElementById(`item-${goto}`);
    row?.focus();
    row?.scrollIntoView({ block: "nearest" });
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
          confirmLabel={t("reload.go")}
          danger
          onClose={() => setAsking(null)}
          onConfirm={async () => {
            setAsking(null);
            await load();
          }}
        >
          <p>{t("reload.body")}</p>
        </ConfirmDialog>
      )}
      {asking === "restore" && view?.previous && (
        <ConfirmDialog
          title={t("relayScreen.restoreTitle")}
          confirmLabel={t("relayScreen.restoreGo")}
          danger
          onClose={() => setAsking(null)}
          onConfirm={restore}
        >
          <p>{t("relayScreen.restoreBody")}</p>
          <dl>
            {ROLES.map((role) => (
              <div className="pair" key={role}>
                <dt>{t(`relayScreen.${role}`)}</dt>
                <dd>{view.previous![role].join(", ") || t("relayScreen.none")}</dd>
              </div>
            ))}
          </dl>
          {dirty && <p className="callout tone-warn">{t("relayScreen.restoreLost")}</p>}
        </ConfirmDialog>
      )}
    </>
  );
}

export type ScreenProps = {
  state: State;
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
    <>
      <div className="page-head">
        <h1 tabIndex={-1}>
          {t("nav.relay")} {summary && <span className={`badge tone-${summary.tone}`}>{summary.label}</span>}
        </h1>
        {!off && (
          <div className="actions">
            <button type="button" className="secondary" onClick={onRefresh} aria-disabled={loading || saving}>
              {t("overview.refresh")}
            </button>
            {view && (
              <button
                type="button"
                className="secondary"
                disabled={!view.previous}
                aria-describedby={view.previous ? undefined : "no-previous"}
                onClick={(e) => {
                  e.currentTarget.focus();
                  onRestore();
                }}
              >
                {t("relayScreen.restore")}
              </button>
            )}
            {view?.editable && (
              <button type="button" onClick={() => !saveOff && onSave()} aria-disabled={saveOff}>
                {t("relayScreen.save")}
              </button>
            )}
          </div>
        )}
      </div>
      {loadFailed && (
        <p className={`callout tone-${off ? "info" : "error"}`} role={off ? undefined : "alert"}>
          {errorText(loadFailed)}
        </p>
      )}
      {!view && loading && <p className="hint">{t("app.loading")}</p>}
      {view && draft && !off && (
        <>
          {notice && (
            <p id="relay-result" tabIndex={-1} className="callout tone-ok" role="status">
              {t(`relayScreen.${notice}`)}
            </p>
          )}
          {failure && (
            <div id="relay-result" tabIndex={-1} className="callout tone-error" role="alert">
              <p>{failure.code === "network" ? t("relayScreen.saveUnknown") : errorText(failure.code)}</p>
              {(failure.code === "stale" || failure.code === "network") && (
                <button type="button" className="secondary" onClick={onRefresh}>
                  {t("relayScreen.reload")}
                </button>
              )}
              {failure.places.length > 0 && (
                <ul>
                  {failure.places.map((place, i) => (
                    <li key={i}>
                      {place.role && <>{placeName(place)} </>}
                      <code>{place.line}</code>{" "}
                      {place.uid && draft[place.role!].some((item) => item.uid === place.uid) && (
                        <button type="button" className="secondary" onClick={() => onGoto(place.uid!)}>
                          {t("relayScreen.goto")}
                        </button>
                      )}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}
          {!view.editable && <p className="callout tone-warn">{t("relayScreen.notEditable")}</p>}
          {!view.previous && (
            <p className="hint" id="no-previous">
              {t("relayScreen.noPrevious")}
            </p>
          )}
          {(view.state === "invalid" || view.state === "missing_keys") && (
            <div className={`callout tone-${summary!.tone}`}>
              {view.state === "missing_keys" && <p>{t("relay.hint.missing_keys")}</p>}
              <ul>
                {locate(view.problems, {
                  stt: view.stt.map((entry) => entry.id),
                  llm: view.llm.map((entry) => entry.id),
                }).map((place, i) => (
                  <li key={i}>
                    {place.role && <>{placeName(place)} </>}
                    <code>{place.line}</code>
                  </li>
                ))}
              </ul>
            </div>
          )}
          {dirty && <p className="callout tone-info">{t("relayScreen.unsaved")}</p>}
          {pending.length > 0 && (
            <div className="callout tone-warn">
              <p>{t("relayScreen.blocked")}</p>
              <ul>
                {pending.map(({ role, index, item, issue }) => (
                  <li key={`${item.uid}-${issue}`}>
                    {t("relayScreen.place", { role: t(`relayScreen.${role}`), n: index + 1, id: item.id })}:{" "}
                    {t(issueText(savedOf(view!, role, item), item, issue))}{" "}
                    <button type="button" className="secondary" onClick={() => onGoto(item.uid)}>
                      {t("relayScreen.goto")}
                    </button>
                  </li>
                ))}
              </ul>
            </div>
          )}
          {checking && <p className="hint">{t("relayScreen.checkingHint")}</p>}
          {view.editable && (
            // `inert`: 읽거나 저장하는 동안의 편집은 답이 덮는다.
            <div className="stack" inert={loading || saving}>
              {ROLES.map((role) => (
                <section className="card" key={role}>
                  <h2 tabIndex={-1}>{t(`relayScreen.${role}`)}</h2>
                  <p className="hint">{t("relayScreen.order")}</p>
                  {draft[role].length === 0 ? (
                    <p className="hint">{t("relayScreen.empty")}</p>
                  ) : (
                    <ol className="rows">
                      {draft[role].map((item, index) => (
                        <UpstreamRow key={item.uid} {...props} role={role} item={item} index={index} />
                      ))}
                    </ol>
                  )}
                  <div className="actions">
                    <button
                      type="button"
                      className="secondary"
                      aria-label={`${t("relayScreen.add")}: ${t(`relayScreen.${role}`)}`}
                      onClick={() => {
                        const item = newItem(role, draft);
                        onEdit({ ...draft, [role]: [...draft[role], item] });
                        onGoto(item.uid);
                      }}
                    >
                      {t("relayScreen.add")}
                    </button>
                  </div>
                </section>
              ))}
            </div>
          )}
        </>
      )}
    </>
  );
}
