import { useCallback, useEffect, useState } from "react";
import { commands, events, type HistoryItem, type HistoryKeysView, type HistoryShowChoice, type KeyChoice } from "../bindings";
import { appLabel, appNameMap } from "../format";
import {
  attentionChipLabel,
  clockText,
  dayGroups,
  emptyText,
  HISTORY_LIMIT,
  highlighted,
  historyFilter,
  keyChoiceOf,
  keyChoiceValue,
  keyOptions,
  limitText,
  listenForAttentionRefresh,
  profileDot,
  statusChip,
} from "./historyLogic";
import { t } from "../i18n/index.ts";
import { profileName } from "../i18n/profileName.ts";
import { editRoute, fromResult, hrefOf, type Load } from "./logic";
import { Empty, ErrorState, isMac, Loading } from "./shared";
import { Group, Icon, Split } from "./ui";

type ProfileInfo = { id: string; name: string | null; name_is_default: boolean; color: string | null };

/** 검색어를 멈추고 이만큼 지나면 찾는다(글자마다 기록 DB 를 훑지 않게). */
const SEARCH_DELAY_MS = 200;

const ANY: KeyChoice = { kind: "any" };

/**
 * 기록 화면(storage.md 「수정을 어떻게 수집하나」, D-68 「기록」): 머리의 검색·필터 칩·앱·프로필 드롭다운으로 거른 발화를
 * 오늘 / 어제 / 날짜로 묶어 보인다. 줄을 누르면 편집 화면이다.
 *
 * 「주의 필요」(클립보드에만 남음·붙여넣기 미확인·입력 못 함)는 줄 바탕과 칩으로 눈에 띄게 한다. 알약 알림은 한 번에
 * 하나라 다음 발화의 알림에 밀린 것도 여기서는 7일 동안 남는다(text-insertion.md 「붙여넣을 수 없는 경우」).
 * `attention` 은 설정 창이 센 값이라 내비 배지와 칩의 수가 같다.
 */
export function History({
  filter,
  attention,
}: {
  filter?: { app: KeyChoice; profile: KeyChoice };
  attention: number | null;
}) {
  const [draft, setDraft] = useState("");
  const [search, setSearch] = useState("");
  const [show, setShow] = useState<HistoryShowChoice>("all");
  const [app, setApp] = useState<KeyChoice>(filter?.app ?? ANY);
  const [profile, setProfile] = useState<KeyChoice>(filter?.profile ?? ANY);
  const [items, setItems] = useState<Load<HistoryItem[]>>({ state: "loading" });
  const keys = useHistoryKeys();
  const appNames = useAppNames();
  const profiles = useProfiles();

  useEffect(() => {
    const timer = window.setTimeout(() => setSearch(draft), SEARCH_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [draft]);

  const query = historyFilter(search, show, app, profile);
  // 필터는 매번 새 객체라 값으로 비교한다.
  const queryKey = JSON.stringify(query);
  const load = useCallback(() => {
    let stale = false;
    void commands.searchHistory(JSON.parse(queryKey), HISTORY_LIMIT).then((r) => {
      // 검색어를 빠르게 바꾸면 옛 응답이 늦게 올 수 있다. 지금 필터의 응답만 반영한다.
      if (!stale) setItems(fromResult(r));
    });
    return () => {
      stale = true;
    };
  }, [queryKey]);

  useEffect(() => {
    let cancel = load();
    const off = listenForAttentionRefresh(events, window, () => {
      cancel();
      cancel = load();
    });
    return () => {
      cancel();
      off();
    };
  }, [load]);

  const clear = () => {
    setDraft("");
    setSearch("");
    setShow("all");
    setApp(ANY);
    setProfile(ANY);
  };

  // 목록을 읽을 때마다 다시 그리므로 그때의 시각이면 충분하다(묶음 제목·주의 바탕색).
  const now = Date.now();
  const appLabelOf = (v: string | null) => (v == null ? t().history.noApp : (appLabel(v, appNames) ?? v));
  const profileLabelOf = (v: string | null) => {
    if (v == null) return t().history.noProfile;
    const p = profiles.find((x) => x.id === v);
    return p ? profileName(p) : v;
  };

  return (
    <section className="history-screen">
      <div className="page-head">
        <h1>{t().history.title}</h1>
        <label className="search-field">
          <Icon name="search" />
          <input
            type="search"
            aria-label={t().history.search}
            placeholder={t().history.search}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") setSearch(draft);
            }}
          />
        </label>
      </div>
      <div className="history-filters" role="group" aria-label={t().history.filters}>
        <Split
          label={t().history.show}
          value={show}
          onChange={setShow}
          options={[
            { value: "all", label: t().history.all },
            { value: "attention", label: attentionChipLabel(attention) },
            { value: "corrected", label: t().history.corrected },
          ]}
        />
        <KeySelect label={t().history.app} anyLabel={t().history.anyApp} keys={keys.apps} value={app} onChange={setApp} labelOf={appLabelOf} />
        <KeySelect
          label={t().history.profile}
          anyLabel={t().history.anyProfile}
          keys={keys.profiles}
          value={profile}
          onChange={setProfile}
          labelOf={profileLabelOf}
        />
      </div>

      {items.state === "loading" && <Loading label={t().history.loading} />}
      {items.state === "error" && <ErrorState message={items.message} onRetry={load} />}
      {items.state === "ready" && items.data.length === 0 && <EmptyList query={query} onClear={clear} />}
      {items.state === "ready" && items.data.length > 0 && (
        <>
          {dayGroups(items.data, now).map((group) => (
            <Group key={group.key} title={group.title}>
              <ul className="history-list">
                {group.items.map((item) => (
                  <HistoryRow key={item.id} item={item} appName={appLabel(item.app_id, appNames)} profiles={profiles} now={now} />
                ))}
              </ul>
            </Group>
          ))}
          {limitText(items.data.length) && <p className="hint">{limitText(items.data.length)}</p>}
        </>
      )}
    </section>
  );
}

function KeySelect({
  label,
  anyLabel,
  keys,
  value,
  onChange,
  labelOf,
}: {
  label: string;
  anyLabel: string;
  keys: (string | null)[];
  value: KeyChoice;
  onChange: (c: KeyChoice) => void;
  labelOf: (v: string | null) => string;
}) {
  const options = keyOptions(keys, value, labelOf, anyLabel);
  return (
    <select aria-label={label} value={keyChoiceValue(value)} onChange={(e) => onChange(keyChoiceOf(e.target.value))}>
      {options.map((o) => (
        <option key={keyChoiceValue(o.choice)} value={keyChoiceValue(o.choice)}>
          {o.label}
        </option>
      ))}
    </select>
  );
}

function EmptyList({ query, onClear }: { query: ReturnType<typeof historyFilter>; onClear: () => void }) {
  const text = emptyText(query);
  return (
    <Empty title={text.title}>
      {text.body && <p>{text.body}</p>}
      {text.canClear && (
        <button type="button" className="secondary" onClick={onClear}>
          {t().history.clearFilters}
        </button>
      )}
    </Empty>
  );
}

/** 복사했다는 표시를 보이는 시간(저장 체크 표시와 같다). */
const COPIED_MS = 1500;

/** 한 줄. 받아쓴 내용은 글자로만 보이고 다른 속성(`title` 등)에 싣지 않는다. */
export function HistoryRow({
  item,
  appName,
  profiles,
  now,
}: {
  item: HistoryItem;
  appName: string | null;
  profiles: ProfileInfo[];
  now: number;
}) {
  const chip = statusChip(item.status, isMac);
  const dot = profileDot(item.profile_id, profiles);
  const [copied, setCopied] = useState<"ok" | "failed" | null>(null);
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(null), COPIED_MS);
    return () => window.clearTimeout(timer);
  }, [copied]);
  // 받아쓴 내용은 웹뷰 클립보드 API 로 올리지 않는다 — 클립보드 관리자가 기록하지 않게 하는 표시를 달 수 없다. 앱이
  // 기록 DB 에서 읽어 표시와 함께 올린다(`copy_history_result`, text-insertion.md 「클립보드 기록 제외」).
  const copyLabel = copied === "ok" ? t().history.copied : copied === "failed" ? t().history.copyFailed : t().history.copy;
  const copy = () => {
    void commands.copyHistoryResult(item.id).then((r) => setCopied(r.status === "ok" ? "ok" : "failed"));
  };
  const edit = hrefOf(editRoute(item.id, "history_edit"));
  const at = item.created_at_ms;
  return (
    <li className={chip && highlighted(item, now) ? `history-row attention tone-${chip.tone}` : "history-row"}>
      <a className="history-row-main" href={edit}>
        <time className="history-time" dateTime={at == null ? undefined : new Date(at).toISOString()}>
          {at == null ? "" : clockText(at)}
        </time>
        <span className="history-body">
          <span className={item.text ? "history-text" : "history-text none"}>{item.text ?? t().history.noText}</span>
          <span className="history-meta">
            {chip && (
              <span className={`chip tone-${chip.tone}`}>
                <Icon name={chip.icon} />
                {chip.text}
              </span>
            )}
            {dot && (
              <span className="history-dot" style={dot.color ? { background: dot.color } : undefined} title={dot.name}>
                <span className="visually-hidden">{t().history.profileDot(dot.name)}</span>
              </span>
            )}
            {appName && <span>{appName}</span>}
            {item.corrected && (
              <span className="history-corrected">
                <Icon name="pen" />
                {t().history.correctedBadge}
              </span>
            )}
          </span>
        </span>
      </a>
      <span className="history-actions hover-action">
        {item.text && (
          <button
            type="button"
            className="icon-button"
            aria-label={copyLabel}
            title={copyLabel}
            onClick={copy}
          >
            <Icon name={copied === "ok" ? "check" : copied === "failed" ? "alert" : "copy"} />
          </button>
        )}
        <a className="icon-button" href={edit} aria-label={t().history.edit} title={t().history.edit}>
          <Icon name="pen" />
        </a>
      </span>
      <span className="visually-hidden" role="status">
        {copied === "ok" ? t().history.copied : copied === "failed" ? t().history.copyFailed : ""}
      </span>
    </li>
  );
}

/** 드롭다운 목록. 받아쓰기가 끝나면 새 앱·프로필이 생길 수 있어 다시 읽는다. 못 읽으면 빈 목록(「모두」만). */
function useHistoryKeys(): HistoryKeysView {
  const [keys, setKeys] = useState<HistoryKeysView>({ apps: [], profiles: [] });
  useEffect(() => {
    const read = () =>
      void commands.historyKeys().then((r) => {
        if (r.status === "ok") setKeys(r.data);
      });
    read();
    const off = events.dictationFinished.listen(read);
    return () => void off.then((f) => f());
  }, []);
  return keys;
}

/** 앱 표시 이름(번들 id → 이름). 못 읽으면 빈 목록이라 번들 id 그대로 보인다. */
function useAppNames(): ReadonlyMap<string, string> {
  const [names, setNames] = useState<ReadonlyMap<string, string>>(() => new Map());
  useEffect(() => {
    void commands.installedApps().then((r) => {
      if (r.status === "ok") setNames(appNameMap(r.data));
    });
  }, []);
  return names;
}

/** 프로필 이름·색(색 점, 드롭다운 이름). 설정이 바뀌면 다시 읽는다. */
function useProfiles(): ProfileInfo[] {
  const [profiles, setProfiles] = useState<ProfileInfo[]>([]);
  useEffect(() => {
    const read = () =>
      void commands.settingsScreen().then((r) => {
        if (r.status === "ok") setProfiles(r.data.profiles.profiles);
      });
    read();
    const off = events.configReloaded.listen(read);
    return () => void off.then((f) => f());
  }, []);
  return profiles;
}
