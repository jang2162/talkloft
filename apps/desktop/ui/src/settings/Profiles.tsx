import {
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import {
  commands,
  events,
  type InstalledAppView,
  type ProfileEdit,
  type ProfileLanguage,
  type ProfileView,
  type ScreenView,
} from "../bindings";
import { commandErrorText, keyLabel, modeLabel } from "../format";
import { t } from "../i18n/index.ts";
import { DEFAULT_COLOR } from "../pill/view.ts";
import { KeycapRow } from "./HotkeyRecorder";
import { downloadView } from "./logic";
import { recordModeSplit } from "./prefsLogic";
import {
  altArrowMove,
  copyName,
  createdId,
  deleteAnnouncement,
  dialogErrors,
  dropSlot,
  dropTarget,
  moveAnnouncement,
  previewOrder,
  profileListLine,
  profileSummary,
  profileNameCommit,
  profileTextCommit,
  selectionAfterDelete,
  shadowedBy,
  shadowText,
  wordsCommit,
} from "./profilesLogic";
import {
  apiTransmissionText,
  apiTransmissionNotice,
  appChoices,
  appLabel,
  deleteConfirmText,
  hotkeyOverrideText,
  localOnThisDevice,
  localTransmissionText,
  lowMemoryText,
  lowMemoryWarning,
  profileLanguages,
  profileLlmMethods,
  PROFILE_MODEL_CUSTOM,
  PROFILE_MODEL_FOLLOW,
  profileOrderText,
  profileEffectiveMethod,
  profileLanguageChoice,
  profileLlmMethodLabel,
  profileSpeechModes,
  profileModelDimmed,
  profileModelNeedsDownload,
  profileModelNote,
  profileModelValue,
  profileName,
  profileRemoteOption,
  profileSpeechValue,
  remoteFieldsDimmed,
  sttDisclosureText,
} from "./screen";
import { Empty, ErrorState, isMac, Loading } from "./shared";
import { ConnectionCheck } from "./SpeechInput";
import { CommitInput, Group, Icon, IconButton, Row, RowNoteView, SavedCheck, Split, Switch, TabPanel, Tabs } from "./ui";
import { type RowResults, type SaveResult, useRowResults, useScreen } from "./useScreen";

type Save = (field: string, edit: ProfileEdit) => Promise<SaveResult>;

type ProfileTab = "target" | "dictation" | "cleanup" | "output";

const px = () => t().profiles;

function tabs(): { id: ProfileTab; label: string }[] {
  const text = px().tabs;
  return (["target", "dictation", "cleanup", "output"] as const).map((id) => ({ id, label: text[id] }));
}

/** 작은 창(「새로」·복제). 복제면 고른 프로필에서 시작한다. */
type DialogState = { copyFrom: ProfileView | null } | null;

/**
 * 「프로필」(config.md 「설정 화면: 프로필」, D-49, 화면 꼴은 D-68 「프로필」). 왼쪽은 우선순위 순 목록(끌기·`⌥↑`·`⌥↓`), 오른쪽은
 * 고른 프로필의 머리(색·이름·켜기·`⋯` 메뉴)와 한 줄 요약, 탭 넷(대상·받아쓰기·정리·출력)이다. 칸을 바꾸면 그 값 하나를 쓰기
 * 경로로 저장하고, 저장되면 칸 옆 체크 표시, 검증 오류면 칸 아래에 고정하고 저장하지 않는다.
 *
 * 설치된 앱 목록은 이 화면을 열 때 한 번 읽는다(로그에는 남기지 않는다).
 */
export function Profiles() {
  const { load, read, apply } = useScreen();
  const results = useRowResults();
  const [selected, setSelected] = useState<string | null>(null);
  const [tab, setTab] = useState<ProfileTab>("target");
  const [dialog, setDialog] = useState<DialogState>(null);
  // 목록에 넘길 포커스·알림(지운 뒤). `n` 이 바뀔 때마다 한 번 적용한다.
  const [notice, setNotice] = useState<ListNotice | null>(null);
  const [installed, setInstalled] = useState<InstalledAppView[]>([]);
  const [below, setBelow] = useState<boolean | null>(null);
  useEffect(() => {
    void commands.installedApps().then((r) => r.status === "ok" && setInstalled(r.data));
    void commands.llmMemoryBelowRecommended().then((r) => r.status === "ok" && setBelow(r.data));
  }, []);
  if (load.state === "loading") return <Loading label={px().loading} />;
  if (load.state === "error") return <ErrorState message={load.message} onRetry={read} />;
  const view = load.data;
  const profiles = view.profiles.profiles;
  const current = profiles.find((p) => p.id === selected) ?? profiles[0] ?? null;

  // 칸에 결과를 두지 않는 저장(작은 창)은 `field` 없이 부른다.
  const send = (edit: ProfileEdit) => commands.saveProfile(edit).then((r) => apply(r.status === "ok" ? r.data : r));
  const save: Save = (field, edit) =>
    send(edit).then((result) => {
      results.set(field, result);
      return result;
    });

  // 지우기: 저장되면 같은 자리의 다음(끝이면 앞) 프로필을 고르고 그 행 단추로 포커스를 옮겨 알린다. 머리·메뉴는 다른 프로필로
  // 다시 그려져 포커스를 돌려받을 단추가 사라지기 때문이다.
  const remove = (profile: ProfileView) =>
    void save("delete", { kind: "delete", id: profile.id }).then((result) => {
      if (result.status !== "saved") return;
      const next = selectionAfterDelete(
        profiles.map((p) => p.id),
        profile.id,
      );
      setSelected(next);
      setNotice((prev) => ({ focus: next, text: deleteAnnouncement(profileName(profile)), n: (prev?.n ?? 0) + 1 }));
    });

  // 「위로 올리기」(가림 경고): 저장되면 경고와 그 단추가 사라지므로, 옮겨진 프로필의 목록 행 단추로 포커스를 옮겨 새 자리를
  // 알린다(지우기와 같은 길).
  const moveUp = (profile: ProfileView, to: number) =>
    void save("order", { kind: "move_to", id: profile.id, to }).then((result) => {
      if (result.status !== "saved") return;
      setNotice((prev) => ({
        focus: profile.id,
        text: moveAnnouncement(profileName(profile), to, profiles.length),
        n: (prev?.n ?? 0) + 1,
      }));
    });

  return (
    <section className="profiles-screen">
      <div className="profiles">
        <ProfileList
          profiles={profiles}
          installed={installed}
          current={current}
          onSelect={setSelected}
          onNew={() => setDialog({ copyFrom: null })}
          save={save}
          results={results}
          notice={notice}
        />
        {current ? (
          <ProfileEditor
            key={current.id}
            view={view}
            profile={current}
            installed={installed}
            below={below}
            tab={tab}
            onTab={setTab}
            onCopy={() => setDialog({ copyFrom: current })}
            onDelete={() => remove(current)}
            onMoveUp={(to) => moveUp(current, to)}
            save={save}
            results={results}
            reread={read}
          />
        ) : (
          <Empty title={px().emptyTitle}>
            <p className="hint">{px().emptyHint}</p>
          </Empty>
        )}
      </div>
      {view.profiles.orphan_overrides.length > 0 && (
        <div className="callout tone-warn" role="status">
          <p>{px().orphan(view.profiles.orphan_overrides.join(", "))}</p>
          <div className="actions">
            {view.profiles.orphan_overrides.map((id) => (
              <button
                key={id}
                type="button"
                className="secondary"
                onClick={() => void save("orphan", { kind: "clear_hotkey_override", id })}
              >
                {px().clearOrphan(id)}
              </button>
            ))}
          </div>
          {results.note("orphan") && <RowNoteView note={results.note("orphan")!} />}
        </div>
      )}
      <CreateDialog
        state={dialog}
        onClose={() => setDialog(null)}
        onCreate={(edit) =>
          send(edit).then((result) => {
            if (result.status === "saved") {
              const made = createdId(
                profiles.map((p) => p.id),
                result.view.profiles.profiles.map((p) => p.id),
              );
              if (made) setSelected(made);
              setDialog(null);
            }
            return result;
          })
        }
      />
    </section>
  );
}

// --- 목록 ---------------------------------------------------------------------------------------

/** 목록 밖에서 일어난 일(지우기)의 포커스 자리(`null` 이면 「새로」)와 알림 문장. */
type ListNotice = { focus: string | null; text: string; n: number };

/** 끄는 중인 행. `slot` 은 놓일 틈, `mids` 는 끌기를 시작할 때 잰 행마다의 세로 가운데다(원래 순서 기준). */
type Drag = { id: string; from: number; slot: number; mids: number[]; pointer: number };

function ProfileList({
  profiles,
  installed,
  current,
  onSelect,
  onNew,
  save,
  results,
  notice,
}: {
  profiles: ProfileView[];
  installed: InstalledAppView[];
  current: ProfileView | null;
  onSelect: (id: string) => void;
  onNew: () => void;
  save: Save;
  results: RowResults;
  notice: ListNotice | null;
}) {
  const [drag, setDrag] = useState<Drag | null>(null);
  const [announce, setAnnounce] = useState("");
  const newButton = useRef<HTMLButtonElement>(null);
  const noticeN = notice?.n;
  useEffect(() => {
    if (!notice) return;
    setAnnounce(notice.text);
    (notice.focus != null ? picks.current.get(notice.focus) : newButton.current)?.focus();
    // 알림 하나마다 한 번만 적용한다.
  }, [noticeN]);
  const rows = useRef(new Map<string, HTMLLIElement | null>());
  const picks = useRef(new Map<string, HTMLButtonElement | null>());
  // 키보드로 옮긴 행에 포커스를 돌려준다(순서가 바뀌면 행이 DOM 에서 옮겨 가며 포커스를 잃을 수 있다).
  const refocus = useRef<string | null>(null);
  const hint = useId();
  useEffect(() => {
    if (refocus.current == null) return;
    picks.current.get(refocus.current)?.focus();
    refocus.current = null;
  });

  const shown = drag ? previewOrder(profiles, drag.from, dropTarget(drag.from, drag.slot)) : profiles;

  const moved = (profile: ProfileView, to: number) => (result: SaveResult) => {
    if (result.status === "saved") setAnnounce(moveAnnouncement(profileName(profile), to, profiles.length));
  };

  const startDrag = (e: ReactPointerEvent, profile: ProfileView, from: number) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const mids = profiles.map((p) => {
      const rect = rows.current.get(p.id)?.getBoundingClientRect();
      return rect ? rect.top + rect.height / 2 : 0;
    });
    setDrag({ id: profile.id, from, slot: from, mids, pointer: e.pointerId });
  };
  // 끄는 동안의 움직임·놓기는 창에서 받는다 — 보이는 순서가 바뀌며 행이 DOM 에서 옮겨 가면 손잡이의 포인터 잡기가 풀린다.
  // 놓을 때 한 번만 쓴다(끄는 중간 자리는 화면에만 보인다). 제자리거나 `Esc` 면 쓰지 않는다.
  const dragRef = useRef<Drag | null>(null);
  dragRef.current = drag;
  const dragging = drag != null;
  useEffect(() => {
    if (!dragging) return;
    const mine = (e: PointerEvent) => dragRef.current != null && e.pointerId === dragRef.current.pointer;
    const onMove = (e: PointerEvent) => {
      const current = dragRef.current;
      if (!current || !mine(e)) return;
      const slot = dropSlot(e.clientY, current.mids);
      if (slot !== current.slot) setDrag({ ...current, slot });
    };
    const onEnd = (cancelled: boolean) => (e: PointerEvent) => {
      const current = dragRef.current;
      if (!current || !mine(e)) return;
      setDrag(null);
      const to = dropTarget(current.from, current.slot);
      const profile = profiles[current.from];
      if (cancelled || to === current.from || !profile) return;
      void save("order", { kind: "move_to", id: profile.id, to }).then(moved(profile, to));
    };
    const onUp = onEnd(false);
    const onCancel = onEnd(true);
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setDrag(null);
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onCancel);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onCancel);
      window.removeEventListener("keydown", onKey);
    };
  });

  return (
    <div className="profile-list">
      <div className="profile-list-head">
        <h1>{px().title}</h1>
        <button ref={newButton} type="button" className="profile-new" onClick={onNew}>
          <Icon name="plus" />
          {px().list.new}
        </button>
      </div>
      <p className="profile-order-label" id={hint}>
        {px().list.order}
        <span className="visually-hidden">{px().list.orderHidden(profileOrderText())}</span>
      </p>
      {profiles.length > 0 && (
        <ol className={drag ? "profile-rows group dragging" : "profile-rows group"} aria-label={px().list.label}>
          {shown.map((p) => {
            const index = profiles.indexOf(p);
            return (
              <li
                key={p.id}
                ref={(el) => {
                  rows.current.set(p.id, el);
                }}
                className={[
                  p.id === current?.id ? "current" : "",
                  p.enabled ? "" : "off",
                  drag?.id === p.id ? "lifted" : "",
                ]
                  .filter(Boolean)
                  .join(" ")}
              >
                <span
                  className="profile-grip"
                  aria-hidden="true"
                  title={px().list.grip}
                  onPointerDown={(e) => startDrag(e, p, index)}
                >
                  <Icon name="grip" />
                </span>
                <button
                  type="button"
                  className="profile-pick"
                  ref={(el) => {
                    picks.current.set(p.id, el);
                  }}
                  aria-current={p.id === current?.id}
                  aria-describedby={hint}
                  onClick={() => onSelect(p.id)}
                  onKeyDown={(e) => {
                    const where = altArrowMove(e, index, profiles.length);
                    if (where == null) return;
                    e.preventDefault();
                    const to = where === "up" ? index - 1 : index + 1;
                    refocus.current = p.id;
                    void save("order", { kind: "move", id: p.id, up: where === "up" }).then(moved(p, to));
                  }}
                >
                  <ColorDot color={p.color} off={!p.enabled} />
                  <span className="profile-pick-text">
                    <b>{profileName(p)}</b>
                    <small>{profileListLine(p, installed, isMac)}</small>
                  </span>
                </button>
              </li>
            );
          })}
        </ol>
      )}
      <p className="visually-hidden" role="status">
        {announce}
      </p>
      {results.note("order") && <RowNoteView note={results.note("order")!} />}
    </div>
  );
}

/** 프로필 색 점. 꺼진 프로필은 속 빈 점이다(「꺼짐」 글자가 뜻을 전하고 점은 눈에만). */
function ColorDot({ color, off }: { color: string | null; off?: boolean }) {
  return (
    <span
      className={off ? "profile-dot off" : "profile-dot"}
      style={off ? undefined : { background: color ?? DEFAULT_COLOR }}
      aria-hidden="true"
    />
  );
}

// --- 편집 ---------------------------------------------------------------------------------------

function ProfileEditor({
  view,
  profile,
  installed,
  below,
  tab,
  onTab,
  onCopy,
  onDelete,
  onMoveUp,
  save,
  results,
  reread,
}: {
  view: ScreenView;
  profile: ProfileView;
  installed: InstalledAppView[];
  below: boolean | null;
  tab: ProfileTab;
  onTab: (tab: ProfileTab) => void;
  onCopy: () => void;
  onDelete: () => void;
  /** 이 프로필을 목록 자리 `to` 로 옮긴다(가림 경고의 「위로 올리기」). */
  onMoveUp: (to: number) => void;
  save: Save;
  results: RowResults;
  reread: () => void;
}) {
  const summary = profileSummary(profile, installed, isMac);
  return (
    <div className="profile-editor">
      <ProfileHead profile={profile} onCopy={onCopy} onDelete={onDelete} save={save} results={results} />
      <p className="profile-summary">
        {summary.map((piece, i) =>
          piece.kind === "apps" ? (
            <b key={i}>{piece.text}</b>
          ) : piece.kind === "keys" ? (
            <kbd key={i}>{piece.text}</kbd>
          ) : (
            <span key={i}>{piece.text}</span>
          ),
        )}
      </p>
      <Tabs tabs={tabs()} current={tab} onChange={onTab} label={px().tabsLabel(profileName(profile))} idPrefix="profile" />
      <TabPanel idPrefix="profile" id={tab}>
        {tab === "target" && (
          <TargetTab
            profiles={view.profiles.profiles}
            profile={profile}
            installed={installed}
            save={save}
            results={results}
            onMoveUp={onMoveUp}
          />
        )}
        {tab === "dictation" && <DictationTab view={view} profile={profile} save={save} results={results} reread={reread} />}
        {tab === "cleanup" && <CleanupTab view={view} profile={profile} below={below} save={save} results={results} />}
        {tab === "output" && <OutputTab profile={profile} save={save} results={results} />}
      </TabPanel>
    </div>
  );
}

/**
 * 편집 머리: 색·이름·`id`·켜기 스위치·`⋯` 메뉴(D-68 「프로필」). 색은 고르는 창을 닫을 때(`change`) 한 번 쓴다 — React 의
 * `onChange` 는 끄는 동안 값마다 불려 지나가는 색이 차례로 설정 DB에 쓰인다.
 */
function ProfileHead({
  profile,
  onCopy,
  onDelete,
  save,
  results,
}: {
  profile: ProfileView;
  onCopy: () => void;
  onDelete: () => void;
  save: Save;
  results: RowResults;
}) {
  const id = profile.id;
  const color = useRef<HTMLInputElement>(null);
  const stored = profile.color && /^#[0-9a-fA-F]{6}$/.test(profile.color) ? profile.color : DEFAULT_COLOR;
  const [shownColor, setShownColor] = useState(stored);
  useEffect(() => setShownColor(stored), [stored]);
  useEffect(() => {
    const input = color.current;
    if (!input) return;
    const onChange = () => {
      if (input.value.toLowerCase() !== (profile.color ?? "").toLowerCase()) {
        void save("color", { kind: "set_color", id, color: input.value });
      }
    };
    input.addEventListener("change", onChange);
    return () => input.removeEventListener("change", onChange);
  }, [id, profile.color, save]);
  const notes = ["color", "name", "enabled", "default", "icon", "delete"]
    .map((field) => results.note(field))
    .filter((note) => note != null);
  return (
    <div className="profile-head-block">
      <div className="profile-head">
        <label className="profile-color" style={{ background: shownColor }} title={px().head.color}>
          <input
            ref={color}
            type="color"
            aria-label={px().head.color}
            value={shownColor}
            onChange={(e) => setShownColor(e.target.value)}
          />
        </label>
        <div className="profile-title">
          <CommitInput
            className="profile-name"
            aria-label={px().head.name}
            placeholder={id}
            value={profileName(profile)}
            onCommit={(draft) => {
              const name = profileNameCommit(draft, profile);
              if (name != null) void save("name", { kind: "set_name", id, name });
            }}
          />
          <code className="profile-id" title={px().head.idTitle}>
            {id}
          </code>
        </div>
        <SavedMark results={results} fields={["name", "color", "enabled", "default", "icon"]} />
        <Switch
          checked={profile.enabled}
          label={profile.enabled ? px().head.on : px().head.off}
          onChange={(enabled) => void save("enabled", { kind: "set_enabled", id, enabled })}
        />
        <ProfileMenu profile={profile} onCopy={onCopy} onDelete={onDelete} save={save} />
      </div>
      {notes.map((note, i) => (
        <RowNoteView key={i} note={note} />
      ))}
    </div>
  );
}

/** 머리 칸들의 저장 체크 표시 하나(머리는 줄이 아니라 여러 칸이 한 줄에 선다). */
function SavedMark({ results, fields }: { results: RowResults; fields: string[] }) {
  return <SavedCheck at={fields.map((f) => results.saved(f)).find((n) => n != null) ?? null} />;
}

/**
 * `⋯` 메뉴: 복제, 기본 프로필로(또는 해제), 아이콘, 기본 색으로, 지우기. 지우기는 메뉴 안에서 확인 문구(D-49 그대로)가 든 확인
 * 단계까지 간다(처음 포커스는 「그만두기」 — 습관적인 `Enter` 한 번으로 지워지지 않게). `Esc`·바깥을 누르거나 `Tab` 으로
 * 포커스가 메뉴 밖으로 나가면 닫고, 위아래 화살표로 항목을 옮긴다. 아이콘 칸은 닫히기 전에 고친 값을 저장한다(칸을 떠날 때
 * 저장).
 */
function ProfileMenu({
  profile,
  onCopy,
  onDelete,
  save,
}: {
  profile: ProfileView;
  onCopy: () => void;
  onDelete: () => void;
  save: Save;
}) {
  const id = profile.id;
  const [open, setOpen] = useState(false);
  const [step, setStep] = useState<"menu" | "icon" | "delete">("menu");
  const box = useRef<HTMLDivElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const menu = useId();
  const close = (focus = true) => {
    setOpen(false);
    setStep("menu");
    if (focus) toggle.current?.focus();
  };
  useEffect(() => {
    if (!open) return;
    const onDown = (e: PointerEvent) => {
      if (box.current?.contains(e.target as Node)) return;
      // 칸을 떼어 내기 전에 포커스를 풀어 아이콘 칸의 `onBlur`(저장)가 먼저 돌게 한다.
      const active = document.activeElement;
      if (active instanceof HTMLElement && box.current?.contains(active)) active.blur();
      close(false);
    };
    window.addEventListener("pointerdown", onDown);
    // 열면 첫 항목에 포커스를 둔다.
    box.current?.querySelector<HTMLElement>("[role=menuitem], [data-autofocus]")?.focus();
    return () => window.removeEventListener("pointerdown", onDown);
  }, [open, step]);
  const onKeyDown = (e: ReactKeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      close();
      return;
    }
    if (step !== "menu" || (e.key !== "ArrowDown" && e.key !== "ArrowUp")) return;
    const items = [...(box.current?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    const next = (at + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
    e.preventDefault();
    items[next]?.focus();
  };
  const run = (edit: ProfileEdit, field: string) => {
    close();
    void save(field, edit);
  };
  return (
    <div
      className="menu-box"
      ref={box}
      onKeyDown={onKeyDown}
      onBlur={(e) => {
        // `Tab` 으로 메뉴 밖의 요소로 나가면 닫는다. 단계가 바뀌며 포커스 요소가 떨어질 때(받는 쪽 없음)는 닫지 않는다.
        const to = e.relatedTarget;
        if (open && to instanceof Node && !e.currentTarget.contains(to)) close(false);
      }}
    >
      <button
        ref={toggle}
        type="button"
        className="icon-button"
        aria-label={px().head.more}
        title={px().head.moreTitle}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menu : undefined}
        onClick={() => (open ? close() : setOpen(true))}
      >
        <Icon name="more" />
      </button>
      {open && step === "menu" && (
        <div className="menu" role="menu" id={menu} aria-label={px().head.menu}>
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              close(false);
              onCopy();
            }}
          >
            <Icon name="copy" />
            {px().head.copy}
          </button>
          {profile.is_default ? (
            <button type="button" role="menuitem" onClick={() => run({ kind: "clear_default" }, "default")}>
              <Icon name="x" />
              {px().head.clearDefault}
            </button>
          ) : (
            <button type="button" role="menuitem" onClick={() => run({ kind: "make_default", id }, "default")}>
              <Icon name="check" />
              {px().head.makeDefault}
            </button>
          )}
          <button type="button" role="menuitem" onClick={() => setStep("icon")}>
            <Icon name="pen" />
            {px().head.icon(profile.icon)}
          </button>
          {profile.color && (
            <button type="button" role="menuitem" onClick={() => run({ kind: "set_color", id, color: null }, "color")}>
              <Icon name="reset" />
              {px().head.defaultColor}
            </button>
          )}
          <button type="button" role="menuitem" className="danger" onClick={() => setStep("delete")}>
            <Icon name="x" />
            {px().head.delete}
          </button>
        </div>
      )}
      {open && step === "icon" && (
        <div className="menu menu-form" id={menu} role="group" aria-label={px().head.iconMenu}>
          <label className="menu-field">
            <span>{px().head.iconLabel}</span>
            <CommitInput
              data-autofocus
              aria-label={px().head.iconMenu}
              placeholder={px().head.iconPlaceholder}
              value={profile.icon}
              onCommit={(draft) => {
                const icon = profileTextCommit(draft, profile.icon);
                if (icon == null) return;
                // `Enter` 면 `⋯` 로 포커스를 돌려주고, 칸을 떠나 저장할 때는 포커스가 이미 간 곳을 건드리지 않는다.
                const entered = document.activeElement instanceof HTMLInputElement && box.current?.contains(document.activeElement);
                close(Boolean(entered));
                void save("icon", { kind: "set_icon", id, icon: icon || null });
              }}
            />
          </label>
          <p className="hint">{px().head.iconHint}</p>
        </div>
      )}
      {open && step === "delete" && (
        <div className="menu menu-form" id={menu} role="alertdialog" aria-label={px().head.deleteMenu}>
          <p>{deleteConfirmText(profile)}</p>
          <div className="actions">
            <button
              type="button"
              className="danger"
              onClick={() => {
                close(false);
                onDelete();
              }}
            >
              {px().head.deleteConfirm}
            </button>
            <button type="button" className="secondary" data-autofocus onClick={() => setStep("menu")}>
              {px().head.cancel}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

// --- 탭: 대상 -------------------------------------------------------------------------------------

function TargetTab({
  profiles,
  profile,
  installed,
  save,
  results,
  onMoveUp,
}: {
  profiles: ProfileView[];
  profile: ProfileView;
  installed: InstalledAppView[];
  save: Save;
  results: RowResults;
  onMoveUp: (to: number) => void;
}) {
  const id = profile.id;
  const [typed, setTyped] = useState("");
  const [pattern, setPattern] = useState("");
  const choices = appChoices(installed, profile.macos_bundle);
  const addApp = (bundle: string) =>
    void save("apps", { kind: "add_app", id, bundle_id: bundle }).then((r) => r.status === "saved" && setTyped(""));
  const addPattern = () =>
    void save("titles", { kind: "add_window_title", id, pattern }).then((r) => r.status === "saved" && setPattern(""));
  const shadows = shadowedBy(profiles, id);
  return (
    <>
      {shadows.length > 0 && (
        <div className="callout tone-warn" role="status">
          {shadows.map((shadow) => (
            <p key={shadow.id}>{shadowText(shadow, profile, profiles, installed)}</p>
          ))}
          <div className="actions">
            {/* 가장 위의 가리는 프로필 자리로 옮긴다. 새 프로필을 저절로 위에 두지 않는다 — 매칭 순서는 사용자가 정한다. */}
            <button
              type="button"
              className="secondary"
              onClick={() => onMoveUp(shadows[0].index)}
            >
              {px().target.moveAbove(profileName(profiles[shadows[0].index]))}
            </button>
          </div>
        </div>
      )}
      <Group title={px().target.apps}>
        {profile.macos_bundle.map((bundle) => (
          <div key={bundle} className="row app-row">
            <Icon name="app" className="app-icon" />
            <div className="row-label">
              <span className="row-name">{appLabel(bundle, installed)}</span>
              <small>{bundle}</small>
            </div>
            <IconButton
              icon="x"
              label={px().target.removeApp(appLabel(bundle, installed))}
              onClick={() => void save("apps", { kind: "remove_app", id, bundle_id: bundle })}
            />
          </div>
        ))}
        <Row
          label={
            <span className="add-label">
              <Icon name="plus" />
              {px().target.addApp}
            </span>
          }
          saved={results.saved("apps")}
          note={results.note("apps")}
          below={
            (profile.windows_exe.length > 0 || profile.android_package.length > 0) && (
              <>
                {profile.windows_exe.length > 0 && (
                  <p className="hint">{px().target.windowsExe(profile.windows_exe.join(", "))}</p>
                )}
                {profile.android_package.length > 0 && (
                  <p className="hint">{px().target.androidPackage(profile.android_package.join(", "))}</p>
                )}
              </>
            )
          }
        >
          {choices.length > 0 && (
            <select aria-label={px().target.fromInstalled} value="" onChange={(e) => e.target.value && addApp(e.target.value)}>
              <option value="">{px().target.installed}</option>
              {choices.map((app) => (
                <option key={app.bundle_id} value={app.bundle_id}>
                  {app.name}
                </option>
              ))}
            </select>
          )}
          <input
            type="text"
            aria-label={px().target.bundle}
            placeholder={px().target.bundlePlaceholder}
            spellCheck={false}
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && typed.trim()) {
                e.preventDefault();
                addApp(typed);
              }
            }}
          />
        </Row>
      </Group>

      <Group title={px().target.titles} hint={px().target.titlesHint}>
        {profile.window_title.map((p, i) => (
          <div key={`${i}:${p}`} className="row app-row">
            <code className="row-label">{p}</code>
            <IconButton
              icon="x"
              label={px().target.removeTitle(i + 1)}
              onClick={() => void save("titles", { kind: "remove_window_title", id, pattern: p })}
            />
          </div>
        ))}
        <Row
          label={px().target.addTitle}
          hint={px().target.addTitleHint}
          saved={results.saved("titles")}
          note={results.note("titles")}
        >
          <input
            type="text"
            aria-label={px().target.titleInput}
            placeholder={px().target.titlePlaceholder}
            spellCheck={false}
            value={pattern}
            onChange={(e) => setPattern(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && pattern.trim()) {
                e.preventDefault();
                addPattern();
              }
            }}
          />
        </Row>
      </Group>

      <Group title={px().target.hotkey}>
        <KeycapRow
          label={px().target.hotkeyLabel}
          hint={px().target.hotkeyHint}
          shown={profile.hotkey ? keyLabel(profile.hotkey, isMac) : null}
          spoken={profile.hotkey ? keyLabel(profile.hotkey, isMac) : px().target.none}
          empty={
            <>
              <Icon name="plus" />
              {px().target.setHotkey}
            </>
          }
          saved={results.saved("hotkey")}
          note={results.note("hotkey")}
          below={
            profile.hotkey_override && (
              <div className="row-error tone-text tone-warn">
                {hotkeyOverrideText(profile.hotkey_override, isMac)}{" "}
                <button
                  type="button"
                  className="button-link"
                  onClick={() => void save("hotkey", { kind: "clear_hotkey_override", id })}
                >
                  {px().target.clearOverride}
                </button>
              </div>
            )
          }
          onKeys={(keys) => save("hotkey", { kind: "set_hotkey", id, keys }).then(() => undefined)}
          onRemove={() => save("hotkey", { kind: "no_hotkey", id }).then(() => undefined)}
          removeLabel={px().target.removeHotkey(profileName(profile))}
        />
        <Row
          label={px().target.mode}
          hint={profile.hotkey ? modeLabel(profile.hotkey_mode) : px().target.modeHint}
          dimmed={!profile.hotkey}
          saved={results.saved("hotkey_mode")}
          note={results.note("hotkey_mode")}
        >
          {profile.hotkey && (
            <Split
              label={px().target.modeLabel}
              options={recordModeSplit()}
              value={profile.hotkey_mode}
              onChange={(mode) => void save("hotkey_mode", { kind: "set_hotkey_mode", id, mode })}
            />
          )}
        </Row>
      </Group>
    </>
  );
}

// --- 탭: 받아쓰기 ---------------------------------------------------------------------------------

/** 분할 버튼은 문자열 값만 받으므로 「기본 방식 따름」(`null`)을 이 값으로 둔다. */
const FOLLOW = "follow";

/** 프로필 「처리 방식」(D-74, `pipeline.mode`). 통합 처리는 사람이 고를 때만 쓴다(규칙 6). */
export function PipelineModeRow({ profile, save, results }: { profile: ProfileView; save: Save; results: RowResults }) {
  const id = profile.id;
  return (
    <Row
      label={px().speech.pipeline}
      hint={profile.pipeline_steps_here ? px().speech.pipelineStepsHere : px().speech.pipelineHint}
      saved={results.saved("pipeline_mode")}
      note={results.note("pipeline_mode")}
    >
      <Split
        label={px().speech.pipeline}
        options={(["follow", "steps", "integrated"] as const).map((value) => ({
          value,
          label: px().speech.pipelineModes[value],
        }))}
        value={profile.pipeline ?? "follow"}
        onChange={(next) =>
          // 통합 처리는 사람이 고를 때만 쓴다(규칙 6). 쓰는 릴레이가 없으면 셸이 거절한다(`no_relay`).
          void save("pipeline_mode", { kind: "set_pipeline_mode", id, mode: next === "follow" ? null : next })
        }
      />
    </Row>
  );
}

function DictationTab({
  view,
  profile,
  save,
  results,
  reread,
}: {
  view: ScreenView;
  profile: ProfileView;
  save: Save;
  results: RowResults;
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
  // 이 프로필의 방식·원격·선택 텍스트 맥락으로 판정한 전송 표시(host `SttDisclosure`, D-73).
  const transmission = sttDisclosureText(profile.stt.disclosure);
  const speech = profileSpeechValue(profile.stt) || FOLLOW;
  return (
    <Group title={px().speech.title}>
      <PipelineModeRow profile={profile} save={save} results={results} />
      <Row
        label={px().speech.mode}
        hint={transmission}
        saved={results.saved("stt_mode")}
        note={results.note("stt_mode")}
      >
        <Split
          label={px().speech.mode}
          options={profileSpeechModes().map((m) => ({ value: m.value ?? FOLLOW, label: m.label }))}
          value={speech}
          onChange={(next) =>
            void save("stt_mode", {
              kind: "set_stt_mode",
              id,
              mode: next === FOLLOW ? null : (next as NonNullable<ReturnType<typeof profileSpeechModes>[number]["value"]>),
            })
          }
        />
      </Row>
      <ProfileRemoteRow view={view} profile={profile} save={save} results={results} />
      <Row
        label={px().speech.model}
        hint={modelNote}
        dimmed={profileModelDimmed(profile.stt)}
        saved={results.saved("stt")}
        note={results.note("stt")}
        below={
          <>
            {profileModelNeedsDownload(profile.stt) && (
              <div className="row-error hint">
                {px().speech.notDownloaded}{" "}
                <button
                  type="button"
                  className="secondary"
                  onClick={() =>
                    void commands.startProfileModelDownload(id).then((r) => {
                      setDownloadError(r.status === "error" ? commandErrorText(r.error) : null);
                    })
                  }
                >
                  {px().speech.download}
                </button>
              </div>
            )}
            {download && <div className="row-error hint">{download}</div>}
            {downloadError && <div className="row-error tone-text tone-error">{downloadError}</div>}
          </>
        }
      >
        <select
          aria-label={px().speech.model}
          value={value}
          onChange={(e) => {
            if (e.target.value === PROFILE_MODEL_CUSTOM) return;
            void save("stt", { kind: "set_stt_model", id, model: e.target.value || null });
          }}
        >
          <option value={PROFILE_MODEL_FOLLOW}>{px().speech.followModel}</option>
          {catalog.map((m) => (
            <option key={m.id} value={m.id}>
              {m.name}
            </option>
          ))}
          {value === PROFILE_MODEL_CUSTOM && <option value={PROFILE_MODEL_CUSTOM}>{px().speech.customModel(profile.stt.provider ?? "")}</option>}
        </select>
      </Row>
      <Row
        label={px().speech.language}
        hint={language == null ? px().speech.importedLanguage(profile.language.value ?? "") : undefined}
        saved={results.saved("language")}
        note={results.note("language")}
      >
        <Split
          label={px().speech.language}
          options={profileLanguages()}
          // 가져오기로 넣은 다른 언어면 아무 칸도 고르지 않은 채 둔다(고르기 전까지 그대로).
          value={language ?? ("other" as ProfileLanguage)}
          onChange={(next) => void save("language", { kind: "set_language", id, language: next })}
        />
      </Row>
    </Group>
  );
}

/**
 * 원격 서버 칸(config.md 「설정 화면: 프로필」, D-73): 「기본 따름」(프로필 `stt.remote` 를 지운다) 또는 원격 종류 제공자 하나.
 * 제공자를 만들지 않는다(기본 설정 「음성 인식」 탭이 만든다). 방식이 원격을 쓰지 않으면 흐리게 두고 값은 남긴다. 연결 확인은
 * 이 프로필이 쓰는 원격(자기 원격, 없으면 기기 원격)으로 보낸다.
 */
function ProfileRemoteRow({
  view,
  profile,
  save,
  results,
}: {
  view: ScreenView;
  profile: ProfileView;
  save: Save;
  results: RowResults;
}) {
  const id = profile.id;
  const remotes = view.speech.remotes;
  const value = profile.stt.remote ?? FOLLOW;
  const listed = remotes.some((r) => r.id === value);
  // 이 프로필이 쓰는 원격: 자기 원격, 없으면 기기 `stt.remote`(클라우드거나 내 서버).
  const target = profile.stt.remote ?? view.speech.cloud?.id ?? view.speech.remote?.id ?? null;
  const kind = remotes.find((r) => r.id === target)?.kind;
  return (
    <Row
      label={px().speech.remote}
      hint={remotes.length === 0 ? px().speech.remoteHint : undefined}
      dimmed={remoteFieldsDimmed(profile.stt.effective_mode)}
      saved={results.saved("stt_remote")}
      note={results.note("stt_remote")}
      below={
        target != null && (
          <ConnectionCheck remote={profile.stt.remote} keyName={null} cloud={kind != null && kind !== "own_server"} />
        )
      }
    >
      <select
        aria-label={px().speech.remote}
        value={value}
        onChange={(e) =>
          void save("stt_remote", { kind: "set_stt_remote", id, remote: e.target.value === FOLLOW ? null : e.target.value })
        }
      >
        <option value={FOLLOW}>{px().speech.followRemote}</option>
        {remotes.map((r) => (
          <option key={r.id} value={r.id}>
            {profileRemoteOption(r)}
          </option>
        ))}
        {value !== FOLLOW && !listed && <option value={value}>{value}</option>}
      </select>
    </Row>
  );
}

// --- 탭: 정리 -------------------------------------------------------------------------------------

function CleanupTab({
  view,
  profile,
  below,
  save,
  results,
}: {
  view: ScreenView;
  profile: ProfileView;
  below: boolean | null;
  save: Save;
  results: RowResults;
}) {
  const id = profile.id;
  const effective = profileEffectiveMethod(profile.llm_method, view.llm.method);
  const style = profile.style ?? "minimal";
  const styles = view.profiles.styles.includes(style) ? view.profiles.styles : [...view.profiles.styles, style];
  const [wordsError, setWordsError] = useState<string | null>(null);
  const localText = localTransmissionText(effective, view.llm);
  return (
    <Group title={px().cleanup.title}>
      <Row
        label={px().cleanup.method}
        hint={profile.llm_method == null ? px().cleanup.customHint : undefined}
        saved={results.saved("llm_method")}
        note={results.note("llm_method")}
        below={
          <>
            {lowMemoryWarning(effective, below, localOnThisDevice(view.llm)) && (
              <div className="row-error tone-text tone-warn">{lowMemoryText()}</div>
            )}
            {localText && <div className="row-error hint">{localText}</div>}
            {apiTransmissionNotice(effective) && <div className="row-error hint">{apiTransmissionText()}</div>}
          </>
        }
      >
        <select
          aria-label={px().cleanup.methodLabel}
          value={profile.llm_method ?? PROFILE_MODEL_CUSTOM}
          onChange={(e) => {
            const method = profileLlmMethods().find((m) => m.value === e.target.value)?.value;
            if (method) void save("llm_method", { kind: "set_llm_method", id, method });
          }}
        >
          {profileLlmMethods().map((m) => (
            <option key={m.value} value={m.value}>
              {m.label}
            </option>
          ))}
          {profile.llm_method == null && (
            <option value={PROFILE_MODEL_CUSTOM}>{profileLlmMethodLabel(null, profile.llm_chain)}</option>
          )}
        </select>
      </Row>
      <Row
        label={px().cleanup.style}
        saved={results.saved("style")}
        note={results.note("style")}
        changed={{
          origin: profile.style == null ? "default" : "stored",
          onReset: () => void save("style", { kind: "set_style", id, style: null }),
          field: px().cleanup.style,
        }}
      >
        <select aria-label={px().cleanup.style} value={style} onChange={(e) => void save("style", { kind: "set_style", id, style: e.target.value })}>
          {styles.map((s) => (
            <option key={s} value={s}>
              {s}
            </option>
          ))}
        </select>
      </Row>
      <InstructionsRow profile={profile} save={save} results={results} />
      <Row
        label={px().cleanup.skip}
        hint={px().cleanup.skipHint}
        saved={results.saved("words")}
        note={wordsError ? { text: wordsError, tone: "error", details: [] } : results.note("words")}
        changed={{
          origin: profile.skip_llm_max_words_stored ? "stored" : "default",
          onReset: () => void save("words", { kind: "set_skip_llm_max_words", id, words: null }),
          field: px().cleanup.skip,
        }}
      >
        <CommitInput
          className="number-input"
          inputMode="numeric"
          aria-label={px().cleanup.skip}
          value={String(profile.skip_llm_max_words)}
          onCommit={(draft) => {
            const next = wordsCommit(draft, profile.skip_llm_max_words);
            setWordsError(next && "error" in next ? next.error : null);
            if (next && "words" in next) void save("words", { kind: "set_skip_llm_max_words", id, words: next.words });
          }}
        />
      </Row>
    </Group>
  );
}

/** 추가 지시문: 여러 줄이라 `Enter` 는 줄바꿈이고 칸을 떠날 때만 저장한다. 비우면 키를 지운다. */
function InstructionsRow({ profile, save, results }: { profile: ProfileView; save: Save; results: RowResults }) {
  const [draft, setDraft] = useState(profile.instructions ?? "");
  useEffect(() => setDraft(profile.instructions ?? ""), [profile.instructions]);
  return (
    <Row
      label={px().cleanup.instructions}
      hint={px().cleanup.instructionsHint}
      saved={results.saved("instructions")}
      note={results.note("instructions")}
      below={
        <textarea
          className="row-textarea"
          aria-label={px().cleanup.instructions}
          rows={3}
          value={draft}
          placeholder={px().cleanup.instructionsPlaceholder}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={() => {
            const text = profileTextCommit(draft, profile.instructions);
            if (text != null) void save("instructions", { kind: "set_instructions", id: profile.id, text });
          }}
        />
      }
    />
  );
}

// --- 탭: 출력 -------------------------------------------------------------------------------------

/** 코드 값 → 사전 이름의 고르기 칸 목록(순서는 표의 순서). */
function choices(table: Record<string, string>): { value: string; label: string }[] {
  return Object.entries(table).map(([value, label]) => ({ value, label }));
}

function OutputTab({ profile, save, results }: { profile: ProfileView; save: Save; results: RowResults }) {
  const id = profile.id;
  const split = (field: string, label: string, options: { value: string; label: string }[], value: string, edit: (v: string) => ProfileEdit, hint?: ReactNode) => (
    <Row label={label} hint={hint} saved={results.saved(field)} note={results.note(field)}>
      <Split label={label} options={options} value={value} onChange={(v) => void save(field, edit(v))} />
    </Row>
  );
  return (
    <Group title={px().output.title}>
      {split(
        "output_mode",
        px().output.mode,
        choices(px().output.modes),
        profile.output_mode,
        (value) => ({ kind: "set_output_mode", id, value }),
        px().output.modeHint,
      )}
      <Row label={px().output.enter} saved={results.saved("press_enter")} note={results.note("press_enter")}>
        <Switch
          checked={profile.press_enter}
          label={profile.press_enter ? px().output.pressed : px().output.notPressed}
          onChange={(on) => void save("press_enter", { kind: "set_press_enter", id, on })}
        />
      </Row>
      {split("focus", px().output.focus, choices(px().output.focusChanges), profile.on_focus_change, (value) => ({
        kind: "set_on_focus_change",
        id,
        value,
      }))}
      <Row
        label={px().output.pasteKeys}
        hint={px().output.pasteKeysHint}
        saved={results.saved("paste_keys")}
        note={results.note("paste_keys")}
        changed={{
          origin: profile.paste_keys == null ? "default" : "stored",
          onReset: () => void save("paste_keys", { kind: "set_paste_keys", id, keys: null }),
          field: px().output.pasteKeys,
        }}
      >
        <CommitInput
          aria-label={px().output.pasteKeys}
          placeholder={px().output.pasteDefault(isMac ? "Cmd+V" : "Ctrl+V")}
          value={profile.paste_keys}
          onCommit={(draft) => {
            const keys = profileTextCommit(draft, profile.paste_keys);
            if (keys != null) void save("paste_keys", { kind: "set_paste_keys", id, keys: keys || null });
          }}
        />
      </Row>
      {split("restore", px().output.restore, choices(px().output.restores), profile.restore, (value) => ({ kind: "set_restore", id, value }))}
    </Group>
  );
}

// --- 작은 창: 새로·복제 ---------------------------------------------------------------------------

/**
 * 「새로」·복제의 작은 창(D-68 「프로필」): 이름 하나를 묻고 `id` 는 이름에서 만든다. `id` 는 「자세히」에서 만들 때만 고친다 —
 * 고치지 않으면 쓰기 경로가 저장하는 순간의 목록으로 다시 만든다(보이는 값은 미리보기다). 오류는 칸 옆이다.
 */
function CreateDialog({
  state,
  onClose,
  onCreate,
}: {
  state: DialogState;
  onClose: () => void;
  onCreate: (edit: ProfileEdit) => Promise<SaveResult>;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [name, setName] = useState("");
  const [id, setId] = useState("");
  const [idTouched, setIdTouched] = useState(false);
  const [details, setDetails] = useState(false);
  const [errors, setErrors] = useState<ReturnType<typeof dialogErrors> | null>(null);
  // 보낸 요청이 돌아오기 전에는 다시 보내지 않는다 — 둘째 요청은 갱신된 목록으로 `id` 를 다시 만들어 프로필이 둘 생긴다.
  // 상태는 다음 그리기까지 바뀌지 않아 연달아 온 제출을 못 막으므로 막기는 ref 로, 단추 모양은 상태로 한다.
  const [pending, setPending] = useState(false);
  const sending = useRef(false);
  const nameError = useId();
  const idError = useId();
  const copyFrom = state?.copyFrom ?? null;
  useEffect(() => {
    const el = dialog.current;
    if (!el) return;
    if (state && !el.open) {
      setName(copyFrom ? copyName(copyFrom) : "");
      setId("");
      setIdTouched(false);
      setDetails(false);
      setErrors(null);
      setPending(false);
      sending.current = false;
      el.showModal();
    } else if (!state && el.open) {
      el.close();
    }
  }, [state, copyFrom]);
  // 「자세히」의 `id` 미리보기: 사용자가 고치기 전까지 이름을 따라간다. 늦게 온 답은 버린다.
  useEffect(() => {
    if (!state || idTouched) return;
    // 이름이 비면 만들 수 없으므로(이름 칸 오류) 미리보기도 비운다.
    if (!name.trim()) {
      setId("");
      return;
    }
    let live = true;
    void commands.profileIdForName(name).then((r) => live && r.status === "ok" && setId(r.data));
    return () => {
      live = false;
    };
  }, [state, name, idTouched]);
  return (
    <dialog ref={dialog} className="small-dialog" aria-labelledby="profile-dialog-title" onClose={onClose}>
      <form
        method="dialog"
        onSubmit={(e) => {
          e.preventDefault();
          if (sending.current) return;
          sending.current = true;
          setPending(true);
          void onCreate({
            kind: "create",
            name,
            id: idTouched ? id : null,
            copy_from: copyFrom?.id ?? null,
          }).then((result) => {
            sending.current = false;
            setPending(false);
            const found = dialogErrors(result);
            setErrors(found);
            if (found.id) setDetails(true);
          });
        }}
      >
        <h2 id="profile-dialog-title">{copyFrom ? px().dialog.copyTitle(profileName(copyFrom)) : px().dialog.newTitle}</h2>
        <label className="dialog-field">
          <span>{px().dialog.name}</span>
          <input
            type="text"
            autoFocus
            value={name}
            aria-invalid={errors?.name ? true : undefined}
            aria-describedby={errors?.name ? nameError : undefined}
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        {errors?.name && (
          <p id={nameError} className="row-error tone-text tone-error" role="alert">
            {errors.name}
          </p>
        )}
        {copyFrom && <p className="hint">{px().dialog.copyHint}</p>}
        <details open={details} onToggle={(e) => setDetails(e.currentTarget.open)}>
          <summary>{px().dialog.details}</summary>
          <label className="dialog-field">
            <span>id</span>
            <input
              type="text"
              spellCheck={false}
              value={id}
              aria-invalid={errors?.id ? true : undefined}
              aria-describedby={errors?.id ? idError : undefined}
              onChange={(e) => {
                setId(e.target.value);
                setIdTouched(true);
              }}
            />
          </label>
          {errors?.id && (
            <p id={idError} className="row-error tone-text tone-error" role="alert">
              {errors.id}
            </p>
          )}
          <p className="hint">{px().dialog.idHint}</p>
        </details>
        {errors && errors.other.length > 0 && (
          <RowNoteView note={{ text: px().dialog.notSaved, tone: "error", details: errors.other }} />
        )}
        <div className="actions dialog-actions">
          <button type="button" className="secondary" onClick={onClose}>
            {px().dialog.cancel}
          </button>
          <button type="submit" disabled={pending} aria-busy={pending || undefined}>
            {copyFrom ? px().dialog.copy : px().dialog.create}
          </button>
        </div>
      </form>
    </dialog>
  );
}
