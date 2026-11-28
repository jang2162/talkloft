import { type KeyboardEvent, useCallback, useEffect, useRef, useState } from "react";
import { commands, events, type ReplacementView, type RuleHitsView, type ScreenEdit } from "../bindings";
import {
  addRuleEdit,
  addTermEdit,
  filterRules,
  hitsLabel,
  hitsOf,
  ruleChips,
  ruleEditSession,
  sameRule,
} from "./dictionaryLogic";
import { t } from "../i18n/index.ts";
import { PackDictionary } from "./PackDictionary";
import { type RowNote, serialQueue } from "./prefsLogic";
import { Empty, ErrorState, Header, Loading } from "./shared";
import { listenForStatsRefresh } from "./statsLogic";
import { CommitInput, Group, Icon, IconButton, RowNoteView, SavedCheck, Switch } from "./ui";
import { type RowResults, type SaveResult, useRowResults, useScreen } from "./useScreen";

type Save = (field: string, edit: ScreenEdit) => Promise<SaveResult>;

/**
 * 「사전」(config.md 「1단계 설정 화면」의 사전 화면·「dictionary.yaml」, D-68 「사전」): 용어 칩과 입력 칸 하나, 치환 규칙 목록.
 * 규칙은 첫 행에서 더하고, 행을 누르면 그 자리에서 고친다(찾을 말을 바꿔도 자리 그대로). 행 끝의 최근 30일 적용 횟수는 통계
 * 탭에서 옮겨 온 것이다(stats-dashboard.md 「화면」).
 */
const d = () => t().dictionary;

export function Dictionary() {
  const { load, read, save, setView } = useScreen();
  const results = useRowResults();
  const [hits, refreshHits] = useRuleHits();
  if (load.state === "loading") return <Loading label={d().loading} />;
  if (load.state === "error") return <ErrorState message={load.message} onRetry={read} />;
  const view = load.data;
  const store: Save = (field, edit) =>
    save(edit).then((r) => {
      results.set(field, r);
      return r;
    });
  const storeRule: Save = (field, edit) =>
    store(field, edit).then((r) => {
      if (r.status === "saved") refreshHits();
      return r;
    });

  return (
    <section className="dictionary">
      <Header title={d().title}>{d().intro}</Header>
      <Terms terms={view.vocabulary} store={store} results={results} />
      <Rules rules={view.replacements} hits={hitsOf(hits)} store={storeRule} results={results} />
      {view.pack_dictionary && (
        <PackDictionary
          group={view.pack_dictionary}
          packs={view.dictation.packs}
          store={storeRule}
          results={results}
          onView={(r) => r.status === "ok" && setView(r.data)}
        />
      )}
      <p className="hint dictionary-foot">{d().foot}</p>
    </section>
  );
}

/** 규칙별 최근 30일 적용 횟수. 열 때, 받아쓰기가 끝났을 때, 설정이 바뀌었을 때(가져오기·CLI), 규칙을 저장한 뒤 다시 읽는다. */
function useRuleHits(): [RuleHitsView[] | null, () => void] {
  const [hits, setHits] = useState<RuleHitsView[] | null>(null);
  // 빠르게 여러 번 읽으면 가장 최근 요청의 응답만 쓴다(통계 화면과 같은 규칙).
  const latest = useRef(0);
  const read = useCallback(() => {
    const n = ++latest.current;
    void commands.dictionaryRuleHits().then((r) => {
      if (n === latest.current) setHits(r.status === "ok" ? r.data : null);
    });
  }, []);
  useEffect(() => {
    read();
    return listenForStatsRefresh(events, read);
  }, [read]);
  return [hits, read];
}

export function Terms({ terms, store, results }: { terms: string[]; store: Save; results: RowResults }) {
  const [draft, setDraft] = useState("");
  const add = () => {
    const edit = addTermEdit(draft);
    if (edit) void store("term-add", edit).then((r) => r.status === "saved" && setDraft(""));
  };
  const note = results.note("term-add") ?? results.note("term-remove");
  return (
    <Group title={d().terms.title} count={terms.length} hint={d().terms.hint}>
      <div className="term-box">
        <ul className="term-chips" aria-label={d().terms.list}>
          {terms.map((t) => (
            <li key={t} className="term-chip">
              <span>{t}</span>
              <IconButton
                icon="x"
                className="hover-action"
                label={d().terms.remove(t)}
                onClick={() => void store("term-remove", { kind: "remove_term", term: t })}
              />
            </li>
          ))}
        </ul>
        <input
          type="text"
          className="term-input"
          spellCheck={false}
          aria-label={d().terms.add}
          placeholder={terms.length === 0 ? d().terms.placeholderEmpty : d().terms.placeholder}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              add();
            }
          }}
        />
        <SavedCheck at={results.saved("term-add") ?? results.saved("term-remove")} />
      </div>
      {note && <RowNoteView note={note} />}
    </Group>
  );
}

export function Rules({
  rules,
  hits,
  store,
  results,
}: {
  rules: ReplacementView[];
  hits: Map<string, number> | null;
  store: Save;
  results: RowResults;
}) {
  const [query, setQuery] = useState("");
  // 고치는 중인 규칙의 찾을 말. 찾을 말을 바꿔 저장하면 새 찾을 말로 따라간다. 저장한 값(`rules`)이 먼저 바뀌고 `editing` 이
  // 뒤따르므로 그 사이에도 고치는 칸이 닫히지 않게 새 찾을 말(`renamed`)로도 찾는다 — 닫혔다 열리면 포커스를 잃는다.
  // `renamed` 는 그 저장이 끝나면(성공·거절) 비운다. 남겨 두면 나중에 고치던 규칙이 다른 곳에서 지워졌을 때 엉뚱한 규칙이 열린다.
  const [editing, setEditing] = useState<string | null>(null);
  const renamed = useRef<string | null>(null);
  // 열 때마다 바뀌는 고치는 칸의 키. 이름 바꾸기 동안은 같은 칸을 두고, 다른 행을 열면 새 칸을 만들어 첫 칸에 포커스를 준다.
  const [opened, setOpened] = useState(0);
  const list = useRef<HTMLUListElement>(null);
  // 닫은 뒤 포커스를 돌려줄 행의 찾을 말. 고치는 칸이 사라진 다음 그린 뒤에 그 행의 「규칙 고치기」 단추로 옮긴다.
  const refocus = useRef<string | null>(null);
  useEffect(() => {
    const match = refocus.current;
    if (match == null) return;
    refocus.current = null;
    const button = [...(list.current?.querySelectorAll<HTMLButtonElement>("button.rule-open") ?? [])].find(
      (b) => b.dataset.match === match,
    );
    button?.focus();
  });
  const editingRule =
    editing == null
      ? undefined
      : (rules.find((r) => r.match === editing) ?? rules.find((r) => r.match === renamed.current));
  // 고치는 규칙은 검색어와 맞지 않게 바뀌어도 보인다.
  const matched = filterRules(rules, query);
  const shown = rules.filter((r) => r === editingRule || matched.includes(r));
  const removeNote = results.note("rule-remove");
  const open = (match: string) => {
    renamed.current = null;
    setEditing(match);
    setOpened((n) => n + 1);
  };
  const close = () => {
    refocus.current = editingRule?.match ?? null;
    renamed.current = null;
    setEditing(null);
  };

  return (
    <Group
      title={d().rules.title}
      count={rules.length}
      action={
        <label className="rule-search">
          <Icon name="search" />
          <input
            type="search"
            spellCheck={false}
            aria-label={d().rules.search}
            placeholder={d().rules.search}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </label>
      }
    >
      <AddRule rules={rules} store={store} results={results} />
      {removeNote && <RowNoteView note={removeNote} />}
      {rules.length === 0 ? (
        <Empty title={d().rules.emptyTitle}>
          <p className="hint">{d().rules.emptyHint}</p>
        </Empty>
      ) : shown.length === 0 ? (
        <Empty title={d().rules.noMatch(query.trim())} />
      ) : (
        <ul className="rule-list" aria-label={d().rules.list} ref={list}>
          {shown.map((r) =>
            editingRule?.match === r.match ? (
              <RuleEditor
                key={`editing-${opened}`}
                rule={r}
                store={store}
                results={results}
                onRenaming={(next) => {
                  renamed.current = next;
                }}
                onRenameSettled={(next, saved) => {
                  if (saved) setEditing(next);
                  renamed.current = null;
                }}
                onClose={close}
              />
            ) : (
              <RuleRow
                key={r.match}
                rule={r}
                hits={hitsLabel(hits, r.match)}
                onOpen={() => open(r.match)}
                onRemove={() => void store("rule-remove", { kind: "remove_replacement", pattern: r.match })}
              />
            ),
          )}
        </ul>
      )}
    </Group>
  );
}

/** 목록 맨 위 첫 행: 찾을 말 → 바꿀 말 → `Enter`. */
function AddRule({ rules, store, results }: { rules: ReplacementView[]; store: Save; results: RowResults }) {
  const [match, setMatch] = useState("");
  const [to, setTo] = useState("");
  const first = useRef<HTMLInputElement>(null);
  const existing = sameRule(rules, match);
  const note = results.note("rule-add");
  const add = () => {
    const edit = addRuleEdit(match, to);
    if (!edit) return;
    void store("rule-add", edit).then((r) => {
      if (r.status !== "saved") return;
      setMatch("");
      setTo("");
      first.current?.focus();
    });
  };
  return (
    <form
      className="rule-add"
      onSubmit={(e) => {
        e.preventDefault();
        add();
      }}
    >
      <div className="rule-add-main">
        <input
          ref={first}
          type="text"
          spellCheck={false}
          aria-label={d().rules.match}
          placeholder={d().rules.match}
          value={match}
          onChange={(e) => setMatch(e.target.value)}
        />
        <Icon name="chev" className="rule-arrow" />
        <input
          type="text"
          spellCheck={false}
          aria-label={d().rules.to}
          placeholder={d().rules.to}
          value={to}
          onChange={(e) => setTo(e.target.value)}
        />
        <SavedCheck at={results.saved("rule-add")} />
        <button type="submit" disabled={!match.trim()}>
          <Icon name="plus" />
          {d().rules.add}
        </button>
      </div>
      {existing && (
        <p className="hint rule-add-note" role="status">
          {d().rules.existing(existing.to)}
        </p>
      )}
      {note && <RowNoteView note={note} />}
    </form>
  );
}

function RuleRow({
  rule,
  hits,
  onOpen,
  onRemove,
}: {
  rule: ReplacementView;
  hits: { text: string; dim: boolean } | null;
  onOpen: () => void;
  onRemove: () => void;
}) {
  return (
    <li className={hits?.dim ? "rule-row unused" : "rule-row"}>
      <button
        type="button"
        className="rule-open"
        data-match={rule.match}
        aria-label={d().rules.edit(rule.match)}
        onClick={onOpen}
      >
        <code>{rule.match}</code>
        <Icon name="chev" className="rule-arrow" />
        <span className="rule-to">{rule.to}</span>
        {ruleChips(rule).map((c) => (
          <span key={c} className="chip tone-muted">
            {c}
          </span>
        ))}
      </button>
      {hits && <span className="rule-hits">{hits.text}</span>}
      <IconButton icon="x" className="hover-action" label={d().rules.remove(rule.match)} onClick={onRemove} />
    </li>
  );
}

/**
 * 행 안 고치기. 글칸은 `Enter`·칸을 떠날 때, 스위치는 누르면 바로 저장한다. 바꾼 것이 없으면 쓰지 않는다. `Esc` 는 고치던 것을
 * 버리고 닫는다. 편집은 마지막으로 보낸 값 위에 얹고 보낸 차례대로 저장한다(`ruleEditSession`) — 앞 저장이 돌아오기 전에 다른
 * 칸을 바꿔도 앞 값을 되돌리지 않는다.
 */
function RuleEditor({
  rule,
  store,
  results,
  onRenaming,
  onRenameSettled,
  onClose,
}: {
  rule: ReplacementView;
  store: Save;
  results: RowResults;
  onRenaming: (match: string) => void;
  onRenameSettled: (match: string, saved: boolean) => void;
  onClose: () => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  // `Esc` 로 닫을 때 칸이 사라지며 생기는 blur 가 버린 값을 저장하지 않게 막는다.
  const closing = useRef(false);
  const session = useRef(ruleEditSession(rule)).current;
  const queue = useRef(serialQueue()).current;
  // 찾을 말 칸을 비우고 떠났을 때: 쓰지 않고 칸 아래에 알린 뒤 칸을 저장된 값으로 되돌린다(칸을 새로 그려 되돌린다).
  const [matchKey, setMatchKey] = useState(0);
  const [emptyMatch, setEmptyMatch] = useState(false);
  useEffect(() => {
    box.current?.querySelector("input")?.focus();
  }, []);
  // `Enter` 로 비운 값을 넘겼으면 새로 그린 칸이 포커스를 잃으므로 돌려준다(칸을 떠나 넘겼으면 포커스는 이미 다른 칸에 있다).
  useEffect(() => {
    if (matchKey > 0 && document.activeElement === document.body) box.current?.querySelector("input")?.focus();
  }, [matchKey]);
  useEffect(() => session.follow(rule), [session, rule]);
  const commit = (change: Partial<ReplacementView>) => {
    if (closing.current) return;
    if (change.match !== undefined && !change.match.trim()) {
      setEmptyMatch(true);
      setMatchKey((n) => n + 1);
      return;
    }
    setEmptyMatch(false);
    const from = session.base().match;
    const edit = session.edit(change);
    if (!edit || edit.kind !== "edit_replacement") return;
    const next = edit.replacement.match;
    const renaming = next !== from;
    if (renaming) onRenaming(next);
    queue.add(() =>
      store("rule-edit", edit).then((r) => {
        const saved = r.status === "saved";
        session.settle(saved);
        if (renaming) onRenameSettled(next, saved);
      }),
    );
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key !== "Escape") return;
    closing.current = true;
    onClose();
  };
  const note: RowNote | null =
    emptyMatch ? { tone: "error", text: d().rules.emptyMatch, details: [] } : results.note("rule-edit");
  return (
    <li className="rule-row editing" onKeyDown={onKeyDown}>
      <div className="rule-edit" ref={box}>
        <div className="rule-edit-fields">
          <CommitInput key={matchKey} value={rule.match} aria-label={d().rules.match} onCommit={(match) => commit({ match })} />
          <Icon name="chev" className="rule-arrow" />
          <CommitInput value={rule.to} aria-label={d().rules.to} onCommit={(to) => commit({ to })} />
          <SavedCheck at={results.saved("rule-edit")} />
        </div>
        <div className="rule-edit-switches">
          {/* 화면의 값(`rule`)은 저장이 돌아온 뒤에 바뀌므로, 누를 때마다 보낸 값의 반대로 쓴다. */}
          <Switch checked={rule.regex} label={d().rules.regex} onChange={() => commit({ regex: !session.base().regex })} />
          <Switch
            checked={rule.particles}
            label={d().rules.particles}
            onChange={() => commit({ particles: !session.base().particles })}
          />
          <button type="button" className="secondary rule-close" onClick={onClose}>
            {d().rules.close}
          </button>
        </div>
        {note && <RowNoteView note={note} />}
      </div>
    </li>
  );
}
