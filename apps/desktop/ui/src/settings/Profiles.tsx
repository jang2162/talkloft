import { type ReactNode, useEffect, useState } from "react";
import {
  commands,
  events,
  type InstalledAppView,
  type ProfileEdit,
  type ProfileView,
  type ScreenView,
} from "../bindings";
import { commandErrorText, modeLabel } from "../format";
import { HotkeyRecorder } from "./HotkeyRecorder";
import { downloadView } from "./logic";
import {
  API_TRANSMISSION_TEXT,
  apiTransmissionNotice,
  appChoices,
  appLabel,
  deleteConfirmText,
  hotkeyOverrideText,
  localOnThisDevice,
  localTransmissionText,
  LOW_MEMORY_TEXT,
  lowMemoryWarning,
  MODES,
  PROFILE_LANGUAGES,
  PROFILE_LLM_METHODS,
  PROFILE_MODEL_CUSTOM,
  PROFILE_MODEL_FOLLOW,
  PROFILE_ORDER_TEXT,
  profileEffectiveMethod,
  profileHotkeyText,
  profileLanguageChoice,
  profileLlmMethodLabel,
  PROFILE_SPEECH_MODES,
  profileModelDimmed,
  profileModelNeedsDownload,
  profileModelNote,
  profileModelValue,
  profileName,
  profileSpeechValue,
  speechTransmissionText,
} from "./screen";
import { Badge, Empty, ErrorState, Header, isMac, Loading } from "./shared";
import { type SaveResult, SaveNote, useFieldResults, useScreen } from "./useScreen";

type Save = (field: string, edit: ProfileEdit) => Promise<SaveResult>;

/**
 * 「프로필」(config.md 「설정 화면: 프로필」, D-49). 왼쪽은 프로필 목록(새로 만들기·복제·지우기·순서), 오른쪽은 고른
 * 프로필의 칸이다. 칸을 바꾸면 그 값 하나를 쓰기 경로로 저장하고, 검증 오류면 칸 옆에 보이고 저장하지 않는다.
 *
 * 설치된 앱 목록은 이 화면을 열 때 한 번 읽는다(로그에는 남기지 않는다).
 */
export function Profiles() {
  const { load, read, apply } = useScreen();
  const results = useFieldResults();
  const [selected, setSelected] = useState<string | null>(null);
  const [installed, setInstalled] = useState<InstalledAppView[]>([]);
  const [below, setBelow] = useState<boolean | null>(null);
  useEffect(() => {
    void commands.installedApps().then((r) => r.status === "ok" && setInstalled(r.data));
    void commands.llmMemoryBelowRecommended().then((r) => r.status === "ok" && setBelow(r.data));
  }, []);
  if (load.state === "loading") return <Loading label="프로필을 읽는 중이에요" />;
  if (load.state === "error") return <ErrorState message={load.message} onRetry={read} />;
  const view = load.data;
  const profiles = view.profiles.profiles;
  const current = profiles.find((p) => p.id === selected) ?? profiles[0] ?? null;

  const save: Save = (field, edit) =>
    commands.saveProfile(edit).then((r) => {
      const result = apply(r.status === "ok" ? r.data : r);
      results.set(field, result);
      return result;
    });

  return (
    <section>
      <Header title="프로필">
        앱마다 다르게 받아쓰고 정리해요. 바꾸면 바로 저장돼요. 화면에 없는 필드(입력 방식, 선택 텍스트, Windows 실행 파일)는
        「가져오기·내보내기」로 고쳐요.
      </Header>
      <div className="profiles">
        <ProfileList
          view={view}
          current={current}
          onSelect={setSelected}
          save={save}
          resultOf={results.of}
        />
        {current ? (
          <ProfileEditor
            key={current.id}
            view={view}
            profile={current}
            installed={installed}
            below={below}
            save={save}
            resultOf={results.of}
            reread={read}
          />
        ) : (
          <Empty title="프로필이 없어요">
            <p className="hint">왼쪽에서 새로 만들면 여기서 고쳐요. 프로필이 없으면 모든 앱이 기본 설정으로 받아써요.</p>
          </Empty>
        )}
      </div>
      {view.profiles.orphan_overrides.length > 0 && (
        <div className="callout tone-warn" role="status">
          <p>목록에 없는 프로필의 이 기기 단축키 덮어쓰기가 남아 있어요(쓰지 않아요): {view.profiles.orphan_overrides.join(", ")}</p>
          <div className="actions">
            {view.profiles.orphan_overrides.map((id) => (
              <button
                key={id}
                type="button"
                className="secondary"
                onClick={() => void save("orphan", { kind: "clear_hotkey_override", id })}
              >
                {id} 덮어쓰기 지우기
              </button>
            ))}
          </div>
          <SaveNote result={results.of("orphan")} />
        </div>
      )}
    </section>
  );
}

function ProfileList({
  view,
  current,
  onSelect,
  save,
  resultOf,
}: {
  view: ScreenView;
  current: ProfileView | null;
  onSelect: (id: string) => void;
  save: Save;
  resultOf: (field: string) => SaveResult | null;
}) {
  const profiles = view.profiles.profiles;
  const [newId, setNewId] = useState("");
  const [deleting, setDeleting] = useState<ProfileView | null>(null);
  const create = (copyFrom: string | null) =>
    void save("create", { kind: "create", id: newId, copy_from: copyFrom }).then((r) => {
      if (r.status === "saved") {
        onSelect(newId.trim());
        setNewId("");
      }
    });
  return (
    <div className="profile-list">
      <p className="hint">{PROFILE_ORDER_TEXT}</p>
      <ol aria-label="프로필 목록">
        {profiles.map((p, i) => (
          <li key={p.id} className={p.id === current?.id ? "current" : undefined}>
            <button type="button" className="profile-pick" aria-current={p.id === current?.id} onClick={() => onSelect(p.id)}>
              {p.icon && <span aria-hidden>{p.icon} </span>}
              {profileName(p)}
              {p.is_default && <Badge tone="info">기본</Badge>}
              {!p.enabled && <Badge tone="warn">꺼짐</Badge>}
            </button>
            <span className="profile-order">
              <button
                type="button"
                className="secondary"
                aria-label={`${profileName(p)} 위로`}
                disabled={i === 0}
                onClick={() => void save("order", { kind: "move", id: p.id, up: true })}
              >
                ↑
              </button>
              <button
                type="button"
                className="secondary"
                aria-label={`${profileName(p)} 아래로`}
                disabled={i === profiles.length - 1}
                onClick={() => void save("order", { kind: "move", id: p.id, up: false })}
              >
                ↓
              </button>
            </span>
          </li>
        ))}
      </ol>
      <SaveNote result={resultOf("order")} />

      <form
        className="inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          create(null);
        }}
      >
        <input
          aria-label="새 프로필 id"
          placeholder="새 프로필 id"
          spellCheck={false}
          value={newId}
          onChange={(e) => setNewId(e.target.value)}
        />
        <button type="submit">빈 프로필 만들기</button>
        {current && (
          <button type="button" className="secondary" onClick={() => create(current.id)}>
            「{profileName(current)}」 복제
          </button>
        )}
      </form>
      <p className="hint">id 는 기록의 키라 만든 뒤에는 바꾸지 않아요. 복제는 이름과 전용 단축키를 빼고 복사해요.</p>
      <SaveNote result={resultOf("create")} />

      {current &&
        (deleting?.id === current.id ? (
          <div className="callout tone-warn" role="alertdialog" aria-label="프로필 지우기 확인">
            <p>{deleteConfirmText(current)}</p>
            <div className="actions">
              <button
                type="button"
                onClick={() =>
                  void save("delete", { kind: "delete", id: current.id }).then(() => setDeleting(null))
                }
              >
                지우기
              </button>
              <button type="button" className="secondary" onClick={() => setDeleting(null)}>
                그만두기
              </button>
            </div>
          </div>
        ) : (
          <div className="actions">
            <button type="button" className="secondary" onClick={() => setDeleting(current)}>
              「{profileName(current)}」 지우기
            </button>
          </div>
        ))}
      <SaveNote result={resultOf("delete")} />
    </div>
  );
}

/** 글칸 하나. 저장된 값이 바뀌면(저장·다른 곳에서 바뀜) 칸도 따라간다. */
function useDraft(value: string | null) {
  const [draft, setDraft] = useState(value ?? "");
  useEffect(() => setDraft(value ?? ""), [value]);
  return [draft, setDraft] as const;
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="form-row">
      <span className="form-label">{label}</span>
      <div className="form-control">{children}</div>
    </div>
  );
}

function ProfileEditor({
  view,
  profile,
  installed,
  below,
  save,
  resultOf,
  reread,
}: {
  view: ScreenView;
  profile: ProfileView;
  installed: InstalledAppView[];
  below: boolean | null;
  save: Save;
  resultOf: (field: string) => SaveResult | null;
  reread: () => void;
}) {
  const id = profile.id;
  const run = (field: string, edit: ProfileEdit) => void save(field, edit);
  return (
    <div className="profile-editor">
      <h2>
        {profileName(profile)} <code className="hint">{id}</code>
      </h2>

      <h3>기본</h3>
      <div className="form">
        <TextRow
          label="이름"
          value={profile.name}
          placeholder={id}
          hint="비우면 녹음 알약에 id 를 보여요."
          onSave={(name) => run("name", { kind: "set_name", id, name })}
          result={resultOf("name")}
        />
        <Row label="켜기">
          <label className="check">
            <input
              type="checkbox"
              checked={profile.enabled}
              onChange={(e) => run("enabled", { kind: "set_enabled", id, enabled: e.target.checked })}
            />
            <span>켜짐</span>
          </label>
          <span className="hint">끄면 앱 매칭·전용 단축키·기본 프로필에서 모두 빠져요.</span>
          <SaveNote result={resultOf("enabled")} />
        </Row>
        <Row label="기본 프로필">
          {profile.is_default ? (
            <>
              <Badge tone="info">기본 프로필이에요</Badge>
              <button type="button" className="secondary" onClick={() => run("default", { kind: "clear_default" })}>
                기본 해제
              </button>
            </>
          ) : (
            <button type="button" className="secondary" onClick={() => run("default", { kind: "make_default", id })}>
              기본 프로필로
            </button>
          )}
          <span className="hint">전용 단축키도 아니고 맞는 앱도 없을 때 써요. 없으면 기본 설정으로 받아써요.</span>
          <SaveNote result={resultOf("default")} />
        </Row>
      </div>

      <h3>전용 단축키</h3>
      <div className="form">
        <Row label="단축키">
          <span className={profile.hotkey ? undefined : "none-text"}>{profileHotkeyText(profile, isMac)}</span>
          <HotkeyRecorder
            label={profile.hotkey ? "바꾸기" : "기록하기"}
            onKeys={(keys) => save("hotkey", { kind: "set_hotkey", id, keys }).then(() => undefined)}
          />
          {profile.hotkey && (
            <button type="button" className="secondary" onClick={() => run("hotkey", { kind: "no_hotkey", id })}>
              없음
            </button>
          )}
          {profile.hotkey_override && (
            <p className="hint">
              {hotkeyOverrideText(profile.hotkey_override, isMac)}{" "}
              <button
                type="button"
                className="secondary"
                onClick={() => run("hotkey", { kind: "clear_hotkey_override", id })}
              >
                이 기기 덮어쓰기 지우기
              </button>
            </p>
          )}
          <SaveNote result={resultOf("hotkey")} />
        </Row>
        <Row label="동작 방식">
          <select
            aria-label="전용 단축키 동작 방식"
            value={profile.hotkey_mode}
            disabled={!profile.hotkey}
            onChange={(e) => run("hotkey_mode", { kind: "set_hotkey_mode", id, mode: e.target.value })}
          >
            {MODES.map((mode) => (
              <option key={mode} value={mode}>
                {modeLabel(mode)}
              </option>
            ))}
          </select>
          <SaveNote result={resultOf("hotkey_mode")} />
        </Row>
      </div>

      <h3>대상</h3>
      <TargetRows profile={profile} installed={installed} save={save} resultOf={resultOf} />

      <h3>받아쓰기</h3>
      <SttRows view={view} profile={profile} save={save} resultOf={resultOf} reread={reread} />

      <h3>정리</h3>
      <CleanupRows view={view} profile={profile} below={below} save={save} resultOf={resultOf} />

      <h3>출력</h3>
      <div className="form">
        <Row label="입력 방식">
          <select
            aria-label="입력 방식"
            value={profile.output_mode}
            onChange={(e) => run("output_mode", { kind: "set_output_mode", id, value: e.target.value })}
          >
            <option value="auto">바로 입력</option>
            <option value="preview">항상 미리보기</option>
            <option value="preview_on_change">바뀌었을 때만 미리보기</option>
          </select>
          <SaveNote result={resultOf("output_mode")} />
        </Row>
        <Row label="붙여넣은 뒤 Enter">
          <label className="check">
            <input
              type="checkbox"
              checked={profile.press_enter}
              onChange={(e) => run("press_enter", { kind: "set_press_enter", id, on: e.target.checked })}
            />
            <span>Enter 누르기</span>
          </label>
          <SaveNote result={resultOf("press_enter")} />
        </Row>
        <Row label="포커스가 바뀌었을 때">
          <select
            aria-label="포커스가 바뀌었을 때"
            value={profile.on_focus_change}
            onChange={(e) => run("focus", { kind: "set_on_focus_change", id, value: e.target.value })}
          >
            <option value="clipboard">클립보드에만 남기기</option>
            <option value="paste">그대로 붙여넣기</option>
          </select>
          <SaveNote result={resultOf("focus")} />
        </Row>
        <PasteKeysRow profile={profile} save={save} result={resultOf("paste_keys")} />
        <Row label="클립보드 복원">
          <select
            aria-label="클립보드 복원"
            value={profile.restore}
            onChange={(e) => run("restore", { kind: "set_restore", id, value: e.target.value })}
          >
            <option value="receipt">읽기 영수증을 받은 뒤</option>
            <option value="fixed_delay">고정 지연 뒤</option>
          </select>
          <SaveNote result={resultOf("restore")} />
        </Row>
      </div>

      <h3>표시</h3>
      <div className="form">
        <Row label="색">
          <input
            type="color"
            aria-label="녹음 알약 색"
            value={profile.color && /^#[0-9a-fA-F]{6}$/.test(profile.color) ? profile.color : "#7c5cff"}
            onChange={(e) => run("color", { kind: "set_color", id, color: e.target.value })}
          />
          {profile.color ? (
            <button type="button" className="secondary" onClick={() => run("color", { kind: "set_color", id, color: null })}>
              기본 색으로
            </button>
          ) : (
            <span className="hint">기본 색</span>
          )}
          <SaveNote result={resultOf("color")} />
        </Row>
        <TextRow
          label="아이콘"
          value={profile.icon}
          placeholder="이모지나 기호 한 글자"
          hint="비우면 아이콘 없이 보여요."
          onSave={(icon) => run("icon", { kind: "set_icon", id, icon })}
          result={resultOf("icon")}
        />
      </div>
    </div>
  );
}

function TextRow({
  label,
  value,
  placeholder,
  hint,
  onSave,
  result,
}: {
  label: string;
  value: string | null;
  placeholder?: string;
  hint?: string;
  onSave: (value: string) => void;
  result: SaveResult | null;
}) {
  const [draft, setDraft] = useDraft(value);
  return (
    <Row label={label}>
      <form
        className="inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          onSave(draft);
        }}
      >
        <input aria-label={label} placeholder={placeholder} value={draft} onChange={(e) => setDraft(e.target.value)} />
        <button type="submit" disabled={draft === (value ?? "")}>
          저장
        </button>
      </form>
      {hint && <p className="hint">{hint}</p>}
      <SaveNote result={result} />
    </Row>
  );
}

function TargetRows({
  profile,
  installed,
  save,
  resultOf,
}: {
  profile: ProfileView;
  installed: InstalledAppView[];
  save: Save;
  resultOf: (field: string) => SaveResult | null;
}) {
  const id = profile.id;
  const [typed, setTyped] = useState("");
  const [pattern, setPattern] = useState("");
  const choices = appChoices(installed, profile.macos_bundle);
  return (
    <div className="form">
      <Row label="앱">
        {profile.macos_bundle.length > 0 ? (
          <ul className="chips" aria-label="대상 앱">
            {profile.macos_bundle.map((bundle) => (
              <li key={bundle}>
                <span title={bundle}>{appLabel(bundle, installed)}</span>
                <button
                  type="button"
                  className="chip-remove"
                  aria-label={`${appLabel(bundle, installed)} 빼기`}
                  onClick={() => void save("apps", { kind: "remove_app", id, bundle_id: bundle })}
                >
                  ×
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <span className="none-text">앱을 고르지 않았어요</span>
        )}
        {choices.length > 0 && (
          <select
            aria-label="설치된 앱에서 더하기"
            value=""
            onChange={(e) => e.target.value && void save("apps", { kind: "add_app", id, bundle_id: e.target.value })}
          >
            <option value="">설치된 앱에서 더하기</option>
            {choices.map((app) => (
              <option key={app.bundle_id} value={app.bundle_id}>
                {app.name}
              </option>
            ))}
          </select>
        )}
        <form
          className="inline-form"
          onSubmit={(e) => {
            e.preventDefault();
            void save("apps", { kind: "add_app", id, bundle_id: typed }).then((r) => r.status === "saved" && setTyped(""));
          }}
        >
          <input
            aria-label="번들 ID 직접 입력"
            placeholder="번들 ID 직접 입력 (com.example.App)"
            spellCheck={false}
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
          />
          <button type="submit" disabled={!typed.trim()}>
            더하기
          </button>
        </form>
        {profile.windows_exe.length > 0 && (
          <p className="hint">Windows 실행 파일: {profile.windows_exe.join(", ")} (가져오기로 고쳐요)</p>
        )}
        <SaveNote result={resultOf("apps")} />
      </Row>
      <Row label="창 제목 정규식">
        {profile.window_title.length > 0 && (
          <ul className="chips" aria-label="창 제목 정규식">
            {profile.window_title.map((p, i) => (
              <li key={`${i}:${p}`}>
                <code>{p}</code>
                <button
                  type="button"
                  className="chip-remove"
                  aria-label={`정규식 ${i + 1} 빼기`}
                  onClick={() => void save("titles", { kind: "remove_window_title", id, pattern: p })}
                >
                  ×
                </button>
              </li>
            ))}
          </ul>
        )}
        <form
          className="inline-form"
          onSubmit={(e) => {
            e.preventDefault();
            void save("titles", { kind: "add_window_title", id, pattern }).then((r) => r.status === "saved" && setPattern(""));
          }}
        >
          <input
            aria-label="창 제목 정규식 더하기"
            placeholder="(?i)claude code"
            spellCheck={false}
            value={pattern}
            onChange={(e) => setPattern(e.target.value)}
          />
          <button type="submit" disabled={!pattern.trim()}>
            더하기
          </button>
        </form>
        <p className="hint">앱 조건 중 하나가 맞고, 정규식이 있으면 그것도 맞아야 해요. 앱 없이 정규식만 두면 모든 앱에서 창 제목만 봐요.</p>
        <SaveNote result={resultOf("titles")} />
      </Row>
    </div>
  );
}

function SttRows({
  view,
  profile,
  save,
  resultOf,
  reread,
}: {
  view: ScreenView;
  profile: ProfileView;
  save: Save;
  resultOf: (field: string) => SaveResult | null;
  reread: () => void;
}) {
  const id = profile.id;
  const catalog = view.stt.catalog;
  const value = profileModelValue(profile.stt, catalog);
  const language = profileLanguageChoice(profile.language);
  const [download, setDownload] = useState<string | null>(null);
  const [downloadError, setDownloadError] = useState<string | null>(null);
  useEffect(() => {
    const off = events.modelDownload.listen((e) => {
      const shown = downloadView(e.payload);
      setDownload(shown.text);
      if (e.payload.phase === "finished") reread();
    });
    return () => void off.then((f) => f());
  }, [reread]);
  const modelNote = profileModelNote(profile.stt);
  const transmission = speechTransmissionText(profile.stt.effective_mode, view.speech.remote);
  return (
    <div className="form">
      <Row label="STT 방식">
        <select
          aria-label="STT 방식"
          value={profileSpeechValue(profile.stt)}
          onChange={(e) =>
            void save("stt_mode", {
              kind: "set_stt_mode",
              id,
              mode: (e.target.value || null) as (typeof PROFILE_SPEECH_MODES)[number]["value"],
            })
          }
        >
          {PROFILE_SPEECH_MODES.map((m) => (
            <option key={m.label} value={m.value ?? ""}>
              {m.label}
            </option>
          ))}
        </select>
        {transmission && <p className="hint">{transmission}</p>}
        <SaveNote result={resultOf("stt_mode")} />
      </Row>
      <Row label="STT 모델">
        <div className={profileModelDimmed(profile.stt) ? "dimmed" : undefined}>
          <select
            aria-label="STT 모델"
            value={value}
            onChange={(e) => {
              if (e.target.value === PROFILE_MODEL_CUSTOM) return;
              void save("stt", { kind: "set_stt_model", id, model: e.target.value || null });
            }}
          >
            <option value={PROFILE_MODEL_FOLLOW}>기본 모델 따름</option>
            {catalog.map((m) => (
              <option key={m.id} value={m.id}>
                {m.name}
              </option>
            ))}
            {value === PROFILE_MODEL_CUSTOM && (
              <option value={PROFILE_MODEL_CUSTOM}>사용자 지정 ({profile.stt.provider})</option>
            )}
          </select>
        </div>
        {modelNote && <p className="hint">{modelNote}</p>}
        {profileModelNeedsDownload(profile.stt) && (
          <p className="hint">
            이 모델을 아직 받지 않았어요.{" "}
            <button
              type="button"
              className="secondary"
              onClick={() =>
                void commands.startProfileModelDownload(id).then((r) => {
                  setDownloadError(r.status === "error" ? commandErrorText(r.error) : null);
                })
              }
            >
              받기
            </button>
          </p>
        )}
        {download && <p className="hint">{download}</p>}
        {downloadError && <p className="tone-text tone-error">{downloadError}</p>}
        <SaveNote result={resultOf("stt")} />
      </Row>
      <Row label="언어">
        <select
          aria-label="받아쓸 언어"
          value={language ?? "other"}
          onChange={(e) => void save("language", { kind: "set_language", id, language: e.target.value as (typeof PROFILE_LANGUAGES)[number]["value"] })}
        >
          {PROFILE_LANGUAGES.map((l) => (
            <option key={l.value} value={l.value}>
              {l.label}
            </option>
          ))}
          {language == null && <option value="other">{profile.language.value}</option>}
        </select>
        <SaveNote result={resultOf("language")} />
      </Row>
    </div>
  );
}

function CleanupRows({
  view,
  profile,
  below,
  save,
  resultOf,
}: {
  view: ScreenView;
  profile: ProfileView;
  below: boolean | null;
  save: Save;
  resultOf: (field: string) => SaveResult | null;
}) {
  const id = profile.id;
  const effective = profileEffectiveMethod(profile.llm_method, view.llm.method);
  const [instructions, setInstructions] = useDraft(profile.instructions);
  const [words, setWords] = useDraft(String(profile.skip_llm_max_words));
  const style = profile.style ?? "minimal";
  const styles = view.profiles.styles.includes(style) ? view.profiles.styles : [...view.profiles.styles, style];
  return (
    <div className="form">
      <Row label="정리 방식">
        <ul className="choices" aria-label="프로필 정리 방식">
          {PROFILE_LLM_METHODS.map((m) => (
            <li key={m.value}>
              <label className="check">
                <input
                  type="radio"
                  name={`profile-llm-${id}`}
                  checked={profile.llm_method === m.value}
                  onChange={() => void save("llm_method", { kind: "set_llm_method", id, method: m.value })}
                />
                <span>{m.label}</span>
              </label>
            </li>
          ))}
          {profile.llm_method == null && (
            <li>
              <label className="check">
                <input type="radio" name={`profile-llm-${id}`} checked readOnly />
                <span>{profileLlmMethodLabel(null, profile.llm_chain)}</span>
              </label>
              <span className="hint">가져오기로 넣은 체인이에요. 위에서 고르기 전까지 그대로 둬요.</span>
            </li>
          )}
        </ul>
        {lowMemoryWarning(effective, below, localOnThisDevice(view.llm)) && (
          <p className="callout tone-warn">{LOW_MEMORY_TEXT}</p>
        )}
        {localTransmissionText(effective, view.llm) && <p className="hint">{localTransmissionText(effective, view.llm)}</p>}
        {apiTransmissionNotice(effective) && <p className="hint">{API_TRANSMISSION_TEXT}</p>}
        <SaveNote result={resultOf("llm_method")} />
      </Row>
      <Row label="스타일">
        <select
          aria-label="스타일"
          value={style}
          onChange={(e) => void save("style", { kind: "set_style", id, style: e.target.value })}
        >
          {styles.map((s) => (
            <option key={s} value={s}>
              {s}
            </option>
          ))}
        </select>
        {profile.style == null ? (
          <span className="hint">기본값</span>
        ) : (
          <button type="button" className="secondary" onClick={() => void save("style", { kind: "set_style", id, style: null })}>
            기본값으로
          </button>
        )}
        <SaveNote result={resultOf("style")} />
      </Row>
      <Row label="추가 지시문">
        <form
          className="stack-form"
          onSubmit={(e) => {
            e.preventDefault();
            void save("instructions", { kind: "set_instructions", id, text: instructions });
          }}
        >
          <textarea
            aria-label="추가 지시문"
            rows={3}
            value={instructions}
            placeholder="기본 정리 규칙 뒤에 덧붙여요. 비우면 지워요."
            onChange={(e) => setInstructions(e.target.value)}
          />
          <button type="submit" disabled={instructions === (profile.instructions ?? "")}>
            저장
          </button>
        </form>
        <SaveNote result={resultOf("instructions")} />
      </Row>
      <Row label="LLM 건너뛸 단어 수">
        <form
          className="inline-form"
          onSubmit={(e) => {
            e.preventDefault();
            const n = Number(words);
            if (Number.isInteger(n) && n >= 0) void save("words", { kind: "set_skip_llm_max_words", id, words: n });
          }}
        >
          <input
            type="number"
            min={0}
            step={1}
            aria-label="LLM 건너뛸 단어 수"
            value={words}
            onChange={(e) => setWords(e.target.value)}
          />
          <button type="submit" disabled={words === String(profile.skip_llm_max_words)}>
            저장
          </button>
          {profile.skip_llm_max_words_stored ? (
            <button
              type="button"
              className="secondary"
              onClick={() => void save("words", { kind: "set_skip_llm_max_words", id, words: null })}
            >
              기본값으로
            </button>
          ) : (
            <span className="hint">기본값</span>
          )}
        </form>
        <p className="hint">이 단어 수 이하로 말하면 LLM 정리를 건너뛰어요.</p>
        <SaveNote result={resultOf("words")} />
      </Row>
    </div>
  );
}

function PasteKeysRow({ profile, save, result }: { profile: ProfileView; save: Save; result: SaveResult | null }) {
  const id = profile.id;
  const [draft, setDraft] = useDraft(profile.paste_keys);
  return (
    <Row label="붙여넣기 키">
      <form
        className="inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          void save("paste_keys", { kind: "set_paste_keys", id, keys: draft });
        }}
      >
        <input
          aria-label="붙여넣기 키"
          placeholder={isMac ? "기본 (Cmd+V)" : "기본 (Ctrl+V)"}
          spellCheck={false}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
        />
        <button type="submit" disabled={!draft.trim() || draft.trim() === profile.paste_keys}>
          저장
        </button>
        {profile.paste_keys != null && (
          <button type="button" className="secondary" onClick={() => void save("paste_keys", { kind: "set_paste_keys", id, keys: null })}>
            기본으로
          </button>
        )}
      </form>
      <p className="hint">예: 터미널에서 ctrl+shift+v. 글자·숫자·space 하나와 수정 키만 써요.</p>
      <SaveNote result={result} />
    </Row>
  );
}
