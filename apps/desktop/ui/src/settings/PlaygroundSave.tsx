import { useEffect, useRef, useState } from "react";
import {
  commands,
  type FieldError,
  type PlaygroundSaveCheckPlan,
  type PlaygroundSaveCheckView,
  type PlaygroundStart,
} from "../bindings";
import { commandErrorText } from "../format";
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
  const startName = start.profiles.find((p) => p.id === start.profile_id)?.name ?? "프로필 없음";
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
      <h2 id="pg-save-title">지금 실험 값을 프로필로 저장</h2>
      <p className="hint pg-save-sub">
        시작 프로필 {startName} · {counterText(experimentCounts(changedFields(startExp, now)))}
      </p>
      {/* 네이티브 라디오: 화살표로 옮기며 고르고, 고른 것만 Tab 순서에 든다. 고르기는 저장이 아니라 화살표로 골라도 된다. */}
      <div className="pg-save-choice" role="radiogroup" aria-label="저장 방식">
        <label className={d.mode === "new" ? "checked" : undefined}>
          <input type="radio" name="pg-save-mode" className="visually-hidden" checked={d.mode === "new"} onChange={() => choose("new")} />
          <strong>새 프로필로 만들기</strong>
          <small>{start.profile_id ? `${startName} 프로필은 그대로 두고 복사본을 만들어요` : "프로필 없는 기본값에서 새로 만들어요"}</small>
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
          <strong>{canOverwrite(start.profile_id) ? `${startName}에 덮어쓰기` : "덮어쓰기"}</strong>
          <small>{canOverwrite(start.profile_id) ? `다음 받아쓰기부터 ${startName} 프로필이 바뀌어요` : "「프로필 없음」으로 시작해 덮어쓸 프로필이 없어요"}</small>
        </label>
      </div>

      {d.mode === "new" && (
        <div className="group pg-save-group">
          <label className="pg-save-item">
            <span>이름</span>
            <input type="text" value={d.name} onChange={(e) => setD({ ...d, name: e.target.value })} />
          </label>
          <div className="pg-save-item">
            <span>ID</span>
            <span className="hint">{d.name.trim() === "" ? "이름을 적으면 만들어요" : (d.id ?? "만드는 중…")}</span>
          </div>
          <div className="pg-save-item">
            <span>대상 앱 · 전용 단축키</span>
            <span className="hint">없음 · 프로필 화면에서 정해요</span>
          </div>
        </div>
      )}

      <h3 className="pg-save-sec">프로필에 들어가는 것</h3>
      <div className="group pg-save-group">
        {diff.length === 0 ? (
          <p className="pg-save-item hint">
            {d.mode === "new" ? `바꾼 프로필 칸이 없어요. ${startName} 값을 그대로 복사해요.` : "바꾼 프로필 칸이 없어요."}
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

      <h3 className="pg-save-sec">모든 프로필에 적용되는 것</h3>
      <div className="group pg-save-group">
        <label className="pg-save-item pg-save-check">
          <span>
            <b>
              공통 칸도 저장 <span className="pg-scope common">공통</span>
            </b>
            <small>
              {common.length === 0 ? "바꾼 공통 칸이 없어요" : common.join(" · ")}
              {common.length > 0 && ` · ${startName} 밖 프로필도 바뀌어요`}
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
          기기 칸(약한 조각 문턱)은 실험에만 쓰고 저장하지 않아요.
          {groups.unsaved.includes("context") && " 선택 텍스트 맥락도 이번 실행에만 써요."}
        </p>
      </div>

      <h3 className="pg-save-sec">저장 전 확인</h3>
      <div className="group pg-save-group">
        <label className="pg-save-item pg-save-check">
          <span>
            <b>최근 발화 20개로 다시 돌려 보기</b>
            <small>{d.check ? checkPlanText(plan, planError) : "확인하지 않고 저장해요"}</small>
          </span>
          <input type="checkbox" checked={d.check} onChange={(e) => setD({ ...d, check: e.target.checked })} />
        </label>
        {d.check && planError && (
          <div className="pg-save-item pg-save-result" role="alert">
            <span className="tone-text tone-error">확인할 발화를 읽지 못해 확인을 돌릴 수 없어요.</span>
            <button type="button" className="secondary" onClick={() => setPlanRetry((n) => n + 1)}>
              다시 시도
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
              <span className="hint">{running ? "돌리는 중…" : "확인을 돌려야 저장할 수 있어요"}</span>
            )}
            <button type="button" className="secondary" disabled={running || saving} onClick={() => runCheck(false)}>
              {running ? "돌리는 중…" : shown ? "다시 확인" : "확인 돌리기"}
            </button>
          </div>
        )}
        {askCalls && plan && (
          <div className="pg-save-item callout tone-warn" role="alert">
            이번에 LLM 을 {plan.estimate.llm_calls}회 불러요. 한 번에 확인 없이 부르는 {plan.estimate.limit}회를 넘어요.
            <button type="button" onClick={() => runCheck(true)}>
              그래도 돌리기
            </button>
          </div>
        )}
        {state === "stale" && (
          <p className="pg-save-item tone-text tone-warn" role="status">
            확인한 뒤 값이 바뀌었어요. 다시 확인해야 저장할 수 있어요.
          </p>
        )}
        {shown && state === "fresh" && warningText(shown) && (
          <p className="pg-save-item tone-text tone-warn">{warningText(shown)}. 결과를 보고 그래도 저장할 수 있어요.</p>
        )}
      </div>

      <p className="hint pg-save-foot">
        저장하면 변경 기록에 「플레이그라운드」로 남고, 가져오기·내보내기 화면의 기록에서 되돌릴 수 있어요.
      </p>
      {error && (
        <div className="callout tone-error" role="alert">
          {error.text}
          {error.fields.length > 0 && <pre>{error.fields.map((f) => `${f.part} ${f.path}: ${f.message}`).join("\n")}</pre>}
        </div>
      )}
      {nothing && (
        <p className="hint pg-save-foot" role="status">
          시작 프로필과 다른 프로필 칸이 없어 덮어쓸 것이 없어요. 프로필 칸을 바꾸거나, 바꾼 공통 칸을 함께 저장해 주세요.
        </p>
      )}
      <div className="actions dialog-actions">
        <button type="button" className="secondary" onClick={onClose}>
          취소
        </button>
        <button type="button" disabled={blocked} onClick={save}>
          {saving ? "저장하는 중…" : d.mode === "new" ? "새 프로필 만들기" : `${startName}에 덮어쓰기`}
        </button>
      </div>
    </dialog>
  );
}
