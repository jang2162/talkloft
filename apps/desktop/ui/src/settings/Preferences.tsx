import { useEffect, useId, useRef, useState } from "react";
import {
  commands,
  events,
  type HotkeyField,
  type InputDevices,
  type ScreenEdit,
  type ScreenView,
  type SpeechEdit,
} from "../bindings";
import { commandErrorText, modeLabel } from "../format";
import { CleanupTab } from "./Cleanup";
import { useHotkeyRecording } from "./HotkeyRecorder";
import { fromResult, type Load } from "./logic";
import {
  dictationRecording,
  hotkeyAllowsNone,
  languageFromSplit,
  languageSplit,
  levelPreviewController,
  micPreviewWanted,
  RECORD_MODE_SPLIT,
  LEVEL_PREVIEW_QUEUE,
} from "./prefsLogic";
import { deviceOptions, HOTKEY_TITLES, hotkeyText } from "./screen";
import { ErrorState, Header, isMac, Loading } from "./shared";
import { SpeechTab } from "./SpeechInput";
import { Group, Icon, Row, Split, TabPanel, Tabs } from "./ui";
import { type RowResults, type SaveResult, useRowResults, useScreen } from "./useScreen";

type PrefsTab = "input" | "speech" | "cleanup";

const TABS: { id: PrefsTab; label: string }[] = [
  { id: "input", label: "입력" },
  { id: "speech", label: "음성 인식" },
  { id: "cleanup", label: "정리" },
];

/** 칸 하나를 저장하고 그 결과를 칸에 둔다. */
export type Store<E> = (field: string, edit: E) => Promise<SaveResult>;

/**
 * 「기본 설정」(config.md 「1단계 설정 화면」·「정리 방식(LLM)」·「음성 인식(STT) 방식」, D-68 「기본 설정」). 탭 셋: 입력(단축키·
 * 녹음 방식·마이크·언어), 음성 인식(방식·모델·원격 서버), 정리(LLM 방식·키·서버). 칸을 바꾸면 그 값 하나를 쓰기 경로로 저장하고,
 * 저장되면 칸 옆 체크 표시, 검증 오류면 칸 아래에 고정하고 저장하지 않는다. 바뀐 칸(설정 DB에 사용자 값이 있는 칸)에만 점과
 * 되돌리기 아이콘을 둔다.
 */
export function Preferences() {
  const { load, read, save, apply } = useScreen();
  const results = useRowResults();
  const [tab, setTab] = useState<PrefsTab>("input");
  if (load.state === "loading") return <Loading label="설정을 읽는 중이에요" />;
  if (load.state === "error") return <ErrorState message={load.message} onRetry={read} />;
  const view = load.data;
  const store: Store<ScreenEdit> = (field, edit) =>
    save(edit).then((r) => {
      results.set(field, r);
      return r;
    });
  const saveSpeech: Store<SpeechEdit> = (field, edit) =>
    commands
      .saveSpeechSetting(edit)
      .then((r) => apply(r.status === "ok" ? r.data : r))
      .then((r) => {
        results.set(field, r);
        return r;
      });

  return (
    <section className="prefs">
      <Header title="기본 설정">바꾸면 바로 저장돼요. 프로필이 없는 앱에 쓰는 값이에요.</Header>
      <Tabs tabs={TABS} current={tab} onChange={setTab} label="기본 설정" idPrefix="prefs" />
      <TabPanel idPrefix="prefs" id={tab}>
        {tab === "input" && <InputTab view={view} store={store} results={results} />}
        {tab === "speech" && (
          <SpeechTab
            view={view}
            store={store}
            saveSpeech={saveSpeech}
            results={results}
            reread={read}
            applyPicked={(r) => results.set("stt", apply(r))}
          />
        )}
        {tab === "cleanup" && <CleanupTab llm={view.llm} store={store} results={results} />}
      </TabPanel>
    </section>
  );
}

function InputTab({ view, store, results }: { view: ScreenView; store: Store<ScreenEdit>; results: RowResults }) {
  const run = (field: string, edit: ScreenEdit) => void store(field, edit);
  const mode = view.record_mode;
  const language = languageSplit(view.language.value);
  return (
    <>
      <Group title="단축키">
        {view.hotkeys.map((field) => (
          <HotkeyRow key={field.action} field={field} store={store} results={results} />
        ))}
        <Row
          label="녹음 방식"
          hint={modeLabel(mode.value)}
          saved={results.saved("record_mode")}
          note={results.note("record_mode")}
          changed={{ origin: mode.origin, onReset: () => run("record_mode", { kind: "reset", field: "record_mode" }), field: "녹음 방식" }}
        >
          <Split
            label="녹음 방식"
            options={RECORD_MODE_SPLIT}
            value={mode.value}
            onChange={(value) => run("record_mode", { kind: "set_record_mode", mode: value })}
          />
        </Row>
      </Group>

      <MicGroup view={view} store={store} results={results} />

      <Group title="언어">
        <Row
          label="받아쓸 언어"
          hint="한국어로 두면 섞인 영어 용어도 받아요"
          saved={results.saved("language")}
          note={results.note("language")}
          changed={{ origin: view.language.origin, onReset: () => run("language", { kind: "reset", field: "language" }), field: "받아쓸 언어" }}
        >
          <Split
            label="받아쓸 언어"
            options={language.options}
            value={language.value}
            onChange={(value) => run("language", { kind: "set_language", language: languageFromSplit(value) })}
          />
        </Row>
      </Group>

      <p className="hint">
        앱별 단축키와 녹음 방식은 「프로필」에서 고쳐요. 그 밖의 단축키 설정은 「가져오기·내보내기」에서 내보내 고친 뒤 가져와요.
      </p>
    </>
  );
}

/**
 * 단축키 칸. 키캡을 누르면 첫 실행 안내와 같은 기록기(`useHotkeyRecording`, 기록하는 동안 전역 단축키를 푼다)로 기록을 시작하고,
 * 다시 누르면 그만둔다. 기록 중 Delete 는 「없음」이다(녹음 단축키 칸에서는 아무것도 하지 않는다, D-68). 저장은 쓰기 경로
 * (`set_hotkey`·`no_hotkey`)라 표기·입력 키 거부·겹침 오류가 칸 아래에 보인다.
 */
function HotkeyRow({ field, store, results }: { field: HotkeyField; store: Store<ScreenEdit>; results: RowResults }) {
  const action = field.action;
  const title = HOTKEY_TITLES[action];
  const recorder = useHotkeyRecording({
    onKeys: (keys) => store(action, { kind: "set_hotkey", action, keys }).then(() => undefined),
    onNone: hotkeyAllowsNone(action) ? () => store(action, { kind: "no_hotkey", action }).then(() => undefined) : undefined,
  });
  const shown = hotkeyText(field, isMac);
  // 기록 중 문구는 늘 그려 두는 자리(아래 `live`)가 읽게 하고, 보이는 줄은 live region 으로 두지 않는다 — 새로 붙은 live
  // region 은 읽지 않는 보조기술이 있어 「Delete 를 누르면 「없음」」을 놓친다(ui.tsx 「Toast」와 같은 까닭).
  const live = useId();
  const note = recorder.note ? { ...recorder.note, details: [] } : results.note(action);
  return (
    <Row
      label={title}
      hint={action === "cancel" ? "녹음·처리 중에만 가로채요" : undefined}
      saved={results.saved(action)}
      note={recorder.recording ? null : note}
      below={
        recorder.recording && (
          <div className="row-error tone-text tone-info" aria-hidden="true">
            {recorder.recordingText}
          </div>
        )
      }
      changed={{ origin: field.origin, onReset: () => void store(action, { kind: "reset", field: { hotkey: action } }), field: title }}
    >
      <span id={live} className="visually-hidden" role="status">
        {recorder.recording ? recorder.recordingText : ""}
      </span>
      <button
        type="button"
        className={recorder.recording ? "keycap recording" : field.keys ? "keycap" : "keycap empty"}
        aria-label={recorder.recording ? `${title} 기록 그만두기` : `${title} 단축키 ${shown}, 눌러서 바꾸기`}
        aria-describedby={live}
        onClick={recorder.recording ? recorder.stop : recorder.start}
      >
        {recorder.recording ? (
          "키를 누르세요…"
        ) : field.keys ? (
          <kbd>{shown}</kbd>
        ) : field.origin === "default" ? (
          <>
            <Icon name="plus" />
            단축키 정하기
          </>
        ) : (
          "없음"
        )}
      </button>
    </Row>
  );
}

/** 마이크 묶음: 장치 고르기와 음량 막대. */
function MicGroup({ view, store, results }: { view: ScreenView; store: Store<ScreenEdit>; results: RowResults }) {
  const [devices, setDevices] = useState<Load<InputDevices>>({ state: "loading" });
  const readDevices = () => void commands.inputDevices().then((r) => setDevices(fromResult(r)));
  useEffect(readDevices, []);
  const meter = useLevelMeter();
  const configured = view.input_device.value;
  const pick = (name: string) =>
    void store("input_device", { kind: "set_input_device", name }).then((r) => {
      if (r.status === "saved") meter.restart();
    });
  return (
    <Group title="마이크">
      <Row
        label="녹음 장치"
        saved={results.saved("input_device")}
        note={results.note("input_device")}
        changed={{
          origin: view.input_device.origin,
          onReset: () =>
            void store("input_device", { kind: "reset", field: "input_device" }).then((r) => {
              if (r.status === "saved") meter.restart();
            }),
          field: "녹음 장치",
        }}
      >
        {devices.state === "loading" && <Loading label="장치를 찾는 중이에요" />}
        {devices.state === "error" && <ErrorState message={devices.message} onRetry={readDevices} />}
        {devices.state === "ready" && (
          <select aria-label="녹음 장치" value={configured} onChange={(e) => pick(e.target.value)}>
            {deviceOptions(devices.data.devices, configured).map((o) => (
              <option key={o.value} value={o.value}>
                {o.label}
              </option>
            ))}
          </select>
        )}
      </Row>
      <Row
        label="지금 들리는 소리"
        hint={meter.paused ? "창을 다시 누르면 마이크를 열어요" : "말해 보면 막대가 움직여요"}
        note={meter.error ? { text: meter.error, tone: "error", details: [] } : null}
      >
        <LevelBars levels={meter.levels} />
      </Row>
    </Group>
  );
}

const BAR_COUNT = 16;


/**
 * 「입력」 탭의 음량 확인(D-68). 이 탭이 그려져 있는 동안(보이는 동안), 설정 창에 포커스가 있고 받아쓰기 녹음 중이 아닐 때만
 * 마이크를 연다. 녹음이 시작되면 백엔드가 먼저 닫고(`SystemRecorder`), 끝나면 여기서 다시 연다. 오디오는 메모리에서 음량만
 * 내고 버린다(첫 실행 안내 3단계와 같은 명령, 규칙 4).
 */
function useLevelMeter() {
  const [levels, setLevels] = useState<number[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [focused, setFocused] = useState(() => document.hasFocus() && document.visibilityState === "visible");
  const [recording, setRecording] = useState(false);
  const controller = useRef<ReturnType<typeof levelPreviewController> | null>(null);
  useEffect(() => {
    const current = levelPreviewController({
      open: () =>
        commands.startLevelPreview().then((r) => {
          // 녹음 중이라 막힌 것은 오류가 아니다. 녹음 중으로 두면(`onBusy`) 녹음이 끝난 뒤 다시 연다.
          const busy = r.status === "error" && r.error.kind === "dictation_busy";
          setError(r.status === "error" && !busy ? commandErrorText(r.error) : null);
          return busy ? "busy" : undefined;
        }),
      onBusy: () => setRecording(true),
      close: () =>
        commands.stopLevelPreview().then(() => {
          setLevels([]);
        }),
    }, LEVEL_PREVIEW_QUEUE);
    controller.current = current;
    const onFocus = () => setFocused(document.visibilityState === "visible");
    const onBlur = () => setFocused(false);
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", onBlur);
    document.addEventListener("visibilitychange", onFocus);
    const offLevels = events.audioLevels.listen((e) => setLevels(e.payload.map((v) => v ?? 0)));
    const offPill = events.pillState.listen((e) => setRecording(dictationRecording(e.payload)));
    return () => {
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", onBlur);
      document.removeEventListener("visibilitychange", onFocus);
      void offLevels.then((f) => f());
      void offPill.then((f) => f());
      current.dispose();
    };
  }, []);
  const wanted = micPreviewWanted({ visible: true, focused, recording });
  useEffect(() => controller.current?.update(wanted), [wanted]);
  return {
    // 녹음 중에는 알약이 같은 `audio-levels` 를 받으므로 이 막대는 비운다.
    levels: wanted ? levels : [],
    error,
    paused: !focused,
    restart: () => controller.current?.restart(),
  };
}

/** 대역 16개의 막대. 소리가 없으면 낮은 막대만 남는다. */
function LevelBars({ levels }: { levels: number[] }) {
  const peak = levels.length ? Math.max(...levels) : 0;
  return (
    <div
      className="level-bars"
      role="meter"
      aria-label="마이크 음량"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(peak * 100)}
    >
      {Array.from({ length: BAR_COUNT }, (_, i) => {
        const v = levels[i] ?? 0;
        // 말소리 음량은 작아서 제곱근으로 키운다(첫 실행 안내의 막대와 같다).
        const h = Math.max(12, Math.min(100, Math.sqrt(v) * 100));
        return <i key={i} className={v > 0.02 ? "on" : undefined} style={{ height: `${h}%` }} />;
      })}
    </div>
  );
}
