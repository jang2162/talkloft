// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { InstalledAppView, ProfileView } from "../bindings.ts";
import {
  altArrowMove,
  copyName,
  createdId,
  deleteAnnouncement,
  dialogErrors,
  dropSlot,
  dropTarget,
  effectiveHotkey,
  moveAnnouncement,
  objectParticle,
  previewOrder,
  profileListLine,
  profileNameCommit,
  profileSummary,
  profileTextCommit,
  selectionAfterDelete,
  shadowedBy,
  shadowText,
  summaryText,
  wordsCommit,
} from "./profilesLogic.ts";
import { setLang } from "../i18n/index.ts";

const installed: InstalledAppView[] = [
  { name: "Slack", bundle_id: "com.tinyspeck.slackmacgap" },
  { name: "Discord", bundle_id: "com.hnc.Discord" },
  { name: "Mail", bundle_id: "com.apple.mail" },
];

function profile(over: Partial<ProfileView> = {}): ProfileView {
  return {
    id: "slack",
    name: "Slack",
    enabled: true,
    is_default: false,
    hotkey: null,
    hotkey_mode: "hybrid",
    hotkey_override: null,
    macos_bundle: [],
    windows_exe: [],
    android_package: [],
    window_title: [],
    stt: {
      provider: null,
      model: null,
      custom: false,
      loads_another_model: false,
      mode: null,
      effective_mode: "local",
      model_ready: null,
    },
    language: { follows: true, value: null },
    llm_method: "follow",
    llm_chain: null,
    style: null,
    instructions: null,
    skip_llm_max_words: 4,
    skip_llm_max_words_stored: false,
    output_mode: "preview_on_change",
    press_enter: false,
    on_focus_change: "clipboard",
    paste_keys: null,
    restore: "receipt",
    color: null,
    icon: null,
    ...over,
  };
}

const slack = profile({
  macos_bundle: ["com.tinyspeck.slackmacgap", "COM.HNC.DISCORD"],
  hotkey: "option+1",
});

test("조사: 받침이 있으면 「을」, 없으면 「를」(한글·숫자·영문 끝)", () => {
  for (const [word, particle] of [
    ["메신저", "를"],
    ["회의록", "을"],
    ["⌥ Option + 1", "을"],
    ["⌃ Control + 2", "를"],
    ["⌘ Command + M", "을"],
    ["⌘ Command + K", "를"],
    ["Space", "를"],
    ["Tab", "을"],
    ["Slack", "을"],
    ["Mail", "을"],
    ["Notes", "를"],
    ["", "를"],
  ] as const) {
    assert.equal(objectParticle(word), particle, word);
  }
});

test("목록 줄: 대상 앱 이름(목록에 없으면 번들 ID)·창 제목·전용 단축키", () => {
  assert.equal(profileListLine(slack, installed, true), "Slack, Discord · ⌥ Option + 1");
  assert.equal(profileListLine(profile({ macos_bundle: ["com.example.x"] }), installed, true), "com.example.x");
  assert.equal(
    profileListLine(profile({ macos_bundle: ["com.tinyspeck.slackmacgap"], window_title: ["^#dev"] }), installed, true),
    "Slack · 창 제목",
  );
  assert.equal(profileListLine(profile(), installed, true), "대상 없음");
  // 셋 넘는 앱은 「외 N」으로 줄인다.
  const many = profile({ macos_bundle: ["com.tinyspeck.slackmacgap", "com.hnc.Discord", "com.apple.mail", "com.x"] });
  assert.equal(profileListLine(many, installed, true), "Slack, Discord 외 2");
});

test("목록 줄: 꺼짐이 기본 프로필보다 앞서고, 기본 프로필은 그 표시만", () => {
  assert.equal(profileListLine({ ...slack, is_default: true }, installed, true), "기본 프로필");
  assert.equal(profileListLine({ ...slack, is_default: true, enabled: false }, installed, true), "꺼짐");
});

test("전용 단축키는 이 기기 덮어쓰기를 따른다(`null` 이면 이 기기에서 끔)", () => {
  assert.equal(effectiveHotkey(slack), "option+1");
  assert.equal(effectiveHotkey({ ...slack, hotkey_override: { keys: "ctrl+9" } }), "ctrl+9");
  assert.equal(effectiveHotkey({ ...slack, hotkey_override: { keys: null } }), null);
  assert.equal(profileListLine({ ...slack, hotkey_override: { keys: null } }, installed, true), "Slack, Discord");
});

test("한 줄 요약: 앱과 단축키, 앱만, 단축키만, 둘 다 없음", () => {
  const text = (p: ProfileView) => summaryText(profileSummary(p, installed, true));
  assert.equal(text(slack), "Slack·Discord 에서 말하거나 ⌥ Option + 1 을 누르면 이 프로필로 받아써요.");
  assert.equal(text({ ...slack, hotkey: null }), "Slack·Discord 에서 말하면 이 프로필로 받아써요.");
  assert.equal(
    text({ ...slack, macos_bundle: [], hotkey: "ctrl+2" }),
    "어느 앱에서든 ⌃ Control + 2 를 누르면 이 프로필로 받아써요.",
  );
  assert.equal(text(profile()), "대상 앱도 전용 단축키도 없어 자동으로 쓰이지 않아요.");
});

test("한 줄 요약: 창 제목, 다른 OS 앱만, 기본 프로필, 꺼짐", () => {
  const text = (p: ProfileView) => summaryText(profileSummary(p, installed, true));
  assert.equal(
    text(profile({ macos_bundle: ["com.tinyspeck.slackmacgap"], window_title: ["^#dev"] })),
    "Slack 에서 창 제목이 맞을 때 말하면 이 프로필로 받아써요.",
  );
  assert.equal(text(profile({ window_title: ["(?i)claude"] })), "창 제목이 맞는 앱에서 말하면 이 프로필로 받아써요.");
  // 지금 OS 의 앱 목록이 비고 다른 OS 목록만 있으면 이 기기에서는 자동 선택하지 않는다(창 제목이 있어도).
  assert.equal(
    text(profile({ windows_exe: ["slack.exe"], window_title: ["x"] })),
    "대상 앱도 전용 단축키도 없어 자동으로 쓰이지 않아요.",
  );
  // Android 패키지만 있어도 같다(D-75): 데스크톱에서 창 제목만으로 맞지 않는다.
  assert.equal(
    text(profile({ android_package: ["com.Slack"], window_title: ["x"] })),
    "대상 앱도 전용 단축키도 없어 자동으로 쓰이지 않아요.",
  );
  assert.equal(
    text(profile({ is_default: true })),
    "대상 앱도 전용 단축키도 없어요. 맞는 프로필이 없는 앱에서 이 프로필로 받아써요.",
  );
  assert.equal(
    text({ ...slack, is_default: true }),
    "Slack·Discord 에서 말하거나 ⌥ Option + 1 을 누르면 이 프로필로 받아써요. 맞는 프로필이 없는 앱에서도 이 프로필을 써요.",
  );
  assert.equal(text({ ...slack, enabled: false }), "꺼져 있어 쓰이지 않아요.");
});

test("한 줄 요약의 조각: 앱 이름과 키를 따로 둔다(굵게·키캡으로 그린다)", () => {
  assert.deepEqual(profileSummary(slack, installed, true).slice(0, 3), [
    { kind: "apps", text: "Slack·Discord" },
    { kind: "text", text: " 에서 말하거나 " },
    { kind: "keys", text: "⌥ Option + 1" },
  ]);
});

test("끌기: 놓는 틈은 포인터 위에 있는 행 가운데 수, 옮길 자리는 자기 자리를 뺀 것", () => {
  const mids = [10, 30, 50, 70];
  assert.equal(dropSlot(0, mids), 0);
  assert.equal(dropSlot(31, mids), 2);
  assert.equal(dropSlot(99, mids), 4);
  // 1번(두 번째)을 끌어 틈 3(세 번째 뒤)에 놓으면 2번 자리.
  assert.equal(dropTarget(1, 3), 2);
  assert.equal(dropTarget(3, 0), 0);
  // 자기 앞뒤 틈은 제자리다.
  assert.equal(dropTarget(1, 1), 1);
  assert.equal(dropTarget(1, 2), 1);
});

test("끌기 중 보이는 순서: 놓기 전에는 화면에서만 바꾼다", () => {
  assert.deepEqual(previewOrder(["a", "b", "c", "d"], 0, 2), ["b", "c", "a", "d"]);
  assert.deepEqual(previewOrder(["a", "b", "c", "d"], 3, 0), ["d", "a", "b", "c"]);
  assert.deepEqual(previewOrder(["a", "b"], 1, 1), ["a", "b"]);
});

test("⌥↑·⌥↓: 옵션 키와 함께일 때만, 끝에서는 아무것도 하지 않음", () => {
  assert.equal(altArrowMove({ key: "ArrowUp", altKey: true }, 1, 3), "up");
  assert.equal(altArrowMove({ key: "ArrowDown", altKey: true }, 1, 3), "down");
  assert.equal(altArrowMove({ key: "ArrowUp", altKey: true }, 0, 3), null);
  assert.equal(altArrowMove({ key: "ArrowDown", altKey: true }, 2, 3), null);
  assert.equal(altArrowMove({ key: "ArrowUp", altKey: false }, 1, 3), null);
  assert.equal(altArrowMove({ key: "Enter", altKey: true }, 1, 3), null);
});

test("순서 알림: 화면 읽기 프로그램에 읽힐 문장", () => {
  assert.equal(moveAnnouncement("Slack", 1, 4), "「Slack」을 4개 중 2번째로 옮겼어요.");
  assert.equal(moveAnnouncement("메신저", 0, 3), "「메신저」를 3개 중 1번째로 옮겼어요.");
});

test("복제 이름: 원래 이름 뒤에 「사본」", () => {
  assert.equal(copyName(slack), "Slack 사본");
  assert.equal(copyName(profile({ name: null, id: "ai_coding" })), "ai_coding 사본");
});

test("글칸 저장: 바꿨을 때만 쓰고, 비우면 빈 값(키 지우기)", () => {
  assert.equal(profileTextCommit("Slack", "Slack"), null);
  assert.equal(profileTextCommit("  Slack ", "Slack"), null);
  assert.equal(profileTextCommit("", null), null);
  assert.equal(profileTextCommit(" Slack 2 ", "Slack"), "Slack 2");
  assert.equal(profileTextCommit("  ", "Slack"), "");
});

test("건너뛸 단어 수: 0 이상 정수만, 같은 값이면 쓰지 않음", () => {
  assert.equal(wordsCommit("4", 4), null);
  assert.deepEqual(wordsCommit(" 6 ", 4), { words: 6 });
  assert.deepEqual(wordsCommit("0", 4), { words: 0 });
  for (const bad of ["", "-1", "2.5", "네"]) assert.deepEqual(wordsCommit(bad, 4), { error: "0 이상의 정수를 넣어요." }, bad);
});

test("새로 만든 프로필: 저장 뒤 목록에 새로 생긴 id", () => {
  assert.equal(createdId(["a", "b"], ["a", "b", "c"]), "c");
  assert.equal(createdId(["a", "b"], ["a", "b"]), null);
});

test("작은 창의 오류: 이름·id 칸 옆과 그 밖", () => {
  const rejected = {
    status: "rejected" as const,
    errors: [
      { part: "profiles", path: "id", message: "`messenger` 프로필이 이미 있다" },
      { part: "profiles", path: "name", message: "이름이 비었다" },
      { part: "profiles", path: "profiles[3].match", message: "?" },
    ],
  };
  assert.deepEqual(dialogErrors(rejected), {
    name: "이름이 비었다",
    id: "`messenger` 프로필이 이미 있다",
    other: ["프로필 profiles[3].match: ?"],
  });
  assert.deepEqual(dialogErrors({ status: "error", error: { kind: "starting" } }).other.length, 1);
});

test("지운 뒤 고를 프로필: 같은 자리의 다음 것, 끝이면 앞의 것, 없으면 없음", () => {
  assert.equal(selectionAfterDelete(["a", "b", "c"], "b"), "c");
  assert.equal(selectionAfterDelete(["a", "b", "c"], "c"), "b");
  assert.equal(selectionAfterDelete(["a"], "a"), null);
  assert.equal(selectionAfterDelete(["a", "b"], "x"), "a");
});

test("지움 알림: 화면 읽기 프로그램에 읽힐 문장", () => {
  assert.equal(deleteAnnouncement("Slack"), "「Slack」을 지웠어요.");
  assert.equal(deleteAnnouncement("메신저"), "「메신저」를 지웠어요.");
});

test("영어 한 줄 요약: 앱 앞에 동사, 단축키는 Press, 조사 없이", () => {
  const text = (p: ProfileView) => summaryText(profileSummary(p, installed, true));
  setLang("en");
  try {
    assert.equal(text(slack), "Speak in Slack·Discord, or press ⌥ Option + 1 to dictate with this profile.");
    assert.equal(text({ ...slack, hotkey: null }), "Speak in Slack·Discord to dictate with this profile.");
    assert.equal(
      text({ ...slack, macos_bundle: [], hotkey: "ctrl+2" }),
      "Press ⌃ Control + 2 in any app to dictate with this profile.",
    );
    assert.equal(
      text(profile({ macos_bundle: ["com.tinyspeck.slackmacgap"], window_title: ["^#dev"] })),
      "Speak in Slack when the window title matches to dictate with this profile.",
    );
    assert.equal(moveAnnouncement("Slack", 0, 3), "Moved “Slack” to position 1 of 3.");
    assert.equal(profileListLine(profile({ enabled: false }), installed, true), "Off");
  } finally {
    setLang("ko");
  }
});

test("이름 칸: 보이는 이름 그대로 떠나면 쓰지 않는다(영어 화면의 기본 이름도)", () => {
  const messenger = { id: "messenger", name: "메신저", name_is_default: true };
  assert.equal(profileNameCommit("메신저", messenger), null);
  assert.equal(profileNameCommit("팀 메신저", messenger), "팀 메신저");
  setLang("en");
  try {
    // 칸에는 「Messenger」가 보인다. 그대로 떠나면 저장된 「메신저」를 바꾸지 않는다.
    assert.equal(profileNameCommit("Messenger", messenger), null);
    assert.equal(profileNameCommit(" Messenger ", messenger), null);
    assert.equal(profileNameCommit("Team chat", messenger), "Team chat");
    assert.equal(profileNameCommit("", messenger), "");
    assert.equal(profileNameCommit("Slack", { id: "slack", name: "Slack", name_is_default: false }), null);
  } finally {
    setLang("ko");
  }
});

// --- 위 프로필에 가림(결함 9) ---------------------------------------------------------------

const messenger = profile({
  id: "messenger",
  name: "메신저",
  macos_bundle: ["com.tinyspeck.slackmacgap", "com.kakao.KakaoTalkMac", "com.hnc.Discord"],
});

test("가림: 위의 켜진 프로필이 같은 앱을 창 제목 조건 없이 가지면 그 앱은 아래 프로필에 오지 않는다", () => {
  const mine = profile({ id: "slack-dev", name: "Slack 개발", macos_bundle: ["COM.TINYSPECK.SLACKMACGAP", "com.apple.mail"] });
  const shadows = shadowedBy([messenger, mine], "slack-dev");
  // 번들 ID 는 대소문자를 가리지 않는다(core `Rule::matches`). Mail 은 위에 없으니 빠진다.
  assert.deepEqual(shadows, [{ id: "messenger", index: 0, apps: ["COM.TINYSPECK.SLACKMACGAP"] }]);
  // 아래 프로필이 창 제목 조건을 가져도 위 프로필이 그 앱의 모든 창을 먼저 가져간다.
  const titled = profile({ id: "t", macos_bundle: ["com.hnc.Discord"], window_title: ["^#dev"] });
  assert.deepEqual(shadowedBy([messenger, titled], "t"), [{ id: "messenger", index: 0, apps: ["com.hnc.Discord"] }]);
});

test("가림: 실제로는 안 겹치면 경고하지 않는다(위가 꺼짐·창 제목 조건·아래에 있음, 이 프로필이 꺼짐)", () => {
  const mine = profile({ id: "mine", macos_bundle: ["com.tinyspeck.slackmacgap"] });
  // 위 프로필이 꺼졌으면 매칭에서 빠진다.
  assert.deepEqual(shadowedBy([{ ...messenger, enabled: false }, mine], "mine"), []);
  // 위 프로필에 창 제목 조건이 있으면 그 창에서만 맞으므로 가린다고 단정하지 않는다.
  assert.deepEqual(shadowedBy([{ ...messenger, window_title: ["^general$"] }, mine], "mine"), []);
  // 아래에 있는 프로필은 가리지 않는다(위에서부터 처음 맞는 것).
  assert.deepEqual(shadowedBy([mine, messenger], "mine"), []);
  // 이 프로필이 꺼졌으면 어차피 쓰이지 않는다.
  assert.deepEqual(shadowedBy([messenger, { ...mine, enabled: false }], "mine"), []);
  // 앱 조건이 없는 프로필(창 제목만·단축키만)은 앱으로 가려지지 않는다.
  assert.deepEqual(shadowedBy([messenger, profile({ id: "x", window_title: ["Slack"] })], "x"), []);
  // 모르는 id.
  assert.deepEqual(shadowedBy([messenger], "nope"), []);
});

test("가림: 위의 여러 프로필이 나눠 가리면 위에서부터 모두 알린다", () => {
  const mail = profile({ id: "document", name: "문서", macos_bundle: ["com.apple.mail"] });
  const mine = profile({ id: "mine", macos_bundle: ["com.apple.mail", "com.hnc.Discord", "com.example.x"] });
  assert.deepEqual(shadowedBy([messenger, mail, mine], "mine"), [
    { id: "messenger", index: 0, apps: ["com.hnc.Discord"] },
    { id: "document", index: 1, apps: ["com.apple.mail"] },
  ]);
});

const mine = profile({ id: "mine", name: "내 Slack", macos_bundle: ["com.tinyspeck.slackmacgap"] });

test("가림 문구: 앱 이름과 위 프로필 이름", () => {
  setLang("ko");
  assert.equal(
    shadowText({ id: "messenger", index: 0, apps: ["com.tinyspeck.slackmacgap", "com.example.x"] }, mine, [messenger], installed),
    "Slack, com.example.x 에서는 위에 있는 「메신저」 프로필이 먼저 맞아 이 프로필이 쓰이지 않아요.",
  );
  setLang("en");
  assert.equal(
    shadowText({ id: "messenger", index: 0, apps: ["com.tinyspeck.slackmacgap"] }, mine, [messenger], installed),
    "In Slack, the “메신저” profile above matches first, so this profile isn't used.",
  );
  setLang("ko");
});

test("가림 문구: 전용 단축키가 있으면 그 단축키로는 쓰인다고 말한다(core `choose` 가 `forced` 를 먼저 본다)", () => {
  const shadow = { id: "messenger", index: 0, apps: ["com.tinyspeck.slackmacgap"] };
  const keyed = { ...mine, hotkey: "option+2" };
  setLang("ko");
  assert.equal(
    shadowText(shadow, keyed, [messenger], installed),
    "Slack 에서 앱으로는 위에 있는 「메신저」 프로필이 먼저 맞아요(이 프로필은 전용 단축키로는 쓰여요).",
  );
  // 이 기기에서 전용 단축키를 껐으면(덮어쓰기 `null`) 단축키로도 쓰이지 않는다.
  assert.equal(
    shadowText(shadow, { ...keyed, hotkey_override: { keys: null } }, [messenger], installed),
    "Slack 에서는 위에 있는 「메신저」 프로필이 먼저 맞아 이 프로필이 쓰이지 않아요.",
  );
  // 프로필에는 없어도 이 기기에서 단축키를 주었으면 단축키로 쓰인다.
  assert.equal(
    shadowText(shadow, { ...mine, hotkey_override: { keys: "ctrl+9" } }, [messenger], installed),
    "Slack 에서 앱으로는 위에 있는 「메신저」 프로필이 먼저 맞아요(이 프로필은 전용 단축키로는 쓰여요).",
  );
  setLang("en");
  assert.equal(
    shadowText(shadow, keyed, [messenger], installed),
    "In Slack, the “메신저” profile above matches first by app (this profile is still used with its own shortcut).",
  );
  setLang("ko");
});
