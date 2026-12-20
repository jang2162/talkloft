// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  apiKeyLabels,
  apiKeyText,
  changeSourceLabel,
  contentDebugView,
  deviceOptions,
  exportConflicts,
  fieldErrorMessage,
  fieldErrorText,
  hotkeyText,
  hotkeyTitles,
  yieldsToText,
  languages,
  languageLabel,
  partLabel,
  previewSummary,
  savedMessage,
  apiTransmissionText,
  apiKeyReady,
  apiTransmissionNotice,
  listModelsOnOpen,
  localServerInstall,
  chainText,
  foundServers,
  keyCheckText,
  llmMethods,
  llmFieldDimmed,
  llmMethodLabel,
  localModelChoices,
  lowMemoryWarning,
  modelListFailureText,
  profileLlmText,
} from "./screen.ts";
import type { FieldError, FieldErrorCode, YieldView } from "../bindings.ts";
import { setLang } from "../i18n/index.ts";
import { fieldErrors as koFieldErrors } from "../i18n/ko/fieldErrors.ts";
import { readFileSync } from "node:fs";

test("단축키 칸 문구: 없으면 「없음」, 이름은 사람이 읽는 키", () => {
  assert.equal(hotkeyText({ action: "paste_last", keys: null, origin: "default" }, true), "없음");
  assert.equal(hotkeyText({ action: "record", keys: "right_option", origin: "default" }, true), "오른쪽 ⌥ Option");
  assert.equal(hotkeyTitles().record, "녹음");
  assert.equal(hotkeyTitles().edit_selection, "선택 텍스트 고치기");
  assert.equal(hotkeyTitles().preview_once, "이번만 미리보기");
  assert.equal(hotkeyTitles().finish_recording, "녹음 끝내고 제출");
  assert.equal(Object.keys(hotkeyTitles()).length, 11);
});

test("겹친 단축키: 진 줄의 까닭과 거부 문구가 상대의 이름을 말한다", () => {
  const profiles = [{ id: "work", name: "업무", name_is_default: false }];
  const cases: [YieldView, string, string, string, string][] = [
    [
      { kind: "hotkey", name: "cancel" },
      "녹음·처리 취소와 같은 키라서 지금은 쓰지 않아요",
      "녹음·처리 취소에서 이미 쓰는 키예요",
      "Not used now: same key as Cancel recording or processing",
      "Already used by Cancel recording or processing",
    ],
    [
      { kind: "hotkey", name: "finish_recording" },
      "녹음 끝내고 제출과 같은 키라서 지금은 쓰지 않아요",
      "녹음 끝내고 제출에서 이미 쓰는 키예요",
      "Not used now: same key as Finish and submit",
      "Already used by Finish and submit",
    ],
    [
      { kind: "profile", id: "work" },
      "업무 프로필과 같은 키라서 지금은 쓰지 않아요",
      "업무 프로필에서 이미 쓰는 키예요",
      "Not used now: same key as the 업무 profile",
      "Already used by the 업무 profile",
    ],
    [
      { kind: "drop_selection" },
      "선택 텍스트 빼기와 같은 키라서 지금은 쓰지 않아요",
      "선택 텍스트 빼기에서 이미 쓰는 키예요",
      "Not used now: same key as Remove selected text",
      "Already used by Remove selected text",
    ],
  ];
  const refused = (by: YieldView): FieldError => ({
    part: "config",
    path: "hotkeys.preview_once",
    message: "셸 문장",
    code: { kind: "hotkey_taken", by },
  });
  for (const [by, koReason, koTaken] of cases) {
    assert.equal(yieldsToText(by, profiles), koReason);
    assert.equal(fieldErrorMessage(refused(by), profiles), koTaken);
    assert.deepEqual(savedMessage({ status: "rejected", errors: [refused(by)] }, profiles).details, [
      `hotkeys.preview_once: ${koTaken}`,
    ]);
  }
  setLang("en");
  try {
    for (const [by, , , enReason, enTaken] of cases) {
      assert.equal(yieldsToText(by, profiles), enReason);
      assert.equal(fieldErrorMessage(refused(by), profiles), enTaken);
    }
  } finally {
    setLang("ko");
  }
  // 프로필 목록이 없는 화면에서는 `id` 로 부른다.
  assert.equal(fieldErrorMessage(refused({ kind: "profile", id: "work" })), "work 프로필에서 이미 쓰는 키예요");
});

test("언어: 한국어, 영어, 자동 감지(null)", () => {
  assert.deepEqual(
    languages().map((l) => l.value),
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

test("칸 거절 코드: 한국어 사전은 셸 문장과 같다(줄 이름을 보이는 hotkey_taken 만 다르다)", () => {
  // 셸 `field_error.rs` 의 `shell_sentences_match_the_committed_list` 가 이 파일이 셸 문장과 같은지 본다.
  const shell: { code: FieldErrorCode; message: string }[] = JSON.parse(
    readFileSync(new URL("../i18n/ko/fieldErrors.shell.json", import.meta.url), "utf8"),
  );
  assert.deepEqual(shell.map((e) => e.code.kind).sort(), Object.keys(koFieldErrors).sort(), "셸 목록과 한국어 사전의 kind");
  const error = (code: FieldErrorCode): FieldError => ({ part: "config", path: "", message: "셸 문장", code });
  const same = shell.filter((e) => e.code.kind !== "hotkey_taken");
  assert.equal(same.length, 50);
  for (const { code, message } of same) assert.equal(fieldErrorMessage(error(code)), message, code.kind);
});

test("칸 거절 코드: 영어 화면은 영어, 코드가 없으면 셸 문장 그대로", () => {
  const cases: [FieldErrorCode, string, string][] = [
    [{ kind: "keys_empty" }, "단축키 표기가 비었다", "The shortcut is empty"],
    [{ kind: "keys_empty_part" }, "`+`로 나눈 단축키 표기에 빈 칸이 있다", "The shortcut has an empty part between `+` signs"],
    [{ kind: "keys_unknown", notation: "x" }, "handy-keys가 읽지 못하는 단축키 표기다: x", "This shortcut isn't recognized: x"],
    [{ kind: "unknown_hotkey_mode", value: "x" }, "모르는 방식 `x`", "Unknown mode `x`"],
    [{ kind: "unknown_model", model: "x" }, "모델 `x` 은 카탈로그에 없다", "Model `x` isn't in the catalog"],
    [{ kind: "unknown_quant", model: "x", quant: "q8" }, "모델 `x` 에 양자화 `q8` 가 없다", "Model `x` has no quantization `q8`"],
    [{ kind: "url_invalid" }, "base_url 이 올바른 http(s) 주소가 아니다", "The address must start with http:// or https:// and include a host"],
    [
      { kind: "id_taken", id: "x" },
      "`x` 는 이미 있는 프로필이나 남은 이 기기 단축키 덮어쓰기와 겹친다(대소문자 무시)",
      "`x` matches an existing profile or a leftover per-device shortcut override (case-insensitive)",
    ],
    [{ kind: "no_remote_server" }, "원격 서버 주소와 모델을 먼저 저장한다", "Save the remote server address and model first"],
    [
      { kind: "profile_no_remote_server" },
      "설정 화면의 음성 인식(STT) 방식에서 원격 서버를 먼저 저장한다",
      "Save a remote server first in General › Speech Recognition",
    ],
    [
      { kind: "typing_key" },
      "수정 키(ctrl·option·cmd 등. shift 만으로는 안 된다) 없이 누르는 키는 F 키만 늘 등록되는 단축키로 쓸 수 있다. 그 키를 어느 앱에서도 칠 수 없게 되기 때문이다. 수정 키와 함께 쓴다",
      "Without a modifier key (ctrl, option, cmd, etc.; shift alone doesn't count), only F keys can be always-on shortcuts, because the key could no longer be typed in any app. Use it with a modifier key",
    ],
    [
      { kind: "mouse_button" },
      "마우스 왼쪽·오른쪽 단추는 수정 키(ctrl·option·cmd 등. shift 만으로는 안 된다) 없이 늘 등록되는 단축키로 쓸 수 없다",
      "The left and right mouse buttons can't be always-on shortcuts without a modifier key (ctrl, option, cmd, etc.; shift alone doesn't count)",
    ],
    [
      { kind: "panel_editor_key" },
      "미리보기 에디터가 쓰는 키(복사·붙여넣기·되돌리기·입력·프로필 번호 등)는 패널 단축키로 쓸 수 없다",
      "Keys the preview editor uses (copy, paste, undo, insert, profile numbers, etc.) can't be panel shortcuts",
    ],
    // 가져오기의 새 꼴 밖 릴레이 ID: 키와 할 일(ID 를 꼴 안으로 바꿔 다시 가져오기)을 두 언어로 말한다.
    [
      { kind: "new_relay_id", id: "My.Relay" },
      "가져올 설정의 릴레이 ID 가 꼴 밖이라 아무것도 가져오지 않았다: `pipeline.relays.My.Relay`. 가져올 파일에서 그 ID 를 영문 소문자·숫자·`-`·`_` 1~32자(예: `home`)로 바꿔 다시 가져온다",
      "Nothing was imported: the relay ID in `pipeline.relays.My.Relay` is not 1–32 lowercase letters, digits, `-` or `_`. Change that ID in the file you import (for example to `home`) and import again",
    ],
  ];
  const error = (code: FieldErrorCode | null, message = "셸 문장"): FieldError => ({ part: "config", path: "ui.language", message, code });
  for (const [code, ko] of cases) assert.equal(fieldErrorMessage(error(code)), ko, code.kind);
  assert.equal(fieldErrorText(error({ kind: "unknown_ui_language", value: "fr" })), "ui.language: 모르는 화면 언어 `fr`");
  assert.equal(fieldErrorMessage(error(null, "겹친다")), "겹친다");
  setLang("en");
  try {
    for (const [code, , en] of cases) assert.equal(fieldErrorMessage(error(code)), en, code.kind);
    assert.equal(fieldErrorText(error({ kind: "unknown_ui_language", value: "fr" })), "ui.language: Unknown display language `fr`");
    assert.equal(fieldErrorMessage(error(null, "겹친다")), "겹친다", "코드 없는 진단은 한국어 그대로(D-70)");
  } finally {
    setLang("ko");
  }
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
  assert.equal(changeSourceLabel("playground"), "플레이그라운드");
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

test("API 키 줄: 주 줄은 쓰는 제공자 이름이고, keychain·env 참조는 「자세히」 몫으로 따로 낸다(D-68)", () => {
  const key = (source: "keychain" | "env", providers: string[], name = "anthropic") => ({
    name,
    source,
    providers,
    state: { kind: "present" },
  });
  const one = apiKeyLabels(key("keychain", ["anthropic-fast"]));
  assert.deepEqual(one, { title: "anthropic-fast", reference: "keychain:anthropic", input: "anthropic-fast 키" });
  assert.ok(!one.title.includes("keychain"));
  assert.deepEqual(apiKeyLabels(key("keychain", ["anthropic-fast", "anthropic-slow"])).title, "anthropic-fast, anthropic-slow");
  assert.deepEqual(apiKeyLabels(key("env", ["remote"], "STT_KEY")), {
    title: "remote",
    reference: "env:STT_KEY",
    input: "remote 키",
  });
  assert.equal(apiKeyLabels(key("keychain", [])).title, "anthropic");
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

test("API 키 상태: 다른 서버에서 받은 토큰은 「아직 없음」이 아니라 다시 연결하라고 알린다(D-93)", () => {
  const key = { name: "relay-home", source: "keychain" as const, providers: ["gate", "gw"], other_server: ["gate"], state: { kind: "other_server" as const } };
  assert.deepEqual(apiKeyText(key), {
    label: "다른 서버",
    tone: "error",
    reason: "이 주소는 토큰을 받은 서버가 아니에요. 릴레이에 다시 연결하세요. (해당 제공자: gate)",
  });
  assert.equal(remoteCheckText({ kind: "token_other_server" }).text, "이 주소는 토큰을 받은 서버가 아니에요. 릴레이에 다시 연결하세요.");
});

test("API 키 상태: 앱이 쓰는 이름과 읽지 못한 릴레이 토큰은 「아직 없음」이 아니다(D-94)", () => {
  const key = (kind: "reserved" | "token_unreadable") => ({ name: "n", source: "keychain" as const, providers: ["gw"], other_server: [], state: { kind } });
  const reserved = "이 이름은 앱이 쓰는 자리라 키로 쓸 수 없어요. 다른 이름을 쓰세요.";
  const unreadable = "토큰을 읽지 못했어요. 릴레이에 다시 연결하세요.";
  assert.equal(apiKeyText(key("reserved")).reason, reserved);
  assert.equal(apiKeyText(key("token_unreadable")).reason, unreadable);
  assert.equal(remoteCheckText({ kind: "secret_name_reserved" }).text, reserved);
  assert.equal(remoteCheckText({ kind: "token_unreadable" }).text, unreadable);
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

// --- 정리 방식(LLM) ---

const METHODS = ["api_then_local", "local_only", "api_only", "no_llm"];

test("정리 방식: 네 가지가 설계 표 순서, 저장된 체인이 다르면 「사용자 지정」과 그 체인", () => {
  assert.deepEqual(
    llmMethods().map((m) => m.value),
    METHODS,
  );
  assert.equal(llmMethodLabel("api_then_local", ["anthropic-fast", "local"]), "API 먼저, 실패하면 로컬");
  assert.equal(llmMethodLabel("no_llm", []), "LLM 없이");
  assert.equal(llmMethodLabel(null, ["local", "anthropic-fast"]), "사용자 지정 ([local, anthropic-fast])");
  assert.equal(chainText([]), "[]");
});

test("메모리 경고: 로컬을 쓰는 방식이고 24GB 미만으로 판정됐을 때만", () => {
  const shown = METHODS.filter((m) => lowMemoryWarning(m, true));
  assert.deepEqual(shown, ["api_then_local", "local_only"]);
  for (const m of METHODS) {
    assert.equal(lowMemoryWarning(m, false), false, m);
    // 판정하지 못했으면(macOS 가 아니거나 읽지 못함) 보이지 않는다.
    assert.equal(lowMemoryWarning(m, null), false, m);
  }
  // 「사용자 지정」은 어느 제공자를 쓰는지 화면이 판단하지 않는다.
  assert.equal(lowMemoryWarning(null, true), false);
});

test("전송 안내: API 를 쓰는 방식일 때만, 1단계와 같은 표현", () => {
  assert.deepEqual(
    METHODS.filter((m) => apiTransmissionNotice(m)),
    ["api_then_local", "api_only"],
  );
  assert.equal(apiTransmissionNotice(null), false);
  assert.match(apiTransmissionText(), /받아쓴 텍스트/);
});

test("쓰지 않는 칸은 흐리게(숨기지 않음), 사용자 지정이면 흐리게 하지 않는다", () => {
  const dim = (m) => [llmFieldDimmed(m, "api"), llmFieldDimmed(m, "local")];
  assert.deepEqual(dim("api_then_local"), [false, false]);
  assert.deepEqual(dim("local_only"), [true, false]);
  assert.deepEqual(dim("api_only"), [false, true]);
  assert.deepEqual(dim("no_llm"), [true, true]);
  assert.deepEqual(dim(null), [false, false]);
});

test("자기 체인을 가진 프로필과 정리 안 하는 프로필 줄", () => {
  assert.equal(
    profileLlmText({ id: "ai_coding", name: "AI 코딩 도구", cleanup: true, chain: ["local"] }),
    "AI 코딩 도구: [local]",
  );
  assert.equal(profileLlmText({ id: "messenger", name: "메신저", cleanup: false, chain: ["local"] }), "메신저: 정리 안 함");
});

test("찾기 결과: 응답한 서버만, 없으면 none", () => {
  const probes = [
    { name: "Ollama", base_url: "http://localhost:11434/v1", result: { kind: "failed", reason: "connect" } },
    { name: "LM Studio", base_url: "http://localhost:1234/v1", result: { kind: "listed", models: ["qwen3:8b"] } },
  ];
  assert.deepEqual(foundServers(probes), {
    found: [{ name: "LM Studio", baseUrl: "http://localhost:1234/v1", models: ["qwen3:8b"] }],
    none: false,
  });
  assert.deepEqual(foundServers([probes[0]]), { found: [], none: true });
  for (const reason of ["invalid_url", "timeout", "connect", "status", "not_openai_compatible", "request"]) {
    assert.ok(modelListFailureText(reason), reason);
  }
});

test("로컬 모델 칸: 목록이면 고르기(지금 모델이 없으면 끝에), 못 받으면 글칸과 이유", () => {
  assert.deepEqual(localModelChoices({ kind: "listed", models: ["a", "b"] }, "b"), { kind: "list", models: ["a", "b"] });
  assert.deepEqual(localModelChoices({ kind: "listed", models: ["a"] }, "gemma4:e4b"), {
    kind: "list",
    models: ["a", "gemma4:e4b"],
  });
  assert.deepEqual(localModelChoices(null, "a"), { kind: "text", reason: null });
  assert.deepEqual(localModelChoices({ kind: "failed", reason: "connect" }, "a"), {
    kind: "text",
    reason: "서버가 켜져 있지 않아요",
  });
});

test("키 확인 결과: 통과는 ok, 키·모델 문제는 error, 확인 못 함은 warn(키는 저장됨)", () => {
  assert.equal(keyCheckText({ kind: "valid" }).tone, "ok");
  assert.equal(keyCheckText({ kind: "invalid_key" }).tone, "error");
  const model = keyCheckText({ kind: "model_not_found", model: "claude-x" });
  assert.equal(model.tone, "error");
  assert.match(model.text, /claude-x/);
  assert.equal(keyCheckText({ kind: "unreachable" }).tone, "warn");
  assert.match(keyCheckText({ kind: "failed", detail: "http 529" }).text, /http 529/);
  for (const check of [{ kind: "invalid_key" }, { kind: "unreachable" }, { kind: "not_configured" }]) {
    assert.match(keyCheckText(check).text, /저장했/, check.kind);
  }
});

test("묶음을 열 때 모델 목록은 방식이 로컬을 쓸 때만, 저장된 주소를 한 번", () => {
  const url = "http://192.168.0.5:11434/v1";
  assert.deepEqual(
    METHODS.filter((m) => listModelsOnOpen(m, url, null)),
    ["api_then_local", "local_only"],
  );
  // 사용자 지정·주소 없음은 보내지 않는다.
  assert.equal(listModelsOnOpen(null, url, null), false);
  assert.equal(listModelsOnOpen("local_only", null, null), false);
  // 같은 주소는 다시 읽지 않는다(다른 곳에서 바뀐 설정을 다시 읽어도). 주소가 바뀌면 읽는다.
  assert.equal(listModelsOnOpen("local_only", url, url), false);
  assert.equal(listModelsOnOpen("local_only", "http://localhost:1234/v1", url), true);
});

test("설치 안내 링크는 서버 이름만 넘긴다(주소는 백엔드 고정)", () => {
  assert.deepEqual(
    localServerInstall().map((i) => i.server),
    ["ollama", "lm_studio"],
  );
  assert.ok(localServerInstall().every((i) => !("url" in i)));
});

test("다시 실행: keychain 키가 이미 있으면 다시 넣지 않고 API 를 고를 수 있다", () => {
  const llm = { api_key: "anthropic", api_key_env: false };
  const key = (state, source = "keychain", name = "anthropic") => ({ name, source, providers: ["anthropic-fast"], state });
  assert.equal(apiKeyReady([key({ kind: "present" })], llm), true);
  assert.equal(apiKeyReady([key({ kind: "missing" })], llm), false);
  assert.equal(apiKeyReady([key({ kind: "unreadable", reason: "locked" })], llm), false);
  assert.equal(apiKeyReady([key({ kind: "present" }, "keychain", "openai")], llm), false);
  assert.equal(apiKeyReady(null, llm), false);
  // 환경 변수 참조는 원래 「API만 쓰기」 단추가 따로 있다.
  assert.equal(apiKeyReady([key({ kind: "present" }, "env")], { api_key: "anthropic", api_key_env: true }), false);
});

test("키 확인: 설정을 읽지 못했어도 키는 저장했다고 알린다", () => {
  const view = keyCheckText({ kind: "settings_unreadable" });
  assert.equal(view.tone, "warn");
  assert.match(view.text, /저장했/);
});

// --- 프로필 (config.md 「설정 화면: 프로필」, D-49) ---------------------------------------------

import {
  appChoices,
  appLabel,
  deleteConfirmText,
  hotkeyOverrideText,
  installedMatches,
  loadsAnotherModelText,
  matchedAppsText,
  noMatchingAppText,
  profileLanguages,
  profileLlmMethods,
  PROFILE_MODEL_CUSTOM,
  PROFILE_MODEL_FOLLOW,
  profileOrderText,
  profileEffectiveMethod,
  profileHotkeyText,
  profileLanguageChoice,
  profileLlmMethodLabel,
  profileModelNeedsDownload,
  profileModelValue,
  profileName,
} from "./screen.ts";

const installed = [
  { name: "Slack", bundle_id: "com.tinyspeck.slackmacgap" },
  { name: "카카오톡", bundle_id: "com.kakao.KakaoTalkMac" },
  { name: "Mail", bundle_id: "com.apple.mail" },
];

test("프로필 이름: 없으면 id, 목록 위 한 줄은 매칭 순서를 말한다", () => {
  assert.equal(profileName({ id: "messenger", name: null }), "messenger");
  assert.equal(profileName({ id: "messenger", name: "메신저" }), "메신저");
  assert.match(profileOrderText(), /위에서부터 처음 맞는/);
});

test("정리 방식 다섯: 따름·체인 셋·정리 안 함, 넷과 다른 체인은 사용자 지정", () => {
  assert.deepEqual(
    profileLlmMethods().map((m) => m.value),
    ["follow", "api_then_local", "local_only", "api_only", "off"],
  );
  assert.equal(profileLlmMethodLabel("follow", null), "기본 설정 따름");
  assert.equal(profileLlmMethodLabel("off", ["local"]), "정리 안 함");
  assert.equal(profileLlmMethodLabel(null, ["local", "anthropic-fast"]), "사용자 지정 ([local, anthropic-fast])");
  assert.equal(profileLlmMethodLabel(null, []), "사용자 지정 ([])");
});

test("전송 안내·메모리 경고는 프로필이 실제로 쓰는 방식으로 정한다(따름이면 설정 화면의 방식)", () => {
  assert.equal(profileEffectiveMethod("follow", "api_only"), "api_only");
  assert.equal(profileEffectiveMethod("follow", null), null);
  assert.equal(profileEffectiveMethod("local_only", "api_only"), "local_only");
  assert.equal(profileEffectiveMethod("off", "api_only"), null);
  assert.equal(profileEffectiveMethod(null, "api_only"), null);
  // D-48 칸과 같은 판정 함수에 넘긴다.
  assert.ok(apiTransmissionNotice(profileEffectiveMethod("follow", "api_then_local")));
  assert.ok(!apiTransmissionNotice(profileEffectiveMethod("off", "api_then_local")));
  assert.ok(lowMemoryWarning(profileEffectiveMethod("local_only", "api_only"), true));
  assert.ok(!lowMemoryWarning(profileEffectiveMethod("api_only", "local_only"), true));
});

test("언어: 기본 따름(키 없음)·한국어·영어·자동 감지(null), 가져온 다른 값은 그대로", () => {
  assert.deepEqual(
    profileLanguages().map((l) => l.value),
    ["follow", "ko", "en", "auto"],
  );
  assert.equal(profileLanguageChoice({ follows: true, value: null }), "follow");
  assert.equal(profileLanguageChoice({ follows: false, value: null }), "auto");
  assert.equal(profileLanguageChoice({ follows: false, value: "en" }), "en");
  assert.equal(profileLanguageChoice({ follows: false, value: "ja" }), null);
});

test("대상 앱: 설치된 앱이면 이름, 아니면 번들 ID 그대로(대소문자 무시), 고른 앱은 목록에서 뺀다", () => {
  assert.equal(appLabel("COM.APPLE.MAIL", installed), "Mail");
  assert.equal(appLabel("com.hnc.Discord", installed), "com.hnc.Discord");
  assert.deepEqual(
    appChoices(installed, ["com.apple.Mail"]).map((a) => a.name),
    ["Slack", "카카오톡"],
  );
});

test("7단계: 프로필의 번들 ID 중 설치된 앱 이름, 없으면 「맞는 앱이 없다」", () => {
  // 번들 ID 는 대소문자를 가리지 않고 맞춘다(config.md 「profiles.yaml」).
  const messenger = ["com.tinyspeck.slackmacgap", "COM.KAKAO.KAKAOTALKMAC", "com.hnc.Discord"];
  assert.deepEqual(installedMatches(messenger, installed), ["Slack", "카카오톡"]);
  assert.equal(matchedAppsText(messenger, installed), "Slack, 카카오톡");
  assert.equal(matchedAppsText(["com.apple.Terminal"], installed), noMatchingAppText());
  assert.equal(matchedAppsText([], []), noMatchingAppText());
});

test("전용 단축키와 이 기기 덮어쓰기 문구", () => {
  assert.equal(profileHotkeyText({ hotkey: null }, true), "없음");
  assert.equal(profileHotkeyText({ hotkey: "right_cmd" }, true), "오른쪽 ⌘ Command");
  assert.match(hotkeyOverrideText({ keys: null }, true), /꺼 두었어요/);
  assert.match(hotkeyOverrideText({ keys: "ctrl+alt+j" }, true), /덮어써요/);
});

test("지우기 확인: 기본 프로필이면 D-49 문장을 넣고, 덮어쓰기가 있으면 남는다고 알린다", () => {
  const base = { id: "messenger", name: "메신저", is_default: false, hotkey_override: null };
  assert.equal(deleteConfirmText(base), "「메신저」 프로필을 지울까요?");
  assert.match(
    deleteConfirmText({ ...base, is_default: true }),
    /기본 프로필이 없어지면 맞는 프로필이 없는 앱은 기본 설정으로 받아써요/,
  );
  assert.match(deleteConfirmText({ ...base, hotkey_override: { keys: null } }), /덮어쓰기는 남아요/);
});

test("STT 모델 칸: 따름은 빈 값, 카탈로그 모델은 카탈로그 표기, 그 밖은 사용자 지정. 받지 않았으면 받기", () => {
  const catalog = [{ id: "whisper-small", name: "Whisper small", size_bytes: 1, korean_and_english: true, current: false }];
  const stt = { provider: null, model: null, custom: false, loads_another_model: false, model_ready: null };
  assert.equal(profileModelValue(stt, catalog), PROFILE_MODEL_FOLLOW);
  assert.equal(profileModelValue({ ...stt, provider: "local-whisper-small", model: "Whisper-Small" }, catalog), "whisper-small");
  assert.equal(profileModelValue({ ...stt, provider: "mine", custom: true }, catalog), PROFILE_MODEL_CUSTOM);
  assert.ok(profileModelNeedsDownload({ ...stt, model_ready: false }));
  assert.ok(!profileModelNeedsDownload({ ...stt, model_ready: true }));
  assert.ok(!profileModelNeedsDownload(stt));
  assert.match(loadsAnotherModelText(), /첫 결과가 늦어져요/);
});

// --- 음성 인식(STT) 방식 (D-55) -------------------------------------------------------------------

import {
  localOnThisDevice,
  localTransmissionText,
  profileSpeechModes,
  profileModelDimmed,
  profileModelNote,
  profileSpeechText,
  profileSpeechValue,
  remoteFallbackModelText,
  remoteOnlyModelText,
  remoteCheckText,
  remoteFieldsDimmed,
  remoteFirstWithoutModel,
  speechModes,
  speechModeLabel,
  sttDisclosureText,
  profileRemoteOption,
  remoteKindSplit,
  remoteKindWrites,
  shownRemoteKind,
  loadsAnotherModelText as loadsText,
} from "./screen.ts";

test("STT 방식 셋과 프로필의 「기본 방식 따름」", () => {
  assert.deepEqual(
    speechModes().map((m) => m.value),
    ["local", "remote_first", "remote_only"],
  );
  assert.equal(speechModeLabel("remote_first"), "원격 먼저, 실패하면 이 기기");
  assert.equal(profileSpeechModes()[0].value, null);
  assert.equal(profileSpeechModes()[0].label, "기본 방식 따름");
  assert.equal(profileSpeechText({ id: "m", name: "메신저", mode: "remote_only" }), "메신저: 원격만");
});

test("원격 칸은 방식이 원격을 쓰지 않을 때만 흐리다", () => {
  assert.equal(remoteFieldsDimmed("local"), true);
  assert.equal(remoteFieldsDimmed("remote_first"), false);
  assert.equal(remoteFieldsDimmed("remote_only"), false);
});

test("STT 전송 표시는 host SttDisclosure 로 고른다: 없으면 숨기고, 루프백이면 이 기기, 아니면 나가는 것과 곳", () => {
  const own = {
    provider: "home",
    destination: { kind: "own_server" as const },
    host: "100.64.0.10",
    audio: true,
    vocabulary: true,
    selection_terms: false,
    context: true,
    retention: "unknown" as const,
  };
  assert.equal(sttDisclosureText(null), null);
  assert.equal(sttDisclosureText(own), "말한 오디오와 사전 용어·앞 문장이 100.64.0.10로 전송돼요.");
  assert.equal(sttDisclosureText({ ...own, vocabulary: false }), "말한 오디오와 앞 문장이 100.64.0.10로 전송돼요.");
  // 기기 stt.use_vocabulary 가 꺼져 있으면 host 가 vocabulary 를 거짓으로 준다(E 리뷰 이월). 선택 용어는 따로 보인다.
  assert.equal(
    sttDisclosureText({ ...own, vocabulary: false, selection_terms: true }),
    "말한 오디오와 선택한 글의 용어·앞 문장이 100.64.0.10로 전송돼요.",
  );
  assert.match(sttDisclosureText({ ...own, destination: { kind: "this_device" }, audio: false }) ?? "", /이 기기의 서버/);

  const deepgram = {
    ...own,
    provider: "deepgram",
    destination: { kind: "cloud" as const, vendor: "deepgram" },
    host: "api.deepgram.com",
    context: false,
    retention: "not_stored" as const,
  };
  assert.equal(
    sttDisclosureText(deepgram),
    "말한 오디오와 사전 용어가 Deepgram(api.deepgram.com, 클라우드)로 전송돼요. 학습에 쓰지 않도록 요청해요.",
  );
  const eleven = {
    ...deepgram,
    provider: "elevenlabs",
    destination: { kind: "cloud" as const, vendor: "elevenlabs" },
    host: "api.elevenlabs.io",
    vocabulary: false,
    retention: "vendor_policy" as const,
  };
  assert.equal(
    sttDisclosureText(eleven),
    "말한 오디오가 ElevenLabs(api.elevenlabs.io, 클라우드)로 전송돼요. ElevenLabs 정책대로 기록이 남아요.",
  );
  assert.match(sttDisclosureText({ ...eleven, retention: "not_stored" }) ?? "", /기록을 남기지 않도록/);
  setLang("en");
  try {
    assert.equal(
      sttDisclosureText(own),
      "Your audio, dictionary terms, and preceding text are sent to 100.64.0.10.",
    );
    assert.equal(
      sttDisclosureText(eleven),
      "Your audio is sent to ElevenLabs (api.elevenlabs.io, cloud). Records are kept according to the ElevenLabs data policy.",
    );
  } finally {
    setLang("ko");
  }
});

test("원격 종류 칸: 셋, 보일 종류, 「내 서버」가 없으면 쓰지 않는다", () => {
  assert.deepEqual(
    remoteKindSplit().map((k) => [k.value, k.label]),
    [
      ["own_server", "내 서버"],
      ["deepgram", "Deepgram"],
      ["elevenlabs", "ElevenLabs"],
    ],
  );
  assert.equal(shownRemoteKind(null, null), "own_server");
  assert.equal(shownRemoteKind("deepgram", null), "deepgram");
  assert.equal(shownRemoteKind("deepgram", "own_server"), "own_server");
  assert.equal(remoteKindWrites("own_server", [{ id: "dg", kind: "deepgram" }]), false);
  assert.equal(remoteKindWrites("own_server", [{ id: "home", kind: "own_server" }]), true);
  assert.equal(remoteKindWrites("elevenlabs", []), true, "클라우드는 없으면 만든다");
  assert.equal(profileRemoteOption({ id: "home", kind: "own_server" }), "home (내 서버)");
});

test("원격 먼저에서 이 기기 모델을 받지 않았으면 안내한다(판정 못 했으면 보이지 않는다)", () => {
  assert.equal(remoteFirstWithoutModel("remote_first", false), true);
  assert.equal(remoteFirstWithoutModel("remote_first", true), false);
  assert.equal(remoteFirstWithoutModel("remote_first", null), false);
  assert.equal(remoteFirstWithoutModel("remote_only", false), false);
  assert.equal(remoteFirstWithoutModel("local", false), false);
});

test("연결 확인 결과는 분류마다 문구가 다르다", () => {
  const connected = remoteCheckText({ kind: "connected", elapsed_ms: 1234 });
  assert.equal(connected.tone, "ok");
  assert.equal(connected.text, "연결됐어요 (1.2초)");
  assert.match(remoteCheckText({ kind: "auth_failed", status: 401 }).text, /인증.*401/);
  assert.match(remoteCheckText({ kind: "not_found" }).text, /\/v1/);
  assert.match(remoteCheckText({ kind: "server_error", status: 503 }).text, /503/);
  const kinds = [
    "connect_failed",
    "timed_out",
    "malformed_response",
    "missing_key",
    "invalid_address",
    "not_configured",
  ] as const;
  const texts = new Set(kinds.map((kind) => remoteCheckText({ kind }).text));
  assert.equal(texts.size, kinds.length);
  for (const kind of kinds) assert.notEqual(remoteCheckText({ kind }).tone, "ok", kind);
  // 「키가 없음」은 그 제공자의 키 이름을, 모르면 이 서버의 키를 말한다. 응답 모양은 클라우드면 다른 문구다.
  assert.match(remoteCheckText({ kind: "missing_key" }).text, /remote-stt/);
  assert.match(remoteCheckText({ kind: "missing_key" }, { key: "deepgram", cloud: true }).text, /deepgram 키/);
  assert.match(remoteCheckText({ kind: "missing_key" }, { key: null, cloud: false }).text, /이 서버의 키/);
  assert.notEqual(
    remoteCheckText({ kind: "malformed_response" }, { key: null, cloud: true }).text,
    remoteCheckText({ kind: "malformed_response" }).text,
  );
});

test("프로필 STT 모델 칸: 원격 먼저면 폴백, 원격만이면 쓰지 않고 흐림, 이 기기만은 올리기 안내", () => {
  const stt = (effective_mode: "local" | "remote_first" | "remote_only", loads_another_model = false) => ({
    provider: null,
    model: null,
    custom: false,
    loads_another_model,
    model_ready: null,
    mode: null,
    effective_mode,
  });
  assert.equal(profileModelNote(stt("remote_first")), remoteFallbackModelText());
  assert.equal(profileModelNote(stt("remote_only")), remoteOnlyModelText());
  assert.equal(profileModelNote(stt("local", true)), loadsText());
  assert.equal(profileModelNote(stt("local")), null);
  assert.equal(profileModelDimmed(stt("remote_only")), true);
  assert.equal(profileModelDimmed(stt("remote_first")), false);
  assert.equal(profileSpeechValue({ ...stt("local"), mode: null }), "");
  assert.equal(profileSpeechValue({ ...stt("local"), mode: "local" }), "local");
});

test("정리 방식: 메모리 경고는 자체 서버가 이 기기일 때만, 원격 주소면 호스트로 전송 표시", () => {
  const here = { local_base_url: "http://localhost:11434/v1", local_loopback: true, local_host: "localhost" };
  const none = { local_base_url: null, local_loopback: false, local_host: null };
  const away = { local_base_url: "http://100.64.0.10:11434/v1", local_loopback: false, local_host: "100.64.0.10" };
  assert.equal(localOnThisDevice(here), true);
  assert.equal(localOnThisDevice(none), true);
  assert.equal(localOnThisDevice(away), false);
  assert.equal(lowMemoryWarning("local_only", true, localOnThisDevice(here)), true);
  assert.equal(lowMemoryWarning("local_only", true, localOnThisDevice(away)), false);
  assert.equal(localTransmissionText("local_only", here), null);
  assert.equal(localTransmissionText("api_only", away), null);
  assert.match(localTransmissionText("api_then_local", away) ?? "", /100\.64\.0\.10로 전송돼요/);
});
