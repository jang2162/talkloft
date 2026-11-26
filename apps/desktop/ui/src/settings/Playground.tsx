import { type ReactNode, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  commands,
  events,
  type PlaygroundEstimate,
  type PlaygroundFields,
  type PlaygroundRecorded,
  type PlaygroundRunInput,
  type PlaygroundStart,
  type PlaygroundUtterance,
  type PlaygroundVariantView,
  type ProfileLlmMethod,
  type SpeechMode,
} from "../bindings";
import { commandErrorText } from "../format";
import { formatDateTime, formatNumber, lookup, t } from "../i18n/index.ts";
import { profileName } from "../i18n/profileName.ts";
import type { DiffPart } from "../preview/view";
import { setLeaveGuard } from "./leave";
import { parseRoute, sectionOf } from "./logic";
import {
  BUILT_IN_WEAK_DBFS,
  callText,
  changedFields,
  contextStart,
  counterText,
  dirtyStage,
  entryRestore,
  type Experiment,
  experimentCounts,
  entryOf,
  experimentSummary,
  type FieldKey,
  inputText,
  type LastTexts,
  lateResult,
  leaveAsk,
  mergeResult,
  needsAsk,
  parseWeak,
  RECORDED,
  recordButtonText,
  recordElapsedText,
  recordingEndText,
  resetAll,
  resetField,
  runInputs,
  sourceOptions,
  type Source,
  type SourceKind,
  type Stage,
  stageDiff,
  stageOf,
  sumEstimates,
  usableResult,
  variantInput,
} from "./playgroundLogic";
import { SaveDialogView } from "./PlaygroundSave";
import { profileLanguages, profileLlmMethods, speechModes } from "./screen";
import type { Labels } from "./playgroundSaveLogic";
import { Icon } from "../Icon";
import { IconButton, Split } from "./ui";

// 설정 창 「플레이그라운드」(D-69, playground.md 「데스크톱 화면」, 시안 2026-11-23-playground-mockup.html 「1.」). 판단은
// `playgroundLogic.ts`. 실험 값은 설정 DB 에 쓰지 않는다 — 이 화면에는 저장 체크 표시·「바뀜」 점이 없고, 시작 프로필과 다른
// 칸은 강조색 테두리다. 설정 DB 에 쓰는 것은 「프로필로 저장…」 창의 저장 단추뿐이다(`PlaygroundSave.tsx`). 녹음 입력은
// 위 줄의 「녹음해서 돌리기」로만 한다. 녹음은 앱 메모리에만 있고 새로 녹음하거나 화면을 떠나면 버린다(떠날 때 따로 묻지 않는다).

const pg = () => t().playground;

/** STT 방식·정리 방식·언어는 설정 화면의 이름을 같이 쓴다. 입력 방식은 이 화면의 짧은 이름이다. */
function outputModes(): { value: string; label: string }[] {
  return Object.entries(pg().outputModes).map(([value, label]) => ({ value, label }));
}

/**
 * 지난 「지금」 실행. 노드 글이 이것을 보이고, `usable` 이면 다시 돌리기의 시작점이다(멈춘·실패한 결과 뒤에는 ①부터 —
 * `usableResult`).
 */
type Ran = { values: Experiment; sourceKey: string; result: PlaygroundVariantView; usable: boolean };

/** 이번 화면의 실험 한 줄. 그때의 입력 소스를 담는다 — 지금 소스와 다르면 값만 되돌린다. */
type HistoryEntry = {
  n: number;
  values: Experiment;
  changed: FieldKey[];
  result: PlaygroundVariantView;
  usable: boolean;
  sourceKey: string;
  sourceKind: SourceKind;
  at: number;
};

type Ask =
  | { kind: "discard"; title: string; onYes: () => void }
  | { kind: "calls"; estimate: PlaygroundEstimate; onYes: () => void };

const experimentOf = (start: PlaygroundStart, kind: SourceKind): Experiment => ({
  profileId: start.profile_id,
  fields: start.fields,
  common: start.common,
  // 수는 JSON 에서 `null` 일 수 있다(바인딩의 f64). 내장값(D-67)으로 채운다.
  weakDbfs: start.weak_dbfs ?? BUILT_IN_WEAK_DBFS,
  context: contextStart(kind),
});

const ms = (value: number | null | undefined) =>
  value == null ? null : `${formatNumber(Math.round(value))} ms`;

export function Playground() {
  const [start, setStart] = useState<PlaygroundStart | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [startExp, setStartExp] = useState<Experiment | null>(null);
  const [now, setNow] = useState<Experiment | null>(null);
  const [utterances, setUtterances] = useState<PlaygroundUtterance[] | null>(null);
  const [sourceKind, setSourceKind] = useState<SourceKind>("trace");
  const kindRef = useRef(sourceKind);
  kindRef.current = sourceKind;
  const [traceId, setTraceId] = useState<string | null>(null);
  const [traceRaw, setTraceRaw] = useState<string | null>(null);
  const [text, setText] = useState("");
  const [ran, setRan] = useState<Ran | null>(null);
  const [startResult, setStartResult] = useState<{ key: string; result: PlaygroundVariantView } | null>(null);
  const [entries, setEntries] = useState<HistoryEntry[]>([]);
  const [estimate, setEstimate] = useState<PlaygroundEstimate | null>(null);
  // 약한 조각 칸의 글(쓰는 중의 빈 값·범위 밖 값을 그대로 두고 칸 아래에 알린다).
  const [weakText, setWeakText] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [runError, setRunError] = useState<string | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [prompt, setPrompt] = useState<string | null>(null);
  const [saveOpen, setSaveOpen] = useState(false);
  const [saved, setSaved] = useState<{ name: string; warnings: string[] } | null>(null);
  // 녹음(D-69): 녹음 중인 것, 끝나 메모리에 있는 것, 녹음하지 못한 까닭(① 노드에 보인다), 끝내자마자 돌릴 것.
  const [recording, setRecording] = useState<{ id: string; startedAt: number } | null>(null);
  const recordingRef = useRef(recording);
  recordingRef.current = recording;
  const [recorded, setRecorded] = useState<PlaygroundRecorded | null>(null);
  const [recError, setRecError] = useState<string | null>(null);
  const [recElapsed, setRecElapsed] = useState(0);
  const [autoRun, setAutoRun] = useState(false);

  // 시작 프로필 읽기: 처음에는 맞는 앱이 없을 때 쓰는 프로필(`default`), 없으면 프로필 없음.
  const loadStart = (profileId: string | null, first = false) => {
    void commands.playgroundStart(profileId).then((r) => {
      if (r.status === "error") {
        setLoadError(commandErrorText(r.error));
        return;
      }
      if (first && r.data.default_profile && r.data.default_profile !== profileId) {
        loadStart(r.data.default_profile);
        return;
      }
      const e = experimentOf(r.data, kindRef.current);
      setStart(r.data);
      setStartExp(e);
      setNow(resetAll(e));
      setWeakText(null);
      setRan(null);
      setStartResult(null);
      // 다른 시작 프로필의 실험 줄은 누르면 「지금」과 「시작 프로필 그대로」가 다른 프로필로 돈다 — 비운다.
      setEntries([]);
      setPrompt(null);
    });
  };
  useEffect(() => {
    loadStart(null, true);
    void commands.playgroundUtterances(30).then((r) => {
      if (r.status !== "ok") {
        setUtterances([]);
        return;
      }
      setUtterances(r.data);
      // 기본 소스는 가장 최근 지난 발화다. 기록이 없으면 텍스트로 시작한다.
      if (r.data[0]) setTraceId(r.data[0].id);
      else setSourceKind("text");
    });
  }, []);

  // 고른 지난 발화의 기록된 STT 원문(보관 오디오가 없을 때 ②에 보인다).
  useEffect(() => {
    setTraceRaw(null);
    if (!traceId) return;
    let live = true;
    void commands.historyDetail(traceId).then((r) => live && r.status === "ok" && setTraceRaw(r.data?.raw_text ?? null));
    return () => {
      live = false;
    };
  }, [traceId]);

  const trace = utterances?.find((u) => u.id === traceId) ?? null;
  const source: Source | null =
    sourceKind === "trace"
      ? trace && { kind: "trace", id: trace.id, hasAudio: trace.has_audio }
      : sourceKind === "recording"
        ? recorded && { kind: "recording", id: recorded.id, audioMs: recorded.audio_ms, capped: recorded.capped }
        : text.trim()
          ? { kind: "text", text }
          : null;
  const sourceKey = source
    ? source.kind === "trace"
      ? `t:${source.id}`
      : source.kind === "recording"
        ? `r:${source.id}`
        : `x:${source.text}`
    : "";
  const entry = entryOf(sourceKind, source);
  const changed = startExp && now ? changedFields(startExp, now) : [];
  const hasExperiment = changed.length > 0;
  // 멈춘·실패한 결과는 시작점이 아니다 — 다시 돌리면 ①부터다.
  const dirty = now ? dirtyStage(ran?.usable ? ran.values : null, now, ran?.sourceKey !== sourceKey, entry) : null;
  const startKey = `${sourceKey}|${startExp?.profileId ?? ""}`;
  const startCached = startResult?.key === startKey;
  const weak = weakText == null ? null : parseWeak(weakText);
  const weakError = weak?.kind === "error" ? weak.message : null;

  const lastTexts: LastTexts | null = ran?.usable
    ? {
        sttText:
          ran.result.stt?.text ?? (source?.kind === "trace" ? traceRaw : source?.kind === "text" ? source.text : null),
        replacedText: ran.result.replace?.text ?? ran.result.llm.input,
      }
    : null;
  const inputs: PlaygroundRunInput[] | null =
    source && now && startExp && dirty != null && !weakError
      ? runInputs({ start: startExp, now, stage: dirty, source, last: lastTexts, startCached })
      : null;
  const runKey = JSON.stringify(inputs);

  // 늦게 온 결과가 지금 입력·시작 프로필의 것인지 응답 때 본다(S1).
  const currentKeys = useRef({ sourceKey, startKey });
  currentKeys.current = { sourceKey, startKey };

  // 호출 수: 입력이 바뀔 때마다 다시 센다(부르지 않는다). 나눠 부르면 더한다.
  useEffect(() => {
    setEstimate(null);
    if (!inputs) return;
    let live = true;
    const timer = window.setTimeout(() => {
      void Promise.all(inputs.map((i) => commands.playgroundEstimate(i))).then((rs) => {
        if (!live) return;
        setEstimate(sumEstimates(rs.map((r) => (r.status === "ok" ? r.data : null))));
      });
    }, 250);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
    // `runKey` 가 `inputs` 의 값이다(객체는 그릴 때마다 새로 만든다).
  }, [runKey]);

  // 실험 값이 있으면 화면을 떠날 때 묻는다: 설정 창 안의 이동과 창 닫기(S5).
  useEffect(() => {
    setLeaveGuard((target, go) => {
      if (!leaveAsk(hasExperiment, "playground", sectionOf(parseRoute(target)))) return false;
      setAsk({ kind: "discard", title: pg().discardLeave, onYes: go });
      return true;
    });
    return () => setLeaveGuard(null);
  }, [hasExperiment]);
  useEffect(() => {
    if (!hasExperiment) return;
    // 닫기 요청을 듣는 동안만 막는다. 버리기로 하면 창을 없앤다(듣지 않을 때의 닫기와 같다).
    let off: (() => void) | null = null;
    let live = true;
    void closeRequests((event) => {
      event.preventDefault();
      setAsk({ kind: "discard", title: pg().discardClose, onYes: () => void destroyWindow() });
    }).then((f) => {
      if (live) off = f;
      else f();
    });
    return () => {
      live = false;
      off?.();
    };
  }, [hasExperiment]);

  const chooseProfile = (id: string | null) => {
    const go = () => {
      setSaved(null);
      loadStart(id);
    };
    if (hasExperiment) setAsk({ kind: "discard", title: pg().discardSwitch, onYes: go });
    else go();
  };

  const chooseKind = (kind: SourceKind) => {
    setSourceKind(kind);
    // 맥락 칸은 입력 소스마다 시작값이 다르다(지난 발화: 기록된 대로, 텍스트: 없음).
    if (startExp && now && kind !== sourceKind) {
      setStartExp({ ...startExp, context: contextStart(kind) });
      setNow({ ...now, context: contextStart(kind) });
    }
  };

  const run = (confirmed: boolean) => {
    // 호출 수가 오기 전에는 100회 확인을 할 수 없어 누르지 않는다(S8).
    if (!inputs || dirty == null || !now || busy || !estimate) return;
    if (!confirmed && needsAsk(estimate)) {
      setAsk({ kind: "calls", estimate, onYes: () => run(true) });
      return;
    }
    const values = structuredClone(now);
    const clicked = { sourceKey, startKey };
    const kind = sourceKind;
    const stage = dirty;
    const prev = ran?.usable && ran.sourceKey === sourceKey ? ran.result : null;
    setBusy(true);
    setRunError(null);
    void (async () => {
      const views: PlaygroundVariantView[] = [];
      for (const input of inputs) {
        const r = await commands.playgroundRun(input, confirmed);
        if (r.status === "error") {
          setBusy(false);
          if (!lateResult(clicked, currentKeys.current)) setRunError(commandErrorText(r.error));
          return;
        }
        views.push(...r.data.variants);
      }
      setBusy(false);
      // 누른 뒤 입력이나 시작 프로필을 바꿨으면 그 결과는 지금 화면의 것이 아니다.
      if (lateResult(clicked, currentKeys.current)) return;
      const byName = (name: string) => views.find((v) => v.name === name) ?? null;
      const nowView = byName("now");
      if (!nowView) return;
      const usable = usableResult(nowView);
      const merged = mergeResult(prev, nowView, stage);
      setRan({ values, sourceKey: clicked.sourceKey, result: merged, usable });
      const startView = byName("start") ?? (startCached ? null : merged);
      if (startView && usableResult(startView)) setStartResult({ key: clicked.startKey, result: startView });
      setEntries((list) => [
        {
          n: (list[0]?.n ?? 0) + 1,
          values,
          changed: startExp ? changedFields(startExp, values) : [],
          result: merged,
          usable,
          sourceKey: clicked.sourceKey,
          sourceKind: kind,
          at: Date.now(),
        },
        ...list,
      ]);
    })();
  };

  const restore = (e: HistoryEntry) => {
    if (!startExp) return;
    // 다른 입력 소스의 값이면 맥락 칸은 지금 소스의 시작값으로 둔다(소스마다 뜻이 다르다).
    const values = e.sourceKind === sourceKind ? structuredClone(e.values) : { ...structuredClone(e.values), context: startExp.context };
    setNow(values);
    setWeakText(null);
    if (entryRestore(e.sourceKey, sourceKey) === "values_and_result") {
      setRan({ values: e.values, sourceKey: e.sourceKey, result: e.result, usable: e.usable });
    } else {
      setRan(null);
    }
  };

  // 녹음 중 걸린 시간(단추에 보인다).
  useEffect(() => {
    if (!recording) return;
    setRecElapsed(0);
    const timer = window.setInterval(() => setRecElapsed((Date.now() - recording.startedAt) / 1000), 500);
    return () => window.clearInterval(timer);
  }, [recording]);

  const finishRecording = async (id: string) => {
    setRecording(null);
    const r = await commands.playgroundRecordStop(id);
    if (r.status === "error") {
      setRecError(commandErrorText(r.error));
      return;
    }
    setRecorded(r.data);
    // 입력이 녹음으로 바뀐 뒤의 호출 수를 받고 돈다(아래 효과).
    setAutoRun(true);
  };

  const startRecording = async () => {
    setRecError(null);
    chooseKind("recording");
    const r = await commands.playgroundRecordStart();
    if (r.status === "error") {
      // 받아쓰기 중이거나 마이크를 열지 못했다(권한 없음 등). 까닭은 ① 노드에 보인다.
      setRecError(commandErrorText(r.error));
      return;
    }
    // 새로 녹음하면 앞 녹음은 앱이 버렸다.
    setRecorded(null);
    setRecording({ id: r.data, startedAt: Date.now() });
  };

  // 녹음이 화면이 멈추기 전에 끝났다: 받아쓰기가 이겼으면 버려졌고, 5분 상한이면 그때까지로 돈다.
  useEffect(() => {
    const off = events.playgroundRecordingEnded.listen((e) => {
      if (recordingRef.current?.id !== e.payload.id) return;
      if (e.payload.reason === "limit") {
        void finishRecording(e.payload.id);
        return;
      }
      setRecording(null);
      setRecError(recordingEndText(e.payload.reason));
    });
    return () => void off.then((f) => f());
  }, []);

  // 화면을 떠나면 녹음(도는 것·끝난 것)을 버린다. 창을 닫으면 앱이 버린다.
  useEffect(() => () => void commands.playgroundRecordDiscard(), []);

  // 「끝내고 돌리기」: 녹음으로 바뀐 입력의 호출 수가 오면 돈다(100회 확인은 평소대로).
  useEffect(() => {
    if (!autoRun || busy || !inputs || !estimate) return;
    setAutoRun(false);
    run(false);
  }, [autoRun, busy, runKey, estimate]);

  if (loadError) {
    return (
      <>
        <PageHead />
        <p className="callout tone-error">{loadError}</p>
      </>
    );
  }
  if (!start || !startExp || !now) {
    return (
      <>
        <PageHead />
        <p className="hint">{pg().loading}</p>
      </>
    );
  }

  const set = (patch: Partial<PlaygroundFields>) => setNow({ ...now, fields: { ...now.fields, ...patch } });
  const isChanged = (key: FieldKey) => changed.includes(key);
  const reset = (key: FieldKey) => setNow(resetField(now, startExp, key));
  const result = ran?.sourceKey === sourceKey ? ran.result : null;
  // 보이는 결과가 있을 때만 「다시 돌려야 함」이다. 입력 소스를 바꿨으면 지난 결과를 보이지 않는다.
  const stale = (stage: Stage) => result != null && dirty != null && stage >= dirty;
  const sttDimmed = entry === "replace";
  const sttText = result?.stt?.text ?? (source?.kind === "trace" && !source.hasAudio ? traceRaw : null);
  const stageCount = (stage: Stage) => changed.filter((k) => stageOf(k) === stage).length;

  return (
    <div className="playground">
      <PageHead>
        <label className="pg-start">
          {pg().startProfile}
          <select
            value={startExp.profileId ?? ""}
            onChange={(e) => chooseProfile(e.target.value === "" ? null : e.target.value)}
          >
            {start.profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {profileName(p)}
              </option>
            ))}
            <option value="">{pg().noProfile}</option>
          </select>
        </label>
        <button type="button" disabled={!hasExperiment || busy} onClick={() => setSaveOpen(true)}>
          {pg().saveAs}
        </button>
      </PageHead>
      {saved && (
        <div className="callout tone-ok" role="status">
          {pg().savedNotice(saved.name)}
          {saved.warnings.length > 0 && <pre className="tone-text tone-warn">{saved.warnings.join("\n")}</pre>}
        </div>
      )}

      <div className="pg-bar">
        <span className="chip tone-accent">{counterText(experimentCounts(changed))}</span>
        <span className="hint">{pg().changedHint}</span>
        <button type="button" className="ghost" disabled={!hasExperiment} onClick={() => setNow(resetAll(startExp))}>
          {pg().resetAll}
        </button>
        <span className="pg-spacer" />
        <span className="hint" aria-live="polite">
          {inputs ? callText(estimate) : ""}
        </span>
        <button
          type="button"
          className="secondary"
          disabled={!inputs || !estimate || busy || recording != null}
          onClick={() => run(false)}
        >
          {busy ? pg().running : !ran ? pg().run : dirty == null ? pg().nothingToRerun : pg().rerunChanged}
        </button>
        {/* 시안 「1.」의 주 단추. 행동 단추라 상태는 이름(「끝내고 돌리기」)이 들고, 걸린 시간은 이름 밖 글자다. */}
        <button
          type="button"
          className={recording ? "pg-record pg-recording" : "pg-record"}
          disabled={busy && !recording}
          onClick={() => void (recording ? finishRecording(recording.id) : startRecording())}
        >
          <Icon name="record" />
          {recordButtonText(recording != null)}
          {recording && <span aria-hidden="true"> · {recordElapsedText(recElapsed)}</span>}
        </button>
      </div>
      {runError && (
        <p className="callout tone-error" role="alert">
          {runError}
        </p>
      )}

      <section className="pg-canvas" aria-label={pg().canvas}>
        <div className="pg-flow">
          <Node stage={1} stale={stale(1)} count={0}>
            <Rows>
              <div className="pg-col">
                <Split
                  label={pg().input.source}
                  value={sourceKind}
                  options={sourceOptions(recording != null)}
                  onChange={(v) => chooseKind(v)}
                />
              </div>
              {sourceKind === "trace" ? (
                utterances && utterances.length === 0 ? (
                  <p className="pg-note">{pg().input.noHistory}</p>
                ) : (
                  <label className="pg-col">
                    <span>{pg().input.utterance}</span>
                    <select value={traceId ?? ""} onChange={(e) => setTraceId(e.target.value)}>
                      {(utterances ?? []).map((u) => (
                        <option key={u.id} value={u.id}>
                          {utteranceLabel(u)}
                        </option>
                      ))}
                    </select>
                  </label>
                )
              ) : sourceKind === "recording" ? (
                <p className="pg-note">
                  {recording
                    ? pg().input.recordingNow
                    : pg().input.recordingHint}
                </p>
              ) : (
                <label className="pg-col">
                  <span>{pg().input.text}</span>
                  <textarea rows={3} value={text} placeholder={pg().input.textPlaceholder} onChange={(e) => setText(e.target.value)} />
                </label>
              )}
              <FieldRow label={pg().fields.context} changed={isChanged("context")} onReset={() => reset("context")}>
                {sourceKind === "trace" ? (
                  <select
                    value={now.context === RECORDED ? RECORDED : ""}
                    onChange={(e) => setNow({ ...now, context: e.target.value === RECORDED ? RECORDED : null })}
                  >
                    <option value={RECORDED}>{pg().input.contextRecorded}</option>
                    <option value="">{pg().input.contextOff}</option>
                  </select>
                ) : (
                  <select value={now.context ?? ""} onChange={(e) => setNow({ ...now, context: e.target.value || null })}>
                    <option value="">{pg().input.contextNone}</option>
                    {(utterances ?? []).map((u) => (
                      <option key={u.id} value={u.id}>
                        {utteranceLabel(u)}
                      </option>
                    ))}
                  </select>
                )}
              </FieldRow>
            </Rows>
            <Out label={pg().input.received} stale={false}>
              <span>
                {sourceKind === "recording"
                  ? recording
                    ? pg().input.recording
                    : inputText({
                        kind: "recording",
                        audioMs: recorded?.audio_ms ?? null,
                        capped: recorded?.capped ?? false,
                        stt: result?.stt ?? null,
                      })
                  : source == null
                    ? pg().input.empty
                    : source.kind === "text"
                      ? inputText({ kind: "text", length: [...source.text].length })
                      : source.kind === "trace"
                        ? inputText({ kind: "trace", hasAudio: source.hasAudio, audioMs: trace?.audio_ms ?? null, stt: result?.stt ?? null })
                        : null}
              </span>
              {sourceKind === "recording" && recError && (
                <small className="tone-text tone-error" role="alert">
                  {recError}
                </small>
              )}
              <small>
                {sourceKind === "recording"
                  ? pg().input.fromRecording
                  : source?.kind === "trace" && source.hasAudio
                    ? pg().input.fromAudio
                    : pg().input.fromText}
              </small>
            </Out>
          </Node>

          <Arrow />
          <Node stage={2} stale={stale(2)} count={stageCount(2)} time={ms(result?.stt?.elapsed_ms)}>
            <Rows dimmed={sttDimmed}>
              <FieldRow label={pg().stt.mode} changed={isChanged("stt_mode")} onReset={() => reset("stt_mode")}>
                <select
                  value={now.fields.stt_mode ?? ""}
                  onChange={(e) => set({ stt_mode: e.target.value === "" ? null : (e.target.value as SpeechMode) })}
                >
                  <option value="">{pg().stt.followMode(speechModes().find((m) => m.value === start.stt_default_mode)?.label ?? "")}</option>
                  {speechModes().map((m) => (
                    <option key={m.value} value={m.value}>
                      {m.label}
                    </option>
                  ))}
                </select>
              </FieldRow>
              <FieldRow label={pg().fields.stt_provider} changed={isChanged("stt_provider")} onReset={() => reset("stt_provider")}>
                <select value={now.fields.stt_provider ?? ""} onChange={(e) => set({ stt_provider: e.target.value || null })}>
                  <option value="">{pg().stt.followModel(providerLabel(start, start.stt_default))}</option>
                  {start.stt_providers.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.label}
                    </option>
                  ))}
                </select>
              </FieldRow>
              <FieldRow label={pg().fields.language} changed={isChanged("language")} onReset={() => reset("language")}>
                <select
                  value={languageValue(now.fields)}
                  onChange={(e) => {
                    const v = e.target.value;
                    set({
                      language:
                        v === "follow" ? { follows: true, value: null } : { follows: false, value: v === "auto" ? null : v },
                    });
                  }}
                >
                  {profileLanguages().map((l) => (
                    <option key={l.value} value={l.value}>
                      {l.label}
                    </option>
                  ))}
                  {!profileLanguages().some((l) => l.value === languageValue(now.fields)) && (
                    <option value={languageValue(now.fields)}>{languageValue(now.fields)}</option>
                  )}
                </select>
              </FieldRow>
              <FieldRow
                label={pg().fields.weak_dbfs}
                scope={pg().scope.device}
                changed={isChanged("weak_dbfs")}
                onReset={() => {
                  setWeakText(null);
                  reset("weak_dbfs");
                }}
              >
                <span className="pg-number">
                  <input
                    type="number"
                    step={1}
                    max={0}
                    min={-120}
                    aria-label={pg().stt.weakLabel}
                    aria-invalid={weakError != null}
                    aria-describedby={weakError ? "pg-weak-error" : undefined}
                    value={weakText ?? String(now.weakDbfs)}
                    onChange={(e) => {
                      // 빈 값은 쓰는 중이라 값을 바꾸지 않는다. 범위 밖 값은 칸 아래 오류로 두고 돌리지 않는다(S3).
                      setWeakText(e.target.value);
                      const parsed = parseWeak(e.target.value);
                      if (parsed.kind === "value") setNow({ ...now, weakDbfs: parsed.value });
                    }}
                  />
                  dBFS
                </span>
              </FieldRow>
              {weakError && (
                <p className="pg-note tone-text tone-error" id="pg-weak-error" role="alert">
                  {weakError}
                </p>
              )}
            </Rows>
            {sttDimmed && (
              <p className="pg-note">
                {pg().stt.dimmed}
              </p>
            )}
            <Out label={pg().stt.out} stale={stale(2)}>
              {sttText != null ? <span>{sttText}</span> : <span className="hint">{source?.kind === "text" ? pg().stt.skipped : pg().notRun}</span>}
              {result?.stt && result.stt.status !== "complete" && (
                <small className="tone-text tone-warn">{result.stt.status === "cancelled" ? pg().stt.cancelled : pg().stt.failed(result.stt.status)}</small>
              )}
            </Out>
          </Node>

          <Arrow />
          <Node stage={3} stale={stale(3)} count={stageCount(3)} scope={pg().scope.common} time={result?.replace ? `${(result.replace.elapsed_ms ?? 0).toFixed(1)} ms` : null}>
            <Rows>
              <FieldRow label={pg().replace.rules}>
                <span className="hint">
                  {pg().replace.ruleCount(start.dictionary_rules)}
                  {result?.replace ? pg().replace.hits(result.replace.hits.length) : ""}
                </span>
              </FieldRow>
              {result?.replace && result.replace.hits.length > 0 && (
                <div className="pg-col pg-hits">
                  {result.replace.hits.map((h, i) => (
                    <span key={i}>
                      {h.rule} → {h.to}
                    </span>
                  ))}
                </div>
              )}
              <div className={isChanged("replacements") ? "pg-col pg-changed" : "pg-col"}>
                {now.common.replacements_add.map((r, i) => (
                  <div className="pg-rule" key={i}>
                    <input
                      type="text"
                      aria-label={pg().replace.match(i + 1)}
                      placeholder={pg().replace.matchPlaceholder}
                      value={r.pattern}
                      onChange={(e) => setNow(updateRule(now, i, { pattern: e.target.value }))}
                    />
                    →
                    <input
                      type="text"
                      aria-label={pg().replace.to(i + 1)}
                      placeholder={pg().replace.toPlaceholder}
                      value={r.to}
                      onChange={(e) => setNow(updateRule(now, i, { to: e.target.value }))}
                    />
                    <IconButton icon="x" label={pg().replace.remove(i + 1)} onClick={() => setNow(removeRule(now, i))} />
                  </div>
                ))}
                <span className="pg-inline">
                  <button
                    type="button"
                    className="ghost"
                    onClick={() =>
                      setNow({ ...now, common: { ...now.common, replacements_add: [...now.common.replacements_add, { pattern: "", to: "" }] } })
                    }
                  >
                    {pg().replace.add}
                  </button>
                  {isChanged("replacements") && (
                    <IconButton icon="reset" label={resetLabel(pg().fields.replacements)} onClick={() => reset("replacements")} />
                  )}
                </span>
              </div>
            </Rows>
            <Out label={pg().replace.out} stale={stale(3)}>
              {result?.replace ? (
                <DiffText parts={stageDiff(sttText ?? (source?.kind === "text" ? source.text : null), result.replace.text)} />
              ) : (
                <span className="hint">{result ? pg().replace.notReplaced : pg().notRun}</span>
              )}
            </Out>
          </Node>

          <Arrow />
          <Node stage={4} stale={stale(4)} count={stageCount(4)} time={ms(result?.llm.elapsed_ms)} wide>
            <Rows>
              <FieldRow label={pg().fields.llm_method} changed={isChanged("llm_method")} onReset={() => reset("llm_method")}>
                <select
                  value={now.fields.llm_method ?? "custom"}
                  onChange={(e) => e.target.value !== "custom" && set({ llm_method: e.target.value as ProfileLlmMethod })}
                >
                  {profileLlmMethods().map((m) => (
                    <option key={m.value} value={m.value}>
                      {m.label}
                    </option>
                  ))}
                  {now.fields.llm_method == null && <option value="custom">{pg().llm.custom((now.fields.llm_chain ?? []).join(" → "))}</option>}
                </select>
              </FieldRow>
              <FieldRow label={pg().fields.style} changed={isChanged("style")} onReset={() => reset("style")}>
                <select value={now.fields.style ?? ""} onChange={(e) => set({ style: e.target.value || null })}>
                  <option value="">{pg().llm.styleDefault}</option>
                  {start.styles.map((s) => (
                    <option key={s} value={s}>
                      {s}
                    </option>
                  ))}
                </select>
              </FieldRow>
              <TextField
                label={pg().llm.instructions}
                value={now.fields.instructions}
                changed={isChanged("instructions")}
                onReset={() => reset("instructions")}
                onChange={(v) => set({ instructions: v })}
              />
              <TextField
                label={pg().fields.rules}
                scope={pg().scope.common}
                value={now.common.rules}
                changed={isChanged("rules")}
                onReset={() => reset("rules")}
                onChange={(v) => setNow({ ...now, common: { ...now.common, rules: v } })}
              />
              <FieldRow label={pg().llm.examples(start.examples)}>
                <button
                  type="button"
                  className="ghost"
                  aria-expanded={prompt != null}
                  onClick={() => {
                    if (prompt != null) {
                      setPrompt(null);
                      return;
                    }
                    void commands.playgroundPrompt(variantInput("now", now)).then((r) =>
                      setPrompt(r.status === "ok" ? r.data : commandErrorText(r.error)),
                    );
                  }}
                >
                  {prompt != null ? pg().llm.closePrompt : pg().llm.showPrompt}
                </button>
              </FieldRow>
              {prompt != null && <pre className="pg-prompt">{prompt}</pre>}
            </Rows>
            <Out label={pg().llm.out} stale={stale(4)}>
              {result ? <LlmOut result={result} /> : <span className="hint">{pg().notRun}</span>}
            </Out>
          </Node>

          <Arrow />
          <Node stage={5} stale={stale(5)} count={stageCount(5)}>
            <Rows>
              <div className="pg-col pg-chips">{result ? <GuardChips result={result} /> : <span className="hint">{pg().guard.afterRun}</span>}</div>
              <FieldRow label={pg().fields.output_mode} changed={isChanged("output_mode")} onReset={() => reset("output_mode")}>
                <select value={now.fields.output_mode} onChange={(e) => set({ output_mode: e.target.value })}>
                  {outputModes().map((m) => (
                    <option key={m.value} value={m.value}>
                      {m.label}
                    </option>
                  ))}
                </select>
              </FieldRow>
            </Rows>
            <Out label={`${pg().guard.final}${result ? totalText(result) : ""}`} stale={stale(5)}>
              <span className="pg-final">{result?.final_text ?? (result ? pg().guard.nothingToType : pg().notRun)}</span>
              <small>{pg().guard.notTyped}</small>
            </Out>
          </Node>
        </div>
      </section>

      <div className="pg-two">
        <section className="group pg-compare" aria-label={pg().compare.label}>
          <div className="pg-gh">{pg().compare.title}</div>
          <Compare start={startCached ? (startResult?.result ?? null) : null} now={result} />
        </section>
        <section className="group" aria-label={pg().entries.label}>
          <div className="pg-gh">{pg().entries.title}</div>
          {entries.length === 0 ? (
            <p className="group-empty">{pg().entries.empty}</p>
          ) : (
            <ul className="pg-entries">
              {entries.map((e, i) => (
                <li key={e.n}>
                  <button type="button" onClick={() => restore(e)}>
                    <span className="pg-n">#{e.n}</span>
                    <span className="pg-sum">{experimentSummary(e.changed, e.result)}</span>
                    {i === 0 ? <span className="chip tone-accent">{pg().entries.latest}</span> : <small>{agoText(e.at)}</small>}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </section>
      </div>

      <AskDialog ask={ask} onClose={() => setAsk(null)} />
      <SaveDialogView
        open={saveOpen}
        start={start}
        startExp={startExp}
        now={now}
        labels={labelsOf(start)}
        onClose={() => setSaveOpen(false)}
        onSaved={(profileId, name, warnings) => {
          setSaveOpen(false);
          // 저장한 값이 곧 시작값이다: 저장한 프로필을 새 시작 프로필로 다시 읽고 실험 값을 비운다.
          loadStart(profileId);
          setSaved({ name, warnings });
        }}
      />
    </div>
  );
}


function PageHead({ children }: { children?: ReactNode }) {
  return (
    <div className="page-head pg-head">
      <div>
        <h1>{pg().title}</h1>
        <p className="lede">{pg().lede}</p>
      </div>
      {children}
    </div>
  );
}

function Node({
  stage,
  stale,
  count,
  scope,
  time,
  wide,
  children,
}: {
  stage: Stage;
  stale: boolean;
  count: number;
  scope?: string;
  time?: string | null;
  wide?: boolean;
  children: ReactNode;
}) {
  const cls = ["pg-node", count > 0 ? "on" : "", wide ? "wide" : ""].filter(Boolean).join(" ");
  return (
    <article className={cls} aria-label={pg().stages[stage]}>
      <header>
        <span className="pg-num">{stage}</span>
        <strong>{pg().stages[stage]}</strong>
        {scope && <span className="pg-scope common">{scope}</span>}
        {count > 0 && <span className="chip tone-accent">{pg().experimentChip(count)}</span>}
        {stale && <span className="chip tone-warn">{pg().staleChip}</span>}
        {time && <span className="pg-time">{time}</span>}
      </header>
      {children}
    </article>
  );
}

function Rows({ dimmed, children }: { dimmed?: boolean; children: ReactNode }) {
  return <div className={dimmed ? "pg-rows dimmed" : "pg-rows"}>{children}</div>;
}

function FieldRow({
  label,
  scope,
  changed,
  onReset,
  children,
}: {
  label: string;
  scope?: string;
  changed?: boolean;
  onReset?: () => void;
  children: ReactNode;
}) {
  return (
    <label className={changed ? "pg-row pg-changed" : "pg-row"}>
      <span className="pg-label">
        {label}
        {scope && <span className="pg-scope device">{scope}</span>}
      </span>
      {children}
      {changed && onReset && <IconButton icon="reset" label={resetLabel(label)} onClick={onReset} />}
    </label>
  );
}

function TextField({
  label,
  scope,
  value,
  changed,
  onReset,
  onChange,
}: {
  label: string;
  scope?: string;
  value: string;
  changed: boolean;
  onReset: () => void;
  onChange: (v: string) => void;
}) {
  return (
    <div className={changed ? "pg-col pg-changed" : "pg-col"}>
      <span className="pg-inline">
        <span className="pg-label">
          {label}
          {scope && <span className="pg-scope common">{scope}</span>}
        </span>
        {changed && <IconButton icon="reset" label={resetLabel(label)} onClick={onReset} />}
      </span>
      <textarea rows={2} aria-label={label} value={value} onChange={(e) => onChange(e.target.value)} />
    </div>
  );
}

function Out({ label, stale, children }: { label: string; stale: boolean; children: ReactNode }) {
  return (
    <div className={stale ? "pg-out stale" : "pg-out"}>
      <span className="pg-out-label">{label}</span>
      {children}
    </div>
  );
}

function Arrow() {
  return (
    <div className="pg-arrow" aria-hidden="true">
      <svg width="22" height="12" viewBox="0 0 22 12">
        <path d="M0 6h18M14 1l5 5-5 5" fill="none" stroke="currentColor" strokeWidth="1.5" />
      </svg>
    </div>
  );
}

function DiffText({ parts }: { parts: DiffPart[] }) {
  return (
    <span className="pg-diff">
      {parts.map((p, i) =>
        p.kind === "same" ? (
          <span key={i}>{p.text}</span>
        ) : p.kind === "del" ? (
          <del key={i} className="preview-del">
            {p.text}
          </del>
        ) : (
          <ins key={i} className="preview-ins">
            {p.text}
          </ins>
        ),
      )}
    </span>
  );
}

function LlmOut({ result }: { result: PlaygroundVariantView }) {
  const llm = result.llm;
  if (llm.outcome === "cancelled") return <span className="tone-text tone-warn">{pg().llm.cancelled}</span>;
  if (llm.outcome === "skipped") return <span className="hint">{lookup(pg().llm.reasons, llm.reason ?? "") ?? pg().llm.skipped(llm.reason ?? "")}</span>;
  return (
    <>
      {llm.text != null && <DiffText parts={stageDiff(llm.input, llm.text)} />}
      {llm.outcome === "raw" ? (
        <small className="tone-text tone-warn">{pg().llm.raw(llm.reason ?? "")}</small>
      ) : (
        <small>
          {llm.provider} · {llm.model}
        </small>
      )}
    </>
  );
}

function GuardChips({ result }: { result: PlaygroundVariantView }) {
  const llm = result.llm;
  const last = llm.guard[llm.guard.length - 1];
  const chips: { tone: string; text: string }[] = [];
  const text = pg().guard;
  if (!last) chips.push({ tone: "muted", text: text.notChecked });
  else {
    chips.push(
      last.passed
        ? { tone: "ok", text: text.passed }
        : { tone: "warn", text: text.failed(lookup(text.names, last.failure ?? "") ?? last.failure ?? "") },
    );
    if (last.length_ratio != null) chips.push({ tone: "muted", text: text.length(last.length_ratio.toFixed(2)) });
    if (last.terms_total > 0) chips.push({ tone: "muted", text: text.terms(last.terms_total - last.terms_missing, last.terms_total) });
  }
  if (llm.outcome === "llm") {
    const kept = llm.tone_shift == null && (llm.ending_changes ?? 0) === 0;
    chips.push(kept ? { tone: "ok", text: text.toneKept } : { tone: "warn", text: text.toneChanged });
  }
  return (
    <>
      {chips.map((c, i) => (
        <span key={i} className={`chip tone-${c.tone}`}>
          {c.text}
        </span>
      ))}
    </>
  );
}

function Compare({ start, now }: { start: PlaygroundVariantView | null; now: PlaygroundVariantView | null }) {
  if (!start || !now) return <p className="group-empty">{pg().compare.empty}</p>;
  const a = start.final_text ?? "";
  const b = now.final_text ?? "";
  const parts = stageDiff(a, b);
  return (
    <>
      <div className="pg-item">
        <span className="pg-tag">{pg().compare.before}</span>
        <span className="pg-diff">
          {parts.filter((p) => p.kind !== "ins").map((p, i) =>
            p.kind === "del" ? (
              <del key={i} className="preview-del">
                {p.text}
              </del>
            ) : (
              <span key={i}>{p.text}</span>
            ),
          )}
        </span>
      </div>
      <div className="pg-item">
        <span className="pg-tag now">{pg().compare.now}</span>
        <span className="pg-diff">
          {parts.filter((p) => p.kind !== "del").map((p, i) =>
            p.kind === "ins" ? (
              <ins key={i} className="preview-ins">
                {p.text}
              </ins>
            ) : (
              <span key={i}>{p.text}</span>
            ),
          )}
        </span>
      </div>
      {a === b && <p className="hint pg-same">{pg().compare.same}</p>}
    </>
  );
}

function AskDialog({ ask, onClose }: { ask: Ask | null; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (ask && !el.open) el.showModal();
    else if (!ask && el.open) el.close();
  }, [ask]);
  const title = ask?.kind === "discard" ? ask.title : pg().manyCalls;
  return (
    <dialog ref={ref} className="small-dialog" aria-labelledby="pg-ask-title" onClose={onClose}>
      <h2 id="pg-ask-title">{title}</h2>
      {ask?.kind === "discard" && <p className="hint">{pg().discardHint}</p>}
      {ask?.kind === "calls" && (
        <p className="hint">
          {pg().manyCallsBody(ask.estimate.llm_calls, ask.estimate.limit)}
        </p>
      )}
      <div className="actions dialog-actions">
        <button type="button" className="secondary" onClick={onClose}>
          {pg().cancel}
        </button>
        <button
          type="button"
         
          onClick={() => {
            const yes = ask?.onYes;
            onClose();
            yes?.();
          }}
        >
          {ask?.kind === "calls" ? pg().runAnyway : pg().discard}
        </button>
      </div>
    </dialog>
  );
}

/** 되돌리기 단추의 이름. 을/를은 받침으로 고른다(S2). */
function resetLabel(label: string): string {
  return pg().resetTo(label);
}

// 설정 창 닫기 요청(S5). 브라우저 스텁에서는 창이 없어 아무것도 걸지 않는다.
type CloseEvent = { preventDefault: () => void };
async function closeRequests(handler: (event: CloseEvent) => void): Promise<() => void> {
  try {
    return await getCurrentWindow().onCloseRequested(handler);
  } catch {
    return () => {};
  }
}

async function destroyWindow() {
  try {
    await getCurrentWindow().destroy();
  } catch {
    // 창이 이미 없다.
  }
}

function updateRule(e: Experiment, i: number, patch: Partial<{ pattern: string; to: string }>): Experiment {
  const list = e.common.replacements_add.map((r, j) => (j === i ? { ...r, ...patch } : r));
  return { ...e, common: { ...e.common, replacements_add: list } };
}

function removeRule(e: Experiment, i: number): Experiment {
  return { ...e, common: { ...e.common, replacements_add: e.common.replacements_add.filter((_, j) => j !== i) } };
}

/** 저장 창 「프로필에 들어가는 것」의 값 이름. 노드 안 고르기와 같은 이름이다. */
function labelsOf(start: PlaygroundStart): Labels {
  const map = (list: { value: string; label: string }[]) => Object.fromEntries(list.map((x) => [x.value, x.label]));
  return {
    speechModes: map(speechModes()),
    llmMethods: map(profileLlmMethods()),
    outputModes: map(outputModes()),
    languages: map(profileLanguages()),
    providers: Object.fromEntries(start.stt_providers.map((p) => [p.id, p.label])),
    sttDefault: providerLabel(start, start.stt_default),
  };
}

function languageValue(f: PlaygroundFields): string {
  if (f.language.follows) return "follow";
  return f.language.value ?? "auto";
}

function providerLabel(start: PlaygroundStart, id: string): string {
  return start.stt_providers.find((p) => p.id === id)?.label ?? id;
}

function utteranceLabel(u: PlaygroundUtterance): string {
  const when = u.created_at_ms != null ? formatDateTime(u.created_at_ms, { dateStyle: "short", timeStyle: "short" }) : "";
  const body = (u.text ?? pg().input.utteranceNoText).slice(0, 36);
  return `${when} · ${body}${u.has_audio ? pg().input.utteranceAudio : ""}`;
}

function totalText(result: PlaygroundVariantView): string {
  const total = (result.stt?.elapsed_ms ?? 0) + (result.replace?.elapsed_ms ?? 0) + (result.llm.elapsed_ms ?? 0);
  return total > 0 ? pg().guard.total(formatNumber(Math.round(total))) : "";
}

function agoText(at: number): string {
  const minutes = Math.round((Date.now() - at) / 60_000);
  return minutes < 1 ? pg().entries.justNow : pg().entries.minutesAgo(minutes);
}
