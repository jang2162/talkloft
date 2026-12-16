// 사전 틀(D-70 「번역 형식」). 키가 다 있는지는 `tsc`(`en/` 의 `satisfies`)가 보고, 여기서는 언어 바꾸기와 영어 복수형, 영어
// 사전에 옮기지 않은 한국어가 남지 않았는지를 본다.
import assert from "node:assert/strict";
import { test } from "node:test";
import { formatNumber, lang, lookup, messagesOf, setLang, subscribe, t } from "./index.ts";

test("처음에는 원문(한국어)이고, setLang 이 사전을 바꾸고 구독자에게 알린다", () => {
  assert.equal(lang(), "ko");
  let calls = 0;
  const off = subscribe(() => calls++);
  setLang("en");
  assert.equal(t().frame.nav.home, "Home");
  setLang("en");
  assert.equal(calls, 1, "같은 언어면 알리지 않는다");
  setLang("ko");
  assert.equal(t().frame.nav.home, "홈");
  off();
  assert.equal(calls, 2);
});

test("영어 복수형은 Intl.PluralRules 로 고르고, 한국어는 단위 명사 그대로다", () => {
  const en = messagesOf("en");
  assert.equal(en.frame.readiness.todos(1), "1 thing to do");
  assert.equal(en.frame.readiness.todos(2), "2 things to do");
  assert.equal(en.home.todosButton(1, "Microphone permission"), "1 thing left: Microphone permission");
  assert.equal(en.home.profilesOn("Messenger", 2), "Profile Messenger and 2 others on");
  assert.equal(en.prefs.cleanup.modelCount(1), "1 model");
  assert.equal(messagesOf("ko").frame.readiness.todos(2), "할 일 2개");
});

test("숫자는 화면 언어의 지역으로 묶는다", () => {
  assert.equal(formatNumber(1234567), "1,234,567");
  setLang("en");
  assert.equal(formatNumber(1234567), "1,234,567");
  setLang("ko");
});

/** 사전의 글자 칸(함수는 몇 개의 인자로 불러 본다)을 모두 모은다. */
function leaves(value: unknown, path: string, out: [string, string][]): void {
  if (typeof value === "string") out.push([path, value]);
  else if (typeof value === "function") {
    const result = value("A", 2, 3);
    leaves(typeof result === "object" ? Object.values(result) : result, `${path}()`, out);
  } else if (value && typeof value === "object") {
    for (const [key, child] of Object.entries(value)) leaves(child, `${path}.${key}`, out);
  }
}

test("영어 사전에는 한국어가 남지 않는다", () => {
  const all: [string, string][] = [];
  leaves(messagesOf("en"), "en", all);
  assert.ok(all.length > 200, `${all.length}`);
  const left = all.filter(([, text]) => /\p{Script=Hangul}/u.test(text));
  assert.deepEqual(left, []);
});

// 시스템 설정의 접근성 목록 이름은 macOS 판마다 다르다. 27.2 의 개인정보 보호 및 보안 확장(`SecurityPrivacyExtension.appex`
// `Localizable.loctable` 의 `ACCESSIBILITY` 키)은 「기기 제어 및 데이터 접근」·「Device Control and Data Access」다. 한 이름만
// 대면 다른 판의 사용자는 목록을 못 찾고, 그러면 단축키·붙여넣기가 모두 막힌다.
test("접근성 안내는 판마다 다른 목록 이름을 함께 대고, 그 목록을 여는 버튼 이름을 가리킨다", () => {
  for (const [code, names] of [
    ["ko", ["손쉬운 사용", "기기 제어 및 데이터 접근"]],
    ["en", ["Accessibility", "Device Control and Data Access"]],
  ] as const) {
    const ob = messagesOf(code).onboarding;
    for (const name of names) assert.ok(ob.permissions.accessibilityHint.includes(name), `${code}: ${name}`);
    assert.ok(ob.permissions.accessibilityHint.includes(ob.openSettings), `${code}: ${ob.openSettings}`);
  }
});

test("코드 값 표는 lookup 으로 찾고, 표에 없는 값·상속 이름은 undefined 다", () => {
  const modes = messagesOf("en").prefs.modes;
  assert.equal(lookup(modes, "toggle"), "Press once to start, again to stop");
  assert.equal(lookup(modes, "ja"), undefined);
  assert.equal(lookup(modes, "toString"), undefined);
});

test("영어 서수는 Intl 의 서수 규칙으로 고른다(11·12·13 은 th, 21·22·23 은 st·nd·rd)", () => {
  const result = messagesOf("en").onboarding.practice.result;
  const nth = (n: number) => result(n, null).split(":")[0];
  assert.deepEqual([1, 2, 3, 4, 11, 12, 13, 21, 22, 23, 101].map(nth), [
    "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "23rd", "101st",
  ]);
});
