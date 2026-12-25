// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { DictationLanguageView, PackChoiceView, PackItemView, PackNoticeView } from "../bindings.ts";
import { setLang } from "../i18n/index.ts";
import {
  importedLines,
  itemActions,
  itemDetail,
  itemStateText,
  languageName,
  noticeLines,
  packName,
  packOptions,
  toggleMixed,
} from "./languageLogic.ts";

const ko: PackChoiceView = {
  id: "ko",
  revision: 1,
  name: { ko: "한국어", en: "Korean", native: "한국어" },
  experimental: false,
  origin: "bundled",
  mixed: ["en"],
  newer_bundled: null,
  shadows_bundled: false,
  license: "MIT",
};

const view = (over: Partial<DictationLanguageView> = {}): DictationLanguageView => ({
  primary: "ko",
  mixed: ["en"],
  origin: "default",
  packs: [ko],
  auto_detect: false,
  stt_fixed: null,
  stt_origin: "default",
  max_mixed: 2,
  ...over,
});

const item = (over: Partial<PackItemView> = {}): PackItemView => ({
  kind: "replacements",
  key: "리액트",
  mixed: "en",
  replacement: { match: "리액트", to: "React", regex: false, particles: true },
  state: "active",
  user_differs: false,
  hidden: false,
  pack_changed: false,
  ...over,
});

test("팩 이름은 화면 언어로 고르고, 섞어 쓰는 언어 코드는 팩 이름 → 화면 사전 → 코드 순으로 이름을 찾는다", () => {
  assert.equal(packName(ko.name), "한국어");
  assert.equal(languageName("en", [ko]), "영어");
  assert.equal(languageName("ko", [ko]), "한국어");
  assert.equal(languageName("tr", [ko]), "tr");
  setLang("en");
  try {
    assert.equal(packName(ko.name), "Korean");
    assert.equal(languageName("en", [ko]), "English");
    assert.equal(languageName("toString", [ko]), "toString");
  } finally {
    setLang("ko");
  }
});

test("받아쓰기 언어 항목에 판, 실험·가져온 팩 표시가 붙는다", () => {
  const imported: PackChoiceView = {
    ...ko,
    id: "ja",
    revision: 3,
    name: { ko: "일본어", en: "Japanese", native: "日本語" },
    experimental: true,
    origin: "imported",
  };
  assert.deepEqual(packOptions(view({ packs: [ko, imported] })), [
    { value: "ko", label: "한국어 · rev 1" },
    { value: "ja", label: "일본어 · rev 3 (실험, 가져온 팩)" },
  ]);
});

test("섞어 쓰는 언어는 고른 순서로 끝에 더하고, 상한을 넘으면 저장하지 않는다(null)", () => {
  assert.deepEqual(toggleMixed([], "en", true, 2), ["en"]);
  assert.deepEqual(toggleMixed(["en"], "en", true, 2), ["en"]);
  assert.deepEqual(toggleMixed(["en"], "ja", true, 2), ["en", "ja"]);
  assert.equal(toggleMixed(["en", "ja"], "zh", true, 2), null);
  assert.deepEqual(toggleMixed(["en", "ja"], "en", false, 2), ["ja"]);
});

test("가져온 팩은 늘 안내 줄이 있고, 내장 팩을 가리거나 앱에 더 새 판이 있으면 그 줄이 붙는다", () => {
  assert.deepEqual(importedLines(ko), []);
  const shadow: PackChoiceView = { ...ko, origin: "imported", shadows_bundled: true, newer_bundled: 2 };
  const lines = importedLines(shadow);
  assert.equal(lines.length, 3);
  assert.match(lines[0], /가져온 팩/);
  assert.match(lines[1], /앱에 포함된 팩 대신/);
  assert.match(lines[2], /rev 2/);
});

test("첫 열기 알림: 판 줄, 출처가 바뀌면 그 줄, 값이 달라진 항목 수", () => {
  const notice: PackNoticeView = {
    pack_id: "ko",
    name: ko.name,
    from_revision: 1,
    from_origin: "bundled",
    to_revision: 3,
    to_origin: "bundled",
    changelog: [
      { revision: 2, note: "깃허브 → GitHub" },
      { revision: 3, note: "필러 줄 고침" },
    ],
    changed: 2,
  };
  const { title, lines } = noticeLines(notice);
  assert.equal(title, "한국어 팩이 rev 1에서 rev 3로 업데이트되었습니다");
  assert.deepEqual(lines.slice(0, 2), ["rev 2: 깃허브 → GitHub", "rev 3: 필러 줄 고침"]);
  assert.match(lines[2], /2개/);
  const swapped = noticeLines({ ...notice, to_origin: "imported", changelog: [], changed: 0 });
  assert.deepEqual(swapped.lines, ["앱 포함 → 가져온 팩"]);
});

test("팩 항목: 끈 항목은 켜기, 덮어쓴 항목은 복사가 없다", () => {
  assert.deepEqual(itemActions(item()), ["hide", "copy"]);
  assert.deepEqual(itemActions(item({ hidden: true, state: "hidden" })), ["unhide", "copy"]);
  assert.deepEqual(itemActions(item({ state: "overridden" })), ["hide"]);
  assert.equal(itemStateText("overridden").text, "내 사전 우선");
  assert.equal(itemStateText("active").tone, "ok");
  assert.deepEqual(itemDetail(item(), [ko]), ["→ React", "영어 섞어 쓰기"]);
  assert.deepEqual(itemDetail(item({ kind: "vocabulary", key: "talkloft", mixed: null, replacement: null }), [ko]), []);
});
