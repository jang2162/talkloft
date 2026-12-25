import { NativeSelect, Text } from "@develma/ui";
import { useEffect, useRef, useState } from "react";
import {
  commands,
  events,
  type HotkeyField,
  type InputDevices,
  type MediaSetting,
  type ScreenEdit,
  type ScreenView,
  type SpeechEdit,
} from "../bindings";
import { commandErrorText, modeLabel } from "../format";
import { t } from "../i18n/index.ts";
import type { NamedProfile } from "../i18n/profileName.ts";
import { CleanupTab } from "./Cleanup";
import { DictationLanguage } from "./DictationLanguage";
import { KeycapRow } from "./HotkeyRecorder";
import { fromResult, type Load } from "./logic";
import {
  dictationRecording,
  hotkeyRemovable,
  inPreviewPanel,
  levelPreviewController,
  mediaModeSplit,
  micPreviewWanted,
  recordModeSplit,
  LEVEL_PREVIEW_QUEUE,
} from "./prefsLogic";
import { deviceOptions, hotkeyText, hotkeyTitles, yieldsToText } from "./screen";
import { isMac } from "./shared";
import { SpeechTab } from "./SpeechInput";
import { Icon } from "../Icon";
import { type RowResults, type SaveResult, useRowResults, useScreen } from "./useScreen";
import { ErrorState, Group, Header, Loading, Row, Split, TabPanel, Tabs } from "./uikit";

type PrefsTab = "input" | "speech" | "cleanup";

function tabs(): { id: PrefsTab; label: string }[] {
  const text = t().prefs.tabs;
  return [
    { id: "input", label: text.input },
    { id: "speech", label: text.speech },
    { id: "cleanup", label: text.cleanup },
  ];
}

/** 칸 하나를 저장하고 그 결과를 칸에 둔다. */
export type Store<E> = (field: string, edit: E) => Promise<SaveResult>;

/**
 * 「기본 설정」(config.md 「1단계 설정 화면」·「정리 방식(LLM)」·「음성 인식(STT) 방식」, D-68 「기본 설정」). 탭 셋: 입력(단축키·
 * 녹음 방식·마이크·녹음 중 미디어·언어), 음성 인식(방식·모델·원격 서버), 정리(LLM 방식·키·서버). 칸을 바꾸면 그 값 하나를 쓰기 경로로 저장하고,
 * 저장되면 칸 옆 체크 표시, 검증 오류면 칸 아래에 고정하고 저장하지 않는다. 바뀐 칸(설정 DB에 사용자 값이 있는 칸)에만 점과
 * 되돌리기 아이콘을 둔다.
 */
export function Preferences() {
  const { load, read, save, apply } = useScreen();
  const results = useRowResults();
  const [tab, setTab] = useState<PrefsTab>("input");
  const text = t().prefs;
  if (load.state === "loading") return <Loading label={text.reading} />;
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
      <Header title={text.title}>{text.lede}</Header>
      <Tabs tabs={tabs()} current={tab} onChange={setTab} label={text.title}>
        <TabPanel id={tab}>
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
      </Tabs>
    </section>
  );
}

function InputTab({ view, store, results }: { view: ScreenView; store: Store<ScreenEdit>; results: RowResults }) {
  return (
    <>
      <HotkeyGroups view={view} store={store} results={results} />

      <MicGroup view={view} store={store} results={results} />

      {view.media_during_recording && <MediaGroup media={view.media_during_recording} store={store} results={results} />}

      <DictationLanguage view={view} store={store} results={results} />

      <Text as="p" size="sm" color="muted" className="kit-foot-note">
        {t().prefs.input.footer}
      </Text>
    </>
  );
}

/** 단축키 묶음 둘: 어디서나 듣는 것(녹음 방식과 함께)과 미리보기 패널 안에서만 듣는 것. */
export function HotkeyGroups({
  view,
  store,
  results,
}: {
  view: Pick<ScreenView, "hotkeys" | "profiles" | "record_mode">;
  store: Store<ScreenEdit>;
  results: RowResults;
}) {
  const run = (field: string, edit: ScreenEdit) => void store(field, edit);
  const text = t().prefs.input;
  const mode = view.record_mode;
  const hotkeyRow = (field: HotkeyField) => (
    <HotkeyRow key={field.action} field={field} profiles={view.profiles.profiles} store={store} results={results} />
  );
  return (
    <>
      <Group title={text.hotkeys}>
        {view.hotkeys.filter((field) => !inPreviewPanel(field.action)).map(hotkeyRow)}
        <Row
          label={text.recordMode}
          hint={modeLabel(mode.value)}
          saved={results.saved("record_mode")}
          note={results.note("record_mode")}
          changed={{
            origin: mode.origin,
            onReset: () => run("record_mode", { kind: "reset", field: "record_mode" }),
            field: text.recordMode,
          }}
        >
          <Split
            label={text.recordMode}
            options={recordModeSplit()}
            value={mode.value}
            onChange={(value) => run("record_mode", { kind: "set_record_mode", mode: value })}
          />
        </Row>
      </Group>

      <Group title={text.panelHotkeys} hint={text.panelHotkeysHint}>
        {view.hotkeys.filter((field) => inPreviewPanel(field.action)).map(hotkeyRow)}
      </Group>
    </>
  );
}

/**
 * 단축키 칸(`KeycapRow`). 저장은 쓰기 경로(`set_hotkey`·`no_hotkey`)라 표기·입력 키 거부·겹침 오류가 칸 아래에 보인다. 이미
 * 저장된 다른 키와 겹쳐 쓰지 않는 키면 그 까닭도 칸 아래에 둔다. `profiles` 는 겹친 상대가 프로필일 때 이름을 찾는 데 쓴다.
 */
export function HotkeyRow({
  field,
  profiles,
  store,
  results,
}: {
  field: HotkeyField;
  profiles: readonly NamedProfile[];
  store: Store<ScreenEdit>;
  results: RowResults;
}) {
  const action = field.action;
  const title = hotkeyTitles()[action];
  const text = t();
  return (
    <KeycapRow
      label={title}
      hint={action === "cancel" ? text.prefs.input.cancelHint : undefined}
      shown={field.keys ? hotkeyText(field, isMac) : null}
      spoken={hotkeyText(field, isMac)}
      empty={
        field.origin === "default" ? (
          <>
            <Icon name="plus" />
            {text.prefs.input.setHotkey}
          </>
        ) : (
          text.common.none
        )
      }
      saved={results.saved(action)}
      note={results.note(action, profiles)}
      below={field.yields_to && <div className="kit-note tone-warn">{yieldsToText(field.yields_to, profiles)}</div>}
      changed={{
        origin: field.origin,
        onReset: () => void store(action, { kind: "reset", field: { hotkey: action } }),
        field: title,
      }}
      onKeys={(keys) => store(action, { kind: "set_hotkey", action, keys }).then(() => undefined)}
      onRemove={hotkeyRemovable(action) ? () => store(action, { kind: "no_hotkey", action }).then(() => undefined) : undefined}
    />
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
  const text = t().prefs.input;
  return (
    <Group title={text.mic}>
      <Row
        label={text.device}
        saved={results.saved("input_device")}
        note={results.note("input_device")}
        changed={{
          origin: view.input_device.origin,
          onReset: () =>
            void store("input_device", { kind: "reset", field: "input_device" }).then((r) => {
              if (r.status === "saved") meter.restart();
            }),
          field: text.device,
        }}
      >
        {devices.state === "loading" && <Loading label={text.findingDevices} />}
        {devices.state === "error" && <ErrorState message={devices.message} onRetry={readDevices} />}
        {devices.state === "ready" && (
          <NativeSelect aria-label={text.device} value={configured} onChange={(e) => pick(e.target.value)}>
            {deviceOptions(devices.data.devices, configured).map((o) => (
              <option key={o.value} value={o.value}>
                {o.label}
              </option>
            ))}
          </NativeSelect>
        )}
      </Row>
      <Row
        label={text.levelLabel}
        hint={meter.paused ? text.levelPaused : text.levelHint}
        note={meter.error ? { text: meter.error, tone: "error", details: [] } : null}
      >
        <LevelBars levels={meter.levels} />
      </Row>
    </Group>
  );
}

/** 녹음 중 미디어(D-89). 동작하지 않는 OS 에서는 값이 없어 그리지 않는다. */
export function MediaGroup({ media, store, results }: { media: MediaSetting; store: Store<ScreenEdit>; results: RowResults }) {
  const text = t().prefs.input;
  const field = "media_during_recording";
  return (
    <Group title={text.media}>
      <Row
        label={text.mediaDuringRecording}
        hint={text.mediaHints[media.value]}
        saved={results.saved(field)}
        note={results.note(field)}
        changed={{
          origin: media.origin,
          onReset: () => void store(field, { kind: "reset", field }),
          field: text.mediaDuringRecording,
        }}
      >
        <Split
          label={text.mediaDuringRecording}
          options={mediaModeSplit()}
          value={media.value}
          onChange={(mode) => void store(field, { kind: "set_media_during_recording", mode })}
        />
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
    const current = levelPreviewController(
      {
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
      },
      LEVEL_PREVIEW_QUEUE,
    );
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

/** 대역 16개의 막대. 소리가 없으면 낮은 막대만 남는다. 첫 실행 안내 3단계도 같은 막대다. */
export function LevelBars({ levels }: { levels: number[] }) {
  const peak = levels.length ? Math.max(...levels) : 0;
  return (
    <div
      className="level-bars"
      role="meter"
      aria-label={t().prefs.input.levelMeter}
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
