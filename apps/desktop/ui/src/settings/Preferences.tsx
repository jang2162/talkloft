import { useEffect, useState } from "react";
import { commands, type HotkeyField, type InputDevices, type ScreenView, type SpeechEdit } from "../bindings";
import { bytes, modeLabel } from "../format";
import { CleanupSection } from "./Cleanup";
import { SpeechInputSection } from "./SpeechInput";
import { HotkeyRecorder } from "./HotkeyRecorder";
import { fromResult, type Load } from "./logic";
import {
  deviceOptions,
  HOTKEY_TITLES,
  hotkeyText,
  LANGUAGES,
  MODES,
  REMOTE_ONLY_MODEL_TEXT,
} from "./screen";
import { ErrorState, Header, isMac, Loading } from "./shared";
import { DefaultBadge, SaveNote, useFieldResults, useScreen } from "./useScreen";

/**
 * 「기본 설정」(config.md 「1단계 설정 화면」의 기본 묶음과 「정리 방식」): 단축키, 입력 장치, STT 모델, 언어, 정리 방식.
 * 칸을 바꾸면 그 값 하나를 쓰기 경로로 저장하고, 검증 오류면 그 칸 옆에 보이고 저장하지 않는다.
 */
export function Preferences() {
  const { load, read, save, apply } = useScreen();
  const results = useFieldResults();
  if (load.state === "loading") return <Loading label="설정을 읽는 중이에요" />;
  if (load.state === "error") return <ErrorState message={load.message} onRetry={read} />;
  const view = load.data;
  const store = (field: string, edit: Parameters<typeof save>[0]) => save(edit).then((r) => results.set(field, r));
  const run = (field: string, edit: Parameters<typeof save>[0]) => void store(field, edit);
  const saveSpeech = (field: string, edit: SpeechEdit) =>
    commands
      .saveSpeechSetting(edit)
      .then((r) => apply(r.status === "ok" ? r.data : r))
      .then((r) => {
        results.set(field, r);
        return r;
      });

  return (
    <section>
      <Header title="기본 설정">바꾸면 바로 저장돼요. 녹음하거나 처리하는 중에 바꾼 단축키는 그것이 끝난 뒤 등록돼요.</Header>

      <h2>단축키</h2>
      <div className="form">
        {view.hotkeys.map((field) => (
          <HotkeyRow
            key={field.action}
            field={field}
            onRecorded={(keys) => store(field.action, { kind: "set_hotkey", action: field.action, keys })}
            onNone={() => run(field.action, { kind: "no_hotkey", action: field.action })}
            onReset={() => run(field.action, { kind: "reset", field: { hotkey: field.action } })}
            result={results.of(field.action)}
          />
        ))}
        <div className="form-row">
          <span className="form-label">녹음 방식</span>
          <div className="form-control">
            <select
              aria-label="녹음 방식"
              value={view.record_mode.value}
              onChange={(e) => run("record_mode", { kind: "set_record_mode", mode: e.target.value })}
            >
              {MODES.map((mode) => (
                <option key={mode} value={mode}>
                  {modeLabel(mode)}
                </option>
              ))}
            </select>
            <DefaultBadge origin={view.record_mode.origin} />
            {view.record_mode.origin === "stored" && (
              <button type="button" className="secondary" onClick={() => run("record_mode", { kind: "reset", field: "record_mode" })}>
                기본값으로
              </button>
            )}
            <SaveNote result={results.of("record_mode")} />
          </div>
        </div>
      </div>

      <h2>입력 장치</h2>
      <InputDeviceRow
        view={view}
        onPick={(name) => run("input_device", { kind: "set_input_device", name })}
        onReset={() => run("input_device", { kind: "reset", field: "input_device" })}
        result={results.of("input_device")}
      />

      <h2>STT 모델</h2>
      <SttRow
        view={view}
        onPick={(id) => run("stt", { kind: "set_catalog_model", id })}
        onPickFile={() =>
          void commands.pickSttModelFile().then((r) => {
            if (r.status === "error") results.set("stt", r);
            else if (r.data) results.set("stt", apply(r.data));
          })
        }
        result={results.of("stt")}
      />

      <h2>언어</h2>
      <div className="form-row">
        <span className="form-label">받아쓸 언어</span>
        <div className="form-control">
          <select
            aria-label="받아쓸 언어"
            value={view.language.value ?? ""}
            onChange={(e) => run("language", { kind: "set_language", language: e.target.value || null })}
          >
            {LANGUAGES.map((l) => (
              <option key={l.label} value={l.value ?? ""}>
                {l.label}
              </option>
            ))}
            {!LANGUAGES.some((l) => l.value === view.language.value) && (
              <option value={view.language.value ?? ""}>{view.language.value}</option>
            )}
          </select>
          <DefaultBadge origin={view.language.origin} />
          {view.language.origin === "stored" && (
            <button type="button" className="secondary" onClick={() => run("language", { kind: "reset", field: "language" })}>
              기본값으로
            </button>
          )}
          <SaveNote result={results.of("language")} />
        </div>
      </div>

      <h2>음성 인식(STT) 방식</h2>
      <SpeechInputSection speech={view.speech} save={saveSpeech} resultOf={results.of} />

      <h2>정리 방식</h2>
      <CleanupSection
        llm={view.llm}
        save={(field, edit) =>
          save(edit).then((r) => {
            results.set(field, r);
            return r;
          })
        }
        resultOf={results.of}
      />

      <p className="hint">
        앱별 설정은 「프로필」에서 고쳐요. 프롬프트 같은 나머지 설정은 「가져오기·내보내기」에서 내보내 고친 뒤 가져와요.
      </p>
    </section>
  );
}

/**
 * 단축키 칸. 누른 키는 첫 실행 안내와 같은 기록기(`HotkeyRecorder`, 기록하는 동안 전역 단축키를 푼다)가 기록하고,
 * 저장은 `onRecorded`(쓰기 경로 `set_hotkey`)가 한다 — 표기·녹음 키 거부·겹침 오류가 칸 옆에 보인다.
 */
function HotkeyRow({
  field,
  onRecorded,
  onNone,
  onReset,
  result,
}: {
  field: HotkeyField;
  onRecorded: (keys: string) => Promise<void>;
  onNone: () => void;
  onReset: () => void;
  result: Parameters<typeof SaveNote>[0]["result"];
}) {
  return (
    <div className="form-row">
      <span className="form-label">{HOTKEY_TITLES[field.action]}</span>
      <div className="form-control">
        {field.keys ? <kbd>{hotkeyText(field, isMac)}</kbd> : <span className="none-text">없음</span>}
        <DefaultBadge origin={field.origin} />
        <HotkeyRecorder onKeys={onRecorded} label="바꾸기" />
        {field.action !== "record" && field.keys != null && (
          <button type="button" className="secondary" onClick={onNone}>
            없음
          </button>
        )}
        {field.origin === "stored" && (
          <button type="button" className="secondary" onClick={onReset}>
            기본값으로
          </button>
        )}
        <SaveNote result={result} />
      </div>
    </div>
  );
}

function InputDeviceRow({
  view,
  onPick,
  onReset,
  result,
}: {
  view: ScreenView;
  onPick: (name: string) => void;
  onReset: () => void;
  result: Parameters<typeof SaveNote>[0]["result"];
}) {
  const [devices, setDevices] = useState<Load<InputDevices>>({ state: "loading" });
  const read = () => void commands.inputDevices().then((r) => setDevices(fromResult(r)));
  useEffect(read, []);
  const configured = view.input_device.value;
  return (
    <div className="form-row">
      <span className="form-label">녹음 장치</span>
      <div className="form-control">
        {devices.state === "loading" && <Loading label="장치를 찾는 중이에요" />}
        {devices.state === "error" && <ErrorState message={devices.message} onRetry={read} />}
        {devices.state === "ready" && (
          <select aria-label="녹음 장치" value={configured} onChange={(e) => onPick(e.target.value)}>
            {deviceOptions(devices.data.devices, configured).map((o) => (
              <option key={o.value} value={o.value}>
                {o.label}
              </option>
            ))}
          </select>
        )}
        <DefaultBadge origin={view.input_device.origin} />
        {view.input_device.origin === "stored" && (
          <button type="button" className="secondary" onClick={onReset}>
            기본값으로
          </button>
        )}
        <SaveNote result={result} />
      </div>
    </div>
  );
}

function SttRow({
  view,
  onPick,
  onPickFile,
  result,
}: {
  view: ScreenView;
  onPick: (id: string) => void;
  onPickFile: () => void;
  result: Parameters<typeof SaveNote>[0]["result"];
}) {
  const stt = view.stt;
  return (
    <div className="form">
      <ul className="choices" aria-label="카탈로그 모델">
        {stt.catalog.map((model) => (
          <li key={model.id}>
            <label className="check">
              <input type="radio" name="stt-model" checked={model.current && !stt.model_path} onChange={() => onPick(model.id)} />
              <span>
                {model.name}
                <span className="hint">
                  {" "}
                  {bytes(model.size_bytes)}
                  {!model.korean_and_english && " · 한국어·영어를 다 받지 않아요"}
                </span>
              </span>
            </label>
          </li>
        ))}
        <li>
          <label className="check">
            <input type="radio" name="stt-model" checked={stt.model_path != null} onChange={onPickFile} />
            <span>
              GGUF 파일 직접 고르기
              {stt.model_path && (
                <span className="hint">
                  {" "}
                  <code>{stt.model_path}</code>
                </span>
              )}
            </span>
          </label>
          {stt.model_path && (
            <button type="button" className="secondary" onClick={onPickFile}>
              다른 파일 고르기
            </button>
          )}
        </li>
      </ul>
      <p className="hint">
        제공자 <code>{stt.provider}</code> 의 모델을 바꿔요. 새 모델은 받아 둔 것이 없으면 「설정 도우미」의 STT 모델 단계에서 받아요.
      </p>
      {view.speech.mode === "remote_only" && <p className="hint">{REMOTE_ONLY_MODEL_TEXT}</p>}
      <SaveNote result={result} />
    </div>
  );
}
