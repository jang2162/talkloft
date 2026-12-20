import assert from "node:assert/strict";
import { test } from "node:test";
import {
  confirmCloud,
  type Draft,
  endpointOf,
  isByName,
  isCloud,
  isDirty,
  issuesOf,
  type Item,
  canKeepSaved,
  keepSaved,
  keyMustBeReentered,
  typeKey,
  move,
  newItem,
  setField,
  setType,
  toDraft,
  toEntry,
  toSave,
} from "./relayLogic.ts";
import { entry, view } from "./test/relay.ts";

const home = () => {
  const v = view();
  return { v, saved: v.llm[0], item: toDraft(v).llm[0] };
};

test("초안은 화면이 모르는 settings 칸까지 그대로 돌려보낸다", () => {
  const v = view();
  v.stt[0].settings.device = "cpu";
  v.stt[0].settings.future_field = { a: 1 };
  const item = setField(toDraft(v).stt[0], "model", "other");
  const sent = toEntry(v.stt[0], item);
  assert.equal(sent.settings.device, "cpu");
  assert.deepEqual(sent.settings.future_field, { a: 1 });
  assert.equal(sent.previous_id, "whisper-home");
  assert.equal(toSave(v, toDraft(v)).revision, "r1");
});

test("손대지 않은 초안은 keep 이고 더럽지 않다", () => {
  const { v, saved, item } = home();
  assert.deepEqual(toEntry(saved, item).key, { action: "keep" });
  assert.equal(isDirty(v, toDraft(v)), false);
});

test("주소를 바꾸면 키를 다시 넣어야 하고, 되돌리면 keep 으로 돌아간다", () => {
  const { saved, item } = home();
  const moved = setField(item, "base_url", "http://192.168.0.11:11434/v1");
  assert.ok(keyMustBeReentered(saved, moved.settings));
  assert.deepEqual(issuesOf(saved, moved), ["reenterKey"]);
  const back = setField(moved, "base_url", saved.settings.base_url);
  assert.ok(!keyMustBeReentered(saved, back.settings));
  assert.deepEqual(issuesOf(saved, back), []);
  assert.deepEqual(toEntry(saved, back).key, { action: "keep" });
});

test("끝의 / 와 앞뒤 공백은 같은 주소다", () => {
  const { saved, item } = home();
  const same = setField(item, "base_url", `  ${saved.settings.base_url as string}/ `);
  assert.ok(!keyMustBeReentered(saved, same.settings));
});

test("주소나 종류를 바꾸면 넣어 둔 새 키를 버린다", () => {
  const { saved, item } = home();
  const typed = { ...item, newKey: "sk-secret" };
  assert.equal(setField(typed, "base_url", "http://192.168.0.12/v1").newKey, "");
  assert.equal(setType(typed, "anthropic", saved).newKey, "");
  assert.equal(setField(typed, "model", "m2").newKey, "sk-secret");
});

test("새 키는 set, 키를 쓰지 않기로 하면 none 이다", () => {
  const { saved, item } = home();
  assert.deepEqual(toEntry(saved, { ...item, newKey: "k" }).key, { action: "set", value: "k" });
  const moved = { ...setField(item, "base_url", "http://10.0.0.2/v1"), dropKey: true };
  assert.deepEqual(toEntry(saved, moved).key, { action: "none" });
  assert.deepEqual(issuesOf(saved, moved), []);
});

test("종류를 바꾸면 앞 종류의 칸을 비우고, 저장된 종류로 돌리면 되살린다", () => {
  const v = view();
  v.stt[0].key = "saved";
  v.stt[0].settings = { ...v.stt[0].settings, language: "multi", vocabulary: true, timeout_ms: 5000, device: "cpu" };
  const saved = v.stt[0];
  const changed = setType(toDraft(v).stt[0], "deepgram", saved);
  assert.deepEqual(changed.settings, { type: "deepgram", vocabulary: true, timeout_ms: 5000 });
  assert.ok(keyMustBeReentered(saved, changed.settings));
  const back = setType(setField(changed, "timeout_ms", 9), "openai_compatible", saved);
  assert.deepEqual(back.settings, { ...saved.settings, timeout_ms: 9 });
  assert.ok(!keyMustBeReentered(saved, back.settings));
});

test("클라우드: 클라우드 종류, 공개 IP, 이름 주소. 루프백·사설망·localhost 는 아니다", () => {
  const at = (base_url: string) => isCloud({ type: "openai_compatible", base_url });
  for (const url of [
    "http://127.0.0.1:1/v1",
    "http://localhost/v1",
    "http://10.1.2.3/v1",
    "http://172.16.0.1/v1",
    "http://172.31.255.255/v1",
    "http://192.168.1.1/v1",
    "http://100.64.0.1/v1",
    "http://100.127.0.1/v1",
    "http://[::1]:8080/v1",
    "http://[fd00::1]/v1",
  ])
    assert.equal(at(url), false, url);
  for (const url of [
    "http://8.8.8.8/v1",
    "http://172.32.0.1/v1",
    "http://100.128.0.1/v1",
    "http://nas/v1",
    "http://ollama.local/v1",
    "http://[2001:db8::1]/v1",
    "https://api.openai.com/v1",
  ])
    assert.equal(at(url), true, url);
  for (const type of ["anthropic", "deepgram", "elevenlabs"]) assert.equal(isCloud({ type }), true, type);
  assert.equal(at(""), false);
});

test("이름 주소는 상태를 확인하지 않는다고 알린다", () => {
  assert.ok(isByName({ type: "openai_compatible", base_url: "http://nas:8080/v1" }));
  assert.ok(!isByName({ type: "openai_compatible", base_url: "http://localhost/v1" }));
  assert.ok(!isByName({ type: "openai_compatible", base_url: "http://8.8.8.8/v1" }));
  assert.ok(!isByName({ type: "anthropic" }));
});

test("클라우드 확인 전에는 걸리고, 주소가 바뀌면 다시 받는다", () => {
  const cloud = "https://a.example/v1";
  const v = view({ llm: [entry("c", { type: "openai_compatible", base_url: cloud, model: "m" }, { allow_cloud: true })] });
  const saved = v.llm[0];
  const item = toDraft(v).llm[0];
  assert.equal(toEntry(saved, item).allow_cloud, true);

  const moved = setField(item, "base_url", "https://b.example/v1");
  assert.equal(toEntry(saved, moved).allow_cloud, false);
  assert.deepEqual(issuesOf(saved, moved), ["confirmCloud"]);

  // 원래 주소는 확인한 적이 있어 되살아나고, 확인하지 않은 다른 주소는 아니다.
  assert.equal(toEntry(saved, setField(moved, "base_url", cloud)).allow_cloud, true);
  const third = setField(moved, "base_url", "https://c.example/v1");
  assert.equal(toEntry(saved, third).allow_cloud, false);

  // 확인한 새 주소도 그 주소에서만.
  const confirmed = confirmCloud(moved, true);
  assert.equal(toEntry(saved, confirmed).allow_cloud, true);
  assert.equal(toEntry(saved, setField(confirmed, "base_url", "https://c.example/v1")).allow_cloud, false);
  assert.equal(toEntry(saved, confirmCloud(confirmed, false)).allow_cloud, false);
});

test("종류를 바꾸면 클라우드 확인도 다시 받는다", () => {
  const url = "https://a.example/v1";
  const v = view({ llm: [entry("c", { type: "openai_compatible", base_url: url, model: "m" }, { allow_cloud: true })] });
  const item = setField(setType(toDraft(v).llm[0], "anthropic", v.llm[0]), "base_url", url);
  assert.equal(toEntry(v.llm[0], item).allow_cloud, false);
});

test("기본 주소는 적은 것과 같은 주소다", () => {
  assert.equal(endpointOf({ type: "anthropic" }), endpointOf({ type: "anthropic", base_url: "https://api.anthropic.com/v1/" }));
  assert.equal(endpointOf({ type: "openai_compatible" }), null);
});

test("순서 바꾸기", () => {
  assert.deepEqual(move(["a", "b", "c"], 0, 1), ["b", "a", "c"]);
  assert.deepEqual(move(["a", "b", "c"], 2, 0), ["c", "a", "b"]);
  const same = ["a", "b"];
  assert.equal(move(same, 0, -1), same);
  assert.equal(move(same, 1, 2), same);
});

test("더럽다: 값·순서·삭제·추가·키. 되돌려 놓으면 아니다", () => {
  const v = view();
  const base = toDraft(v);
  const llm = (items: Item[]): Draft => ({ ...base, llm: items });
  const [first, second] = base.llm;
  assert.ok(isDirty(v, llm([setField(first, "model", "x"), second])));
  assert.ok(isDirty(v, llm([second, first])));
  assert.ok(isDirty(v, llm([first])));
  assert.ok(isDirty(v, llm([first, second, newItem("llm", base)])));
  assert.ok(isDirty(v, llm([{ ...first, newKey: "k" }, second])));
  assert.ok(isDirty(v, llm([{ ...first, dropKey: true }, second])));
  // 비운 칸과 적지 않은 것, 끈 용어 싣기와 적지 않은 것은 같다.
  const cleared = setField(setField(first, "timeout_ms", 3), "timeout_ms", undefined);
  assert.equal(isDirty(v, llm([cleared, second])), false);
  assert.equal(isDirty(v, { ...base, stt: [setField(base.stt[0], "vocabulary", false)] }), false);
});

test("새 항목은 이어받는 것이 없고 ID 가 겹치지 않는다", () => {
  const v = view();
  const draft = toDraft(v);
  const first = newItem("stt", draft);
  const second = newItem("stt", { ...draft, stt: [...draft.stt, first] });
  assert.equal(first.previousId, null);
  assert.notEqual(first.id, second.id);
  assert.notEqual(first.uid, second.uid);
  assert.deepEqual(toEntry(undefined, first).key, { action: "none" });
});

test("빈칸만 넣은 키는 넣지 않은 것이다", () => {
  const { saved, item } = home();
  const moved = { ...setField(item, "base_url", "http://10.0.0.3/v1"), newKey: "  " };
  assert.deepEqual(issuesOf(saved, moved), ["reenterKey"]);
});

// 리뷰 수정 1: 버린 새 키는 알린다.
const typedAt = (item: Item, url: string, key = "sk-new") => ({ ...setField(item, "base_url", url), newKey: key });

test("새 항목: 주소를 고쳐 새 키를 버리면 키를 다시 정할 때까지 걸린다", () => {
  const added = newItem("llm", toDraft(view()));
  const moved = setField(typedAt(added, "http://10.0.0.1/v"), "base_url", "http://10.0.0.1/v1");
  assert.equal(moved.newKey, "");
  assert.deepEqual(issuesOf(undefined, moved), ["reenterKey"]);
  // 주소를 되돌려도 키는 돌아오지 않고 계속 걸린다.
  const back = setField(moved, "base_url", "http://10.0.0.1/v");
  assert.equal(back.newKey, "");
  assert.deepEqual(issuesOf(undefined, back), ["reenterKey"]);
  assert.deepEqual(issuesOf(undefined, { ...back, newKey: "sk" }), []);
  assert.deepEqual(issuesOf(undefined, { ...back, dropKey: true }), []);
  assert.deepEqual(issuesOf(undefined, setField({ ...back, dropKey: true }, "base_url", "http://10.0.0.2/v1")), [
    "reenterKey",
  ]);
});

test("키를 먼저 넣고 주소를 처음 적어도 걸린다. 키를 넣은 적이 없으면 걸리지 않는다", () => {
  const added = newItem("llm", toDraft(view()));
  const first = setField({ ...added, newKey: "sk" }, "base_url", "http://10.0.0.1/v1");
  assert.deepEqual(issuesOf(undefined, first), ["reenterKey"]);
  assert.deepEqual(issuesOf(undefined, setField(added, "base_url", "http://10.0.0.1/v1")), []);
});

test("저장된 키가 없던 항목과 있던 항목도 같다", () => {
  const v = view();
  const none = toDraft(v).stt[0];
  const moved = setField(typedAt(none, "http://10.0.0.1/v1"), "base_url", "http://10.0.0.2/v1");
  assert.deepEqual(issuesOf(v.stt[0], moved), ["reenterKey"]);
  // 저장한 주소로 돌아와도 버린 새 키를 말없이 옛 키로 갈음하지 않는다.
  const { saved, item } = home();
  const changed = { ...item, newKey: "sk" };
  const back = setField(setField(changed, "base_url", "http://10.0.0.2/v1"), "base_url", saved.settings.base_url);
  assert.deepEqual(issuesOf(saved, back), ["reenterKey"]);
});

test("종류를 바꿨다 돌아오면 저장 전의 값이 돌아오고 새 키는 돌아오지 않는다", () => {
  const added = newItem("llm", toDraft(view()));
  const url = "http://10.0.0.1/v1";
  const typed = { ...setField(setField(added, "base_url", url), "model", "mine"), newKey: "sk" };
  const there = setType(typed, "anthropic");
  assert.equal(there.settings.model, undefined);
  const back = setType(there, "openai_compatible");
  assert.deepEqual(back.settings, typed.settings);
  assert.equal(back.newKey, "");
  assert.deepEqual(issuesOf(undefined, back), ["reenterKey"]);

  const { saved, item } = home();
  const edited = setField(item, "model", "not-saved-yet");
  const again = setType(setType(edited, "anthropic", saved), "openai_compatible", saved);
  assert.equal(again.settings.model, "not-saved-yet");
  // 다른 종류에서 적은 값도 그 종류로 돌아가면 남아 있다.
  const claude = setType(setType(setField(setType(item, "anthropic", saved), "model", "c"), "openai_compatible", saved), "anthropic", saved);
  assert.equal(claude.settings.model, "c");
});

test("종류를 바꿨다 돌아와도 클라우드 확인은 그 주소에 묶인 것만", () => {
  const added = newItem("llm", toDraft(view()));
  const cloud = setField(added, "base_url", "https://a.example/v1");
  const unconfirmed = setType(setType(cloud, "anthropic"), "openai_compatible");
  assert.equal(toEntry(undefined, unconfirmed).allow_cloud, false);
  const confirmed = setType(setType(confirmCloud(cloud, true), "anthropic"), "openai_compatible");
  assert.equal(toEntry(undefined, confirmed).allow_cloud, true);
  assert.equal(toEntry(undefined, setType(confirmCloud(cloud, true), "anthropic")).allow_cloud, false);
});

// 리뷰 수정 2: 새 키를 버린 뒤 저장한 자리로 돌아오면 저장된 키를 고를 수 있다.
const discardedThenBack = () => {
  const { v, saved, item } = home();
  const moved = setField(typeKey(item, "sk-new"), "base_url", "http://10.0.0.2/v1");
  return { v, saved, moved, back: setField(moved, "base_url", saved.settings.base_url) };
};

test("저장한 종류·주소로 돌아온 버린 항목만 저장된 키를 고를 수 있고, 저절로 고르지 않는다", () => {
  const { saved, moved, back } = discardedThenBack();
  assert.equal(canKeepSaved(saved, moved), false);
  assert.equal(canKeepSaved(saved, back), true);
  assert.deepEqual(issuesOf(saved, back), ["reenterKey"]);
  assert.equal(canKeepSaved(saved, typeKey(back, "sk")), false);
  assert.equal(canKeepSaved(undefined, back), false);
  assert.equal(canKeepSaved({ ...saved, key: "none" }, back), false);
  assert.equal(canKeepSaved(saved, home().item), false);
  assert.equal(canKeepSaved({ ...saved, key: "server" }, back), true);
});

test("저장된 키를 고르면 keep 이고 막힘이 풀린다", () => {
  const { saved, back } = discardedThenBack();
  const kept = keepSaved({ ...back, dropKey: true });
  assert.deepEqual(issuesOf(saved, kept), []);
  assert.deepEqual(toEntry(saved, kept).key, { action: "keep" });
  assert.equal(canKeepSaved(saved, kept), false);
});

test("고른 뒤 주소가 바뀌거나 새 키를 치면 선택이 사라진다", () => {
  const { saved, back } = discardedThenBack();
  const again = setField(setField(keepSaved(back), "base_url", "http://10.0.0.2/v1"), "base_url", saved.settings.base_url);
  assert.deepEqual(issuesOf(saved, again), ["reenterKey"]);
  assert.equal(canKeepSaved(saved, again), true);
  const erased = typeKey(typeKey(keepSaved(back), "x"), "");
  assert.deepEqual(issuesOf(saved, erased), ["reenterKey"]);
});
