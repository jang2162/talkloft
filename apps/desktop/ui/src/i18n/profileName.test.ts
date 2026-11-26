// 기본 프로필 이름(D-70). 한국어 사전 값이 기본 YAML 의 이름과 같은지, 「기본 이름 그대로」일 때만 화면 언어로 바꾸는지 본다.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { messagesOf, setLang } from "./index.ts";
import { profileName } from "./profileName.ts";

test("한국어 사전의 기본 프로필 이름은 기본 YAML 의 id·name 과 같다", () => {
  const yaml = readFileSync(new URL("../../../../../crates/config/defaults/profiles.yaml", import.meta.url), "utf8");
  const pairs = [...yaml.matchAll(/^ {2}- id: (\S+)\n {4}name: (.+)$/gm)].map((m) => [m[1], m[2].trim()]);
  assert.ok(pairs.length >= 3, `${pairs.length}`);
  assert.deepEqual(Object.fromEntries(pairs), messagesOf("ko").profileNames);
  assert.deepEqual(Object.keys(messagesOf("en").profileNames), Object.keys(messagesOf("ko").profileNames));
});

test("기본 이름 그대로인 프로필만 화면 언어의 이름으로 보인다", () => {
  const unchanged = { id: "messenger", name: "메신저", name_is_default: true };
  const renamed = { id: "messenger", name: "팀 메신저", name_is_default: false };
  const nameless = { id: "custom", name: null, name_is_default: false };
  assert.equal(profileName(unchanged), "메신저");
  setLang("en");
  try {
    assert.equal(profileName(unchanged), "Messenger");
    assert.equal(profileName(renamed), "팀 메신저");
    assert.equal(profileName(nameless), "custom");
    // 셸이 기본 이름이라 했어도 사전에 없는 id 면 저장된 이름이다.
    assert.equal(profileName({ id: "other", name: "메신저", name_is_default: true }), "메신저");
  } finally {
    setLang("ko");
  }
});
