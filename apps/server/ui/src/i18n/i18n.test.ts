import assert from "node:assert/strict";
import { test } from "node:test";
import { en } from "./en.ts";
import { detectLang, setLang, t } from "./index.ts";
import { ko } from "./ko.ts";

test("ko 와 en 의 키가 같고 빈 문구가 없다", () => {
  assert.deepEqual(Object.keys(en).sort(), Object.keys(ko).sort());
  for (const text of [...Object.values(ko), ...Object.values(en)]) assert.notEqual(text.trim(), "");
});

test("ko 와 en 의 자리표시자가 같다", () => {
  const holes = (text: string) => (text.match(/\{\w+\}/g) ?? []).sort();
  for (const key of Object.keys(ko) as (keyof typeof ko)[]) assert.deepEqual(holes(en[key]), holes(ko[key]), key);
});

test("브라우저 언어에서 처음 언어를 고른다", () => {
  assert.equal(detectLang(["ko-KR", "en-US"]), "ko");
  assert.equal(detectLang(["en-GB", "ko"]), "en");
  assert.equal(detectLang(["fr-FR", "ko-KR"]), "ko");
  assert.equal(detectLang(["fr-FR"]), "en");
  assert.equal(detectLang([]), "en");
});

test("t 는 지금 언어의 문구에 값을 넣는다", () => {
  setLang("en");
  assert.equal(t("overview.upstreams", { configured: 2, running: 1 }), "Inference servers: configured 2, running 1");
  setLang("ko");
  assert.equal(t("overview.upstreams", { configured: 2, running: 1 }), "추론 서버: 설정 2개, 동작 1개");
});
