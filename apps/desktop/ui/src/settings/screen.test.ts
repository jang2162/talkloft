// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  apiKeyText,
  changeSourceLabel,
  contentDebugView,
  deviceOptions,
  exportConflicts,
  fieldErrorText,
  hotkeyText,
  HOTKEY_TITLES,
  LANGUAGES,
  languageLabel,
  partLabel,
  previewSummary,
  savedMessage,
} from "./screen.ts";

test("단축키 칸 문구: 없으면 「없음」, 이름은 사람이 읽는 키", () => {
  assert.equal(hotkeyText({ action: "paste_last", keys: null, origin: "default" }, true), "없음");
  assert.equal(hotkeyText({ action: "record", keys: "right_option", origin: "default" }, true), "오른쪽 ⌥ Option");
  assert.equal(HOTKEY_TITLES.record, "녹음");
  assert.equal(Object.keys(HOTKEY_TITLES).length, 5);
});

test("언어: 한국어, 영어, 자동 감지(null)", () => {
  assert.deepEqual(
    LANGUAGES.map((l) => l.value),
    ["ko", "en", null],
  );
  assert.equal(languageLabel(null), "자동 감지");
  assert.equal(languageLabel("ko"), "한국어");
  // 가져온 YAML 의 다른 값도 그대로 보인다.
  assert.equal(languageLabel("ja"), "ja");
});

test("입력 장치 목록: 시스템 기본이 맨 위, 연결되지 않은 저장값도 보인다", () => {
  const devices = [
    { name: "MacBook 마이크", is_default: true },
    { name: "USB", is_default: false },
  ];
  assert.deepEqual(deviceOptions(devices, "default"), [
    { value: "default", label: "시스템 기본 장치 (MacBook 마이크)" },
    { value: "MacBook 마이크", label: "MacBook 마이크" },
    { value: "USB", label: "USB" },
  ]);
  const missing = deviceOptions(devices, "빠진 장치");
  assert.deepEqual(missing.at(-1), { value: "빠진 장치", label: "빠진 장치 (연결 안 됨)" });
});

test("칸 옆 오류 한 줄: 키 경로와 이유, 기기 설정이 아닌 몫이면 몫 이름도", () => {
  assert.equal(fieldErrorText({ part: "config", path: "hotkeys.record.keys", message: "글자 키다" }), "hotkeys.record.keys: 글자 키다");
  assert.equal(fieldErrorText({ part: "dictionary", path: "vocabulary", message: "빈 용어" }), "사전 vocabulary: 빈 용어");
  assert.equal(fieldErrorText({ part: "prompt_rules", path: "", message: "비었다" }), "프롬프트 공통 지침: 비었다");
  assert.equal(fieldErrorText({ part: "config", path: "", message: "키 경로가 아니다" }), "키 경로가 아니다");
});

test("저장 결과 문구: 저장함, 경고와 함께 저장함, 저장하지 않음(진단 줄)", () => {
  assert.deepEqual(savedMessage({ status: "saved", view: {}, warnings: [] }), {
    text: "저장했어요.",
    tone: "ok",
    details: [],
  });
  const warn = savedMessage({ status: "saved", view: {}, warnings: ["dictionary: warning: replacements[0]: x"] });
  assert.equal(warn.tone, "warn");
  assert.deepEqual(warn.details, ["dictionary: warning: replacements[0]: x"]);
  const no = savedMessage({ status: "rejected", errors: [{ part: "config", path: "hotkeys.cancel", message: "겹친다" }] });
  assert.equal(no.tone, "error");
  assert.equal(no.text, "저장하지 않았어요.");
  assert.deepEqual(no.details, ["hotkeys.cancel: 겹친다"]);
  assert.equal(
    savedMessage({ status: "error", error: { kind: "settings_write" } }).text,
    "저장하지 못했어요: 설정을 저장하지 못했어요",
  );
});

const changes = (over = {}) => ({ added: [], changed: [], removed: [], reordered: false, ...over });
const part = (over = {}) => ({
  part: "dictionary",
  file: "dictionary.yaml",
  keys: changes(),
  profiles: changes(),
  vocabulary: changes(),
  replacements: changes(),
  ...over,
});

test("미리보기: 몫별 더함·바뀜·지움 수와 항목, 순서 바뀜을 따로 보인다(config.md 「가져오기」 6)", () => {
  const summary = previewSummary(
    part({ vocabulary: changes({ added: ["Vite"], removed: ["React"], reordered: true }), replacements: changes({ changed: ["리액트"] }) }),
  );
  assert.equal(summary.title, "사전 (dictionary.yaml)");
  assert.equal(summary.counts, "더함 1 · 바뀜 1 · 지움 1 · 순서 바뀜");
  assert.deepEqual(summary.lines, [
    { label: "용어 더함", items: ["Vite"] },
    { label: "용어 지움", items: ["React"] },
    { label: "용어 순서 바뀜", items: [] },
    { label: "치환 바뀜", items: ["리액트"] },
  ]);
  assert.equal(summary.empty, false);

  const config = previewSummary(part({ part: "config", file: "config.yaml", keys: changes({ changed: ["vad.pause_ms"] }) }));
  assert.equal(config.title, "기기 설정 (config.yaml)");
  assert.deepEqual(config.lines, [{ label: "키 바뀜", items: ["vad.pause_ms"] }]);

  const rules = previewSummary(part({ part: "prompt_rules", file: "prompts/rules.md", keys: changes({ added: [""] }) }));
  assert.deepEqual(rules.lines, [{ label: "키 더함", items: ["(본문 전체)"] }]);

  const same = previewSummary(part());
  assert.equal(same.empty, true);
  assert.equal(same.counts, "바뀌는 것 없음");
});

test("변경 기록의 종류와 몫 이름", () => {
  assert.equal(changeSourceLabel("import"), "가져오기");
  assert.equal(changeSourceLabel("agent_apply"), "에이전트 제안 적용");
  assert.equal(changeSourceLabel("undo"), "되돌리기");
  assert.equal(partLabel("config"), "기기 설정");
  assert.equal(partLabel("prompt_examples"), "프롬프트 예시");
});

test("내보내기: 같은 이름 파일이 있으면 그 목록을 보이고 승인을 받는다", () => {
  assert.deepEqual(
    exportConflicts({ token: 1, folder: "/f", files: [{ file: "config.yaml", exists: true }, { file: "dictionary.yaml", exists: false }] }),
    ["config.yaml"],
  );
  assert.deepEqual(exportConflicts({ token: 1, folder: "/f", files: [] }), []);
});

test("API 키 상태: 있음·없음·읽지 못함을 나눠 보이고, 읽지 못하면 이유를 함께 둔다(값은 보이지 않는다)", () => {
  const key = (source: "keychain" | "env", state: object, name = "anthropic") => ({ name, source, providers: ["a"], state });
  assert.deepEqual(apiKeyText(key("keychain", { kind: "present" })), { label: "넣어 둠", tone: "ok", reason: null });
  assert.deepEqual(apiKeyText(key("keychain", { kind: "missing" })), { label: "아직 없음", tone: "warn", reason: null });
  const locked = apiKeyText(key("keychain", { kind: "unreadable", reason: "보안 저장소의 `keychain:anthropic` 를 다루지 못했다: locked" }));
  assert.equal(locked.label, "읽지 못함");
  assert.equal(locked.tone, "error");
  assert.equal(locked.reason, "보안 저장소의 `keychain:anthropic` 를 다루지 못했다: locked");
  assert.deepEqual(apiKeyText(key("env", { kind: "present" }, "MY_KEY")), {
    label: "환경 변수 MY_KEY 에서 읽어요",
    tone: "ok",
    reason: null,
  });
  assert.equal(apiKeyText(key("env", { kind: "missing" }, "MY_KEY")).label, "환경 변수 MY_KEY 가 없어요");
  const env = apiKeyText(key("env", { kind: "unreadable", reason: "UTF-8 이 아니다" }, "MY_KEY"));
  assert.deepEqual(env, { label: "환경 변수 MY_KEY 를 읽지 못함", tone: "error", reason: "UTF-8 이 아니다" });
});

const debug = (over = {}) => ({ active: false, until: null, until_local: null, unavailable: false, key: "logging.content_debug_until", ...over });

test("내용 디버그: 켜져 있으면 끝 시각과 끄기, 꺼져 있으면 1시간·24시간 켜기", () => {
  assert.deepEqual(contentDebugView(debug()), {
    text: "꺼져 있어요. 받아쓴 내용은 로그에 남지 않아요.",
    tone: "info",
    canTurnOn: true,
    canTurnOff: false,
  });
  const on = contentDebugView(debug({ active: true, until: "x", until_local: "2026-10-14 15:00" }));
  assert.equal(on.tone, "warn");
  assert.ok(on.text.includes("2026-10-14 15:00"));
  assert.equal(on.canTurnOff, true);
  // 켜져 있어도 시간을 다시 고를 수 있다(지금부터 다시 센다).
  assert.equal(on.canTurnOn, true);
  // 지난 끝 시각은 꺼진 것이다(앱은 값을 지우지 않는다).
  assert.equal(contentDebugView(debug({ until: "x", until_local: "2026-10-01 09:00" })).canTurnOff, false);
  assert.equal(contentDebugView(debug({ unavailable: true })).canTurnOn, false);
});
