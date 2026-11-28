import { commands, type PackChoiceView, type PackDictionaryView, type PackItemView, type ScreenEdit } from "../bindings";
import { t } from "../i18n/index.ts";
import { itemActions, itemDetail, itemStateText, packName, splitItems } from "./languageLogic";
import { Badge } from "./shared";
import { Group, Row, Switch } from "./ui";
import type { RowResults, SaveResult } from "./useScreen";

type Save = (field: string, edit: ScreenEdit) => Promise<SaveResult>;

/**
 * 사전 화면의 「<팩> 팩에서」 묶음(D-76 「팩 항목과 사용자 항목 합치기」). 팩 항목은 읽기 전용이고, 항목마다 「끄기」(`hide`)와
 * 「내 사전으로 복사」를 둔다. 같은 키의 내 항목이 이기면 「내 사전이 덮어씀」, 팩의 새 판에서 그 값이 달라졌으면 「팩 값이 바뀜」과
 * 「그대로 두기」·「내 항목 지우기」, 꺼 둔 키가 어느 팩에도 없으면 「팩에 없음」으로 보인다.
 */
export function PackDictionary({
  group,
  packs,
  store,
  results,
  onView,
}: {
  group: PackDictionaryView;
  packs: PackChoiceView[];
  store: Save;
  results: RowResults;
  /** 「그대로 두기」가 돌려준 화면 값. */
  onView: (view: Awaited<ReturnType<typeof commands.keepPackOverride>>) => void;
}) {
  const p = t().dictionary.pack;
  const name = packName(group.name);
  const { terms, rules } = splitItems(group);
  return (
    <Group title={p.title(name)} count={group.items.length} hint={p.hint}>
      <Row
        label={p.dictionaryOn}
        hint={p.dictionaryOnHint}
        saved={results.saved("pack_dictionary")}
        note={results.note("pack_dictionary")}
      >
        {group.origin === "imported" && <Badge tone="info">{p.imported}</Badge>}
        {group.experimental && <Badge tone="warn">{p.experimental}</Badge>}
        <Switch
          label={p.dictionaryOn}
          checked={group.pack_dictionary}
          onChange={(on) => void store("pack_dictionary", { kind: "set_pack_dictionary", on })}
        />
      </Row>
      {group.items.length === 0 && <p className="hint">{p.empty}</p>}
      {[
        { title: p.terms, items: terms },
        { title: p.rules, items: rules },
      ]
        .filter((section) => section.items.length > 0)
        .map((section) => (
          <ul key={section.title} className="pack-items" aria-label={`${p.list(name)}: ${section.title}`}>
            {section.items.map((item) => (
              <PackItemRow
                key={`${item.kind}:${item.key}`}
                item={item}
                packId={group.pack_id}
                packs={packs}
                store={store}
                results={results}
                onView={onView}
              />
            ))}
          </ul>
        ))}
      {group.missing.length > 0 && (
        <Row label={p.missingTitle} hint={p.missingHint}>
          <ul className="term-chips">
            {group.missing.map((m) => (
              <li key={`${m.kind}:${m.key}`} className="term-chip">
                <span>{m.key}</span>
                <button
                  type="button"
                  aria-label={p.missingRemove(m.key)}
                  onClick={() => void store("pack_missing", { kind: "unhide_pack_item", item: m.kind, key: m.key })}
                >
                  ×
                </button>
              </li>
            ))}
          </ul>
        </Row>
      )}
    </Group>
  );
}

function PackItemRow({
  item,
  packId,
  packs,
  store,
  results,
  onView,
}: {
  item: PackItemView;
  packId: string;
  packs: PackChoiceView[];
  store: Save;
  results: RowResults;
  onView: (view: Awaited<ReturnType<typeof commands.keepPackOverride>>) => void;
}) {
  const p = t().dictionary.pack;
  const field = `pack:${item.kind}:${item.key}`;
  const state = itemStateText(item.state);
  const removeMine: ScreenEdit =
    item.kind === "vocabulary" ? { kind: "remove_term", term: item.key } : { kind: "remove_replacement", pattern: item.key };
  return (
    <li className={item.state === "active" ? "pack-item" : "pack-item dimmed"}>
      <Row
        label={item.key}
        hint={itemDetail(item, packs).join(" · ") || undefined}
        saved={results.saved(field)}
        note={
          results.note(field) ??
          (item.pack_changed ? { text: p.packChanged, tone: "warn", details: [p.packChangedHint] } : null)
        }
      >
        <span className={`chip tone-${state.tone}`}>{state.text}</span>
        {item.pack_changed && (
          <>
            <button type="button" onClick={() => void commands.keepPackOverride(packId, item.kind, item.key).then(onView)}>
              {p.keepMine}
            </button>
            <button type="button" onClick={() => void store(field, removeMine)}>
              {p.removeMine}
            </button>
          </>
        )}
        {itemActions(item).map((action) => (
          <button
            key={action}
            type="button"
            aria-label={
              action === "hide" ? p.hideLabel(item.key) : action === "unhide" ? p.unhideLabel(item.key) : p.copyLabel(item.key)
            }
            onClick={() =>
              void store(field, {
                kind: action === "hide" ? "hide_pack_item" : action === "unhide" ? "unhide_pack_item" : "copy_pack_item",
                item: item.kind,
                key: item.key,
              })
            }
          >
            {action === "hide" ? p.hide : action === "unhide" ? p.unhide : p.copy}
          </button>
        ))}
      </Row>
    </li>
  );
}
