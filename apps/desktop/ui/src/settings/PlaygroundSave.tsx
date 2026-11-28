import { useEffect, useRef, useState } from "react";
import {
  commands,
  type FieldError,
  type PlaygroundSaveCheckPlan,
  type PlaygroundSaveCheckView,
  type PlaygroundStart,
} from "../bindings";
import { commandErrorText } from "../format";
import { fieldErrorMessage } from "./screen";
import { t } from "../i18n/index.ts";
import { profileName } from "../i18n/profileName.ts";
import { changedFields, counterText, type Experiment, experimentCounts } from "./playgroundLogic";
import {
  canOverwrite,
  checkChips,
  checkInput,
  checkKey,
  checkPlanText,
  checkState,
  commonLines,
  type Labels,
  nothingToOverwrite,
  openDialog,
  profileDiff,
  refusalText,
  type SaveDialog,
  saveBlocked,
  saveInput,
  savedGroups,
  warningText,
} from "./playgroundSaveLogic";

// 「프로필로 저장」 창(D-69, playground.md 「프로필로 저장」, 시안 「2. 프로필로 저장」). 판단은 `playgroundSaveLogic.ts`.
// 플레이그라운드에서 설정 DB 에 쓰는 것은 이 창의 저장 단추(`playgroundSave`)뿐이다. 저장 전 확인은 사람이 누를 때만 돈다
// (API 비용).

type Done = { key: string; view: PlaygroundSaveCheckView };

const sv = () => t().playground.save;

export function SaveDialogView({
  open,
  start,
  startExp,
  now,
  labels,
  onClose,
  onSaved,
}: {
  open: boolean;
  start: PlaygroundStart;
  startExp: Experiment;
  now: Experiment;
  labels: Labels;
  onClose: () => void;
  onSaved: (profileId: string, name: string, warnings: string[]) => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const [d, setD] = useState<SaveDialog>(() => openDialog(start));
  const [plan, setPlan] = useState<PlaygroundSaveCheckPlan | null>(null);
  const [planError, setPlanError] = useState<string | null>(null);
  const [planRetry, setPlanRetry] = useState(0);
  const [done, setDone] = useState<Done | null>(null);
  const [running, setRunning] = useState(false);
  const [askCalls, setAskCalls] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<{ text: string; fields: FieldError[] } | null>(null);
  const [idRefresh, setIdRefresh] = useState(0);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (open && !el.open) {
      setD(openDialog(start));
      setDone(null);
      setError(null);
      setAskCalls(false);
      el.showModal();
    } else if (!open && el.open) el.close();
    // 열 때만 처음 값으로 둔다.
  }, [open]);

  // 새 프로필의 `id`: 이름에서 프로필 화면 규칙으로 만든다(겹치면 번호). 저장할 때 그 `id` 가 그사이 생겼으면 거부된다.
  useEffect(() => {
    if (!open || d.mode !== "new") return;
    setD((x) => ({ ...x, id: null }));
    const name = d.name.trim();
    if (!name) return;
    let live = true;
    const timer = window.setTimeout(() => {
      void commands.profileIdForName(name).then((r) => live && r.status === "ok" && setD((x) => ({ ...x, id: r.data })));
    }, 200);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [open, d.mode, d.name, idRefresh]);

  const key = checkKey(now, d);
  // 확인할 발화 수와 호출 수: 값이 바뀔 때마다 다시 센다(부르지 않는다).
  // 읽지 못하면 그 까닭을 쥐고 「다시 시도」를 보인다.
  useEffect(() => {
    setPlan(null);
    setPlanError(null);
    if (!open || !d.check) return;
    let live = true;
    void commands.playgroundSaveCheckPlan(checkInput(now, d)).then((r) => {
      if (!live) return;
      if (r.status === "ok") setPlan(r.data);
      else setPlanError(commandErrorText(r.error));
    });
    return () => {
      live = false;
    };
  }, [open, key, d.check, planRetry]);

  const groups = savedGroups(startExp, now);
  const diff = profileDiff(startExp, now, labels);
  const common = commonLines(startExp, now);
  const startProfile = start.profiles.find((p) => p.id === start.profile_id);
  const startName = startProfile ? profileName(startProfile) : sv().noProfile;
  const state = checkState({ enabled: d.check, traces: plan?.traces ?? null, done, key, planFailed: planError != null });
  const nothing = nothingToOverwrite(startExp, now, d);
  const blocked = saveBlocked({
    check: state,
    busy: saving || running,
    mode: d.mode,
    profileId: start.profile_id,
    name: d.name,
    id: d.id,
    nothing,
  });
  const shown = done?.view ?? null;

  const runCheck = (confirmed: boolean) => {
    if (!plan || running) return;
    if (!confirmed && plan.estimate.needs_confirmation) {
      setAskCalls(true);
      return;
    }
    setAskCalls(false);
    setRunning(true);
    setError(null);
    const ranKey = key;
    void commands.playgroundSaveCheck(checkInput(now, d), confirmed).then((r) => {
      setRunning(false);
      if (r.status === "error") setError({ text: commandErrorText(r.error), fields: [] });
      else setDone({ key: ranKey, view: r.data });
    });
  };

  const save = () => {
    if (blocked) return;
    setSaving(true);
    setError(null);
    const name = d.mode === "new" ? d.name.trim() : startName;
    void commands.playgroundSave(saveInput(start, startExp, now, d)).then((r) => {
      setSaving(false);
      if (r.status === "error") {
        setError({ text: commandErrorText(r.error), fields: [] });
        return;
      }
      if (r.data.status === "saved") {
        onSaved(r.data.profile_id, name, r.data.warnings);
        return;
      }
      setError({ text: refusalText(r.data.reason, startName), fields: r.data.errors });
      if (r.data.reason === "id_taken") setIdRefresh((n) => n + 1);
    });
  };

  const choose = (mode: SaveDialog["mode"]) => setD((x) => ({ ...x, mode }));

  return (
    <dialog ref={ref} className="pg-save" aria-labelledby="pg-save-title" onClose={onClose}>
      <h2 id="pg-save-title">{sv().title}</h2>
      <p className="hint pg-save-sub">
        {sv().sub(startName, counterText(experimentCounts(changedFields(startExp, now))))}
      </p>
      {/* 네이티브 라디오: 화살표로 옮기며 고르고, 고른 것만 Tab 순서에 든다. 고르기는 저장이 아니라 화살표로 골라도 된다. */}
      <div className="pg-save-choice" role="radiogroup" aria-label={sv().mode}>
        <label className={d.mode === "new" ? "checked" : undefined}>
          <input type="radio" name="pg-save-mode" className="visually-hidden" checked={d.mode === "new"} onChange={() => choose("new")} />
          <strong>{sv().newTitle}</strong>
          <small>{start.profile_id ? sv().newFrom(startName) : sv().newFromNone}</small>
        </label>
        <label className={[d.mode === "overwrite" && "checked", !canOverwrite(start.profile_id) && "disabled"].filter(Boolean).join(" ") || undefined}>
          <input
            type="radio"
            name="pg-save-mode"
            className="visually-hidden"
            checked={d.mode === "overwrite"}
            disabled={!canOverwrite(start.profile_id)}
            onChange={() => choose("overwrite")}
          />
          <strong>{canOverwrite(start.profile_id) ? sv().overwriteTitle(startName) : sv().overwrite}</strong>
          <small>{canOverwrite(start.profile_id) ? sv().overwriteHint(startName) : sv().overwriteNone}</small>
        </label>
      </div>

      {d.mode === "new" && (
        <div className="group pg-save-group">
          <label className="pg-save-item">
            <span>{sv().name}</span>
            <input type="text" value={d.name} onChange={(e) => setD({ ...d, name: e.target.value })} />
          </label>
          <div className="pg-save-item">
            <span>ID</span>
            <span className="hint">{d.name.trim() === "" ? sv().idEmpty : (d.id ?? sv().idMaking)}</span>
          </div>
          <div className="pg-save-item">
            <span>{sv().targets}</span>
            <span className="hint">{sv().targetsHint}</span>
          </div>
        </div>
      )}

      <h3 className="pg-save-sec">{sv().profileSection}</h3>
      <div className="group pg-save-group">
        {diff.length === 0 ? (
          <p className="pg-save-item hint">
            {d.mode === "new" ? sv().noProfileChangeNew(startName) : sv().noProfileChange}
          </p>
        ) : (
          diff.map((line) => (
            <div key={line.key} className="pg-save-item pg-save-diff">
              <span className="pg-save-key">{line.label}</span>
              <span>
                <del className="preview-del">{line.before}</del> → <ins className="preview-ins">{line.after}</ins>
              </span>
            </div>
          ))
        )}
      </div>

      <h3 className="pg-save-sec">{sv().commonSection}</h3>
      <div className="group pg-save-group">
        <label className="pg-save-item pg-save-check">
          <span>
            <b>
              {sv().includeCommon} <span className="pg-scope common">{t().playground.scope.common}</span>
            </b>
            <small>
              {common.length === 0 ? sv().noCommonChange : common.join(" · ")}
              {common.length > 0 && sv().commonOutside(startName)}
            </small>
          </span>
          <input
            type="checkbox"
            checked={d.includeCommon}
            disabled={common.length === 0}
            onChange={(e) => setD({ ...d, includeCommon: e.target.checked })}
          />
        </label>
        <p className="pg-save-item hint">
          {sv().deviceUnsaved}
          {groups.unsaved.includes("context") && sv().contextUnsaved}
        </p>
      </div>

      <h3 className="pg-save-sec">{sv().checkSection}</h3>
      <div className="group pg-save-group">
        <label className="pg-save-item pg-save-check">
          <span>
            <b>{sv().checkTitle}</b>
            <small>{d.check ? checkPlanText(plan, planError) : sv().noCheck}</small>
          </span>
          <input type="checkbox" checked={d.check} onChange={(e) => setD({ ...d, check: e.target.checked })} />
        </label>
        {d.check && planError && (
          <div className="pg-save-item pg-save-result" role="alert">
            <span className="tone-text tone-error">{sv().planFailed}</span>
            <button type="button" className="secondary" onClick={() => setPlanRetry((n) => n + 1)}>
              {sv().retry}
            </button>
          </div>
        )}
        {d.check && plan && plan.traces > 0 && (
          <div className="pg-save-item pg-save-result">
            {shown ? (
              <div className={state === "stale" ? "pg-save-chips stale" : "pg-save-chips"}>
                {checkChips(shown).map((c) => (
                  <span key={c.text} className={`chip tone-${c.tone}`}>
                    {c.text}
                  </span>
                ))}
              </div>
            ) : (
              <span className="hint">{running ? t().playground.running : sv().mustCheck}</span>
            )}
            <button type="button" className="secondary" disabled={running || saving} onClick={() => runCheck(false)}>
              {running ? t().playground.running : shown ? sv().recheck : sv().runCheck}
            </button>
          </div>
        )}
        {askCalls && plan && (
          <div className="pg-save-item callout tone-warn" role="alert">
            {sv().manyCalls(plan.estimate.llm_calls, plan.estimate.limit)}
            <button type="button" onClick={() => runCheck(true)}>
              {t().playground.runAnyway}
            </button>
          </div>
        )}
        {state === "stale" && (
          <p className="pg-save-item tone-text tone-warn" role="status">
            {sv().staleCheck}
          </p>
        )}
        {shown && state === "fresh" && warningText(shown) && (
          <p className="pg-save-item tone-text tone-warn">{sv().warnedSave(warningText(shown) ?? "")}</p>
        )}
      </div>

      <p className="hint pg-save-foot">
        {sv().foot}
      </p>
      {error && (
        <div className="callout tone-error" role="alert">
          {error.text}
          {error.fields.length > 0 && <pre>{error.fields.map((f) => `${f.part} ${f.path}: ${fieldErrorMessage(f)}`).join("\n")}</pre>}
        </div>
      )}
      {nothing && (
        <p className="hint pg-save-foot" role="status">
          {sv().nothing}
        </p>
      )}
      <div className="actions dialog-actions">
        <button type="button" className="secondary" onClick={onClose}>
          {t().playground.cancel}
        </button>
        <button type="button" disabled={blocked} onClick={save}>
          {saving ? sv().saving : d.mode === "new" ? sv().createNew : sv().overwriteTitle(startName)}
        </button>
      </div>
    </dialog>
  );
}
