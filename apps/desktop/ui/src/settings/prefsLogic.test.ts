// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { CatalogChoice, HotkeyName, KeysChanged, PillState } from "../bindings.ts";
import { hotkeyTitles } from "./screen.ts";
import {
  commitText,
  dictationRecording,
  hotkeyRemovable,
  keysChangedNote,
  LANGUAGE_AUTO,
  languageFromSplit,
  languageSplit,
  levelPreviewController,
  serialQueue,
  mediaModeSplit,
  micPreviewWanted,
  modelCard,
  modelCardLine,
  recordModeSplit,
  rowFeedback,
  speechModeSplit,
} from "./prefsLogic.ts";

const choice = (over: Partial<CatalogChoice> = {}): CatalogChoice => ({
  id: "whisper-small",
  name: "Whisper small",
  size_bytes: 270_000_000,
  korean_and_english: true,
  current: false,
  recommended: null,
  downloaded: false,
  ...over,
});

test("칸 결과: 저장되면 체크만, 경고가 붙으면 체크와 고정 경고, 거부·오류는 체크 없이 고정 오류", () => {
  assert.deepEqual(rowFeedback(null), { saved: false, note: null });
  assert.deepEqual(rowFeedback({ status: "saved", view: {} as never, warnings: [] }), { saved: true, note: null });
  const warned = rowFeedback({ status: "saved", view: {} as never, warnings: ["config: llm.chain: 경고"] });
  assert.equal(warned.saved, true);
  assert.equal(warned.note?.tone, "warn");
  assert.deepEqual(warned.note?.details, ["config: llm.chain: 경고"]);
  const refused = rowFeedback({ status: "rejected", errors: [{ part: "config", path: "hotkeys.fix_last", message: "겹친다" }] });
  assert.equal(refused.saved, false);
  assert.equal(refused.note?.tone, "error");
  assert.deepEqual(refused.note?.details, ["hotkeys.fix_last: 겹친다"]);
  const failed = rowFeedback({ status: "error", error: { kind: "internal" } as never });
  assert.equal(failed.saved, false);
  assert.equal(failed.note?.tone, "error");
});

test("글칸: 앞뒤 공백을 떼고, 비었거나 저장된 값과 같으면 쓰지 않는다(손대지 않고 떠나면 쓰지 않음)", () => {
  assert.equal(commitText("  http://a/v1 ", "http://b/v1"), "http://a/v1");
  assert.equal(commitText("http://a/v1", "http://a/v1"), null);
  assert.equal(commitText(" http://a/v1  ", "http://a/v1"), null);
  assert.equal(commitText("   ", "x"), null);
  assert.equal(commitText("x", null), "x");
});

test("단축키 칸의 제거 단추: 녹음 단축키에만 없다", () => {
  const removable = (Object.keys(hotkeyTitles()) as HotkeyName[]).filter(hotkeyRemovable);
  assert.deepEqual(removable, [
    "cancel",
    "preview_once",
    "finish_recording",
    "paste_last",
    "retry_last",
    "fix_last",
    "edit_selection",
    "panel_edit_all",
    "panel_edit_selection",
    "panel_respeak",
  ]);
});

test("녹음 방식은 네 칸 다(기본 hybrid 가 첫 칸), 음성 인식 방식은 세 칸", () => {
  assert.deepEqual(
    recordModeSplit().map((o) => o.value),
    ["hybrid", "push_to_talk", "toggle", "double_tap"],
  );
  assert.deepEqual(
    speechModeSplit().map((o) => o.value),
    ["local", "remote_first", "remote_only"],
  );
});

test("녹음 중 미디어는 세 칸(기본 keep 이 첫 칸)", () => {
  assert.deepEqual(
    mediaModeSplit().map((o) => o.value),
    ["keep", "pause", "lower_volume"],
  );
});

test("언어 분할 버튼: 자동 감지(null)는 따로 된 값으로 오가고, 가져온 다른 언어는 끝에 남는다", () => {
  assert.equal(languageSplit(null).value, LANGUAGE_AUTO);
  assert.deepEqual(
    languageSplit("ko").options.map((o) => o.value),
    ["ko", "en", LANGUAGE_AUTO],
  );
  const ja = languageSplit("ja");
  assert.equal(ja.value, "ja");
  assert.deepEqual(ja.options.at(-1), { value: "ja", label: "ja" });
  assert.equal(languageFromSplit(LANGUAGE_AUTO), null);
  assert.equal(languageFromSplit("en"), "en");
});

test("모델 카드의 한 줄: 크기 · 추천(기본 → 가장 정확해요, 저사양 → 저사양 기기용, 그 밖은 없음)", () => {
  assert.equal(modelCardLine(choice({ recommended: "default", size_bytes: 2_190_000_000 })), "2.2 GB · 가장 정확함");
  assert.equal(modelCardLine(choice({ recommended: "low_spec" })), "270.0 MB · 저사양 기기용");
  assert.equal(modelCardLine(choice({ recommended: null })), "270.0 MB");
  assert.equal(modelCardLine(choice({ recommended: "experimental" })), "270.0 MB");
});

test("모델 카드의 자리: 쓰는 중, 받은 것은 「쓰기」, 받지 않은 것은 「받기」", () => {
  assert.deepEqual(modelCard(choice({ current: true, downloaded: true }), false), {
    inUse: true,
    action: null,
    language: { label: "한·영", tone: "info" },
  });
  // 쓰는 중인데 아직 받지 않았으면 받기도 함께(받아야 받아쓴다).
  assert.equal(modelCard(choice({ current: true, downloaded: false }), false).action, "download");
  assert.equal(modelCard(choice({ downloaded: true }), false).action, "use");
  assert.equal(modelCard(choice({ downloaded: false }), false).action, "download");
  // 받았는지 모르면(읽지 못함) 받기를 낸다 — 받아 둔 파일이면 받기가 검증만 하고 끝난다.
  assert.equal(modelCard(choice({ downloaded: null }), false).action, "download");
  // GGUF 파일을 고른 동안에는 카탈로그 모델이 「쓰는 중」이 아니다.
  const withFile = modelCard(choice({ current: true, downloaded: true }), true);
  assert.equal(withFile.inUse, false);
  assert.equal(withFile.action, "use");
  assert.deepEqual(modelCard(choice({ korean_and_english: false }), false).language, { label: "영어 전용", tone: "warn" });
});

const changed = (over: Partial<KeysChanged> = {}): KeysChanged => ({ keys: [], applied: true, messages: [], ...over });

test("키를 넣고 지운 뒤의 반영: 깨끗하면 체크만, 경고는 고정, 적용하지 못했으면 이전 설정을 쓴다고 고정", () => {
  assert.deepEqual(keysChangedNote(changed()), { saved: true, note: null });
  const warned = keysChangedNote(changed({ messages: ["config: llm.chain: 경고"] }));
  assert.equal(warned.saved, true);
  assert.equal(warned.note?.tone, "warn");
  assert.deepEqual(warned.note?.details, ["config: llm.chain: 경고"]);
  const failed = keysChangedNote(changed({ applied: false, messages: ["config: llm.providers: 오류"] }));
  assert.equal(failed.saved, true);
  assert.equal(failed.note?.tone, "error");
  assert.match(failed.note?.text ?? "", /이전 설정/);
  assert.deepEqual(failed.note?.details, ["config: llm.providers: 오류"]);
});

test("마이크 음량: 입력 탭이 보이고 창에 포커스가 있고 받아쓰기 녹음 중이 아닐 때만 연다", () => {
  assert.equal(micPreviewWanted({ visible: true, focused: true, recording: false }), true);
  assert.equal(micPreviewWanted({ visible: false, focused: true, recording: false }), false);
  assert.equal(micPreviewWanted({ visible: true, focused: false, recording: false }), false);
  assert.equal(micPreviewWanted({ visible: true, focused: true, recording: true }), false);
});

test("받아쓰기 녹음 중: 알약이 녹음 상태일 때만(처리 중·알림·숨김은 마이크를 쓰지 않는다)", () => {
  assert.equal(dictationRecording({ state: "recording" } as PillState), true);
  for (const state of ["processing", "notice", "hidden"]) {
    assert.equal(dictationRecording({ state } as PillState), false, state);
  }
});

/** 부른 순서를 적는 가짜 명령. 각 호출은 다음 틱에 끝난다(백엔드 명령처럼 비동기). */
function fakePreview() {
  const calls: string[] = [];
  const later = (name: string) => () =>
    new Promise<void>((resolve) => {
      calls.push(`${name}:start`);
      setTimeout(() => {
        calls.push(`${name}:end`);
        resolve();
      }, 0);
    });
  return { calls, open: later("open"), close: later("close") };
}

test("음량 미리보기 조정기: 바뀔 때만 부르고, 차례대로 부르고(닫기가 열기를 앞지르지 않음), 떠나면 닫는다", async () => {
  const fake = fakePreview();
  const preview = levelPreviewController(fake);
  preview.update(true);
  preview.update(true);
  preview.update(false);
  preview.update(true);
  await preview.idle();
  assert.deepEqual(fake.calls, ["open:start", "open:end", "close:start", "close:end", "open:start", "open:end"]);

  fake.calls.length = 0;
  preview.dispose();
  await preview.idle();
  assert.deepEqual(fake.calls, ["close:start", "close:end"]);
  // 떠난 뒤에는 다시 열지 않는다(늦게 온 포커스·녹음 끝 이벤트).
  preview.update(true);
  await preview.idle();
  assert.deepEqual(fake.calls, ["close:start", "close:end"]);
});

test("음량 미리보기 조정기: 닫힌 채 떠나면 닫기를 부르지 않는다", async () => {
  const fake = fakePreview();
  const preview = levelPreviewController(fake);
  preview.update(false);
  preview.dispose();
  await preview.idle();
  assert.deepEqual(fake.calls, []);
});

test("음량 미리보기 조정기: 장치를 바꾸면 열려 있을 때만 닫고 다시 연다(연 장치를 계속 쓰므로)", async () => {
  const fake = fakePreview();
  const preview = levelPreviewController(fake);
  preview.restart();
  await preview.idle();
  assert.deepEqual(fake.calls, []);
  preview.update(true);
  preview.restart();
  await preview.idle();
  assert.deepEqual(fake.calls, ["open:start", "open:end", "close:start", "close:end", "open:start", "open:end"]);
});

test("음량 미리보기 조정기: 같은 줄을 쓰는 앞 조정기의 닫기가 새 조정기의 열기를 앞지르지 않는다(다시 그려질 때)", async () => {
  const fake = fakePreview();
  const queue = serialQueue();
  const first = levelPreviewController(fake, queue);
  first.update(true);
  // StrictMode·탭 전환: 앞 것이 정리되기 전에 새 것이 열린다.
  const second = levelPreviewController(fake, queue);
  first.dispose();
  second.update(true);
  await second.idle();
  assert.deepEqual(fake.calls, ["open:start", "open:end", "close:start", "close:end", "open:start", "open:end"]);
});

test("음량 미리보기 조정기: 녹음 중이라 열기가 거절되면(dictation_busy) 닫힌 것으로 두고 녹음이 끝난 뒤 다시 연다", async () => {
  const calls: string[] = [];
  let busy = true;
  let recording = false;
  const preview = levelPreviewController({
    open: async () => {
      calls.push("open");
      return busy ? "busy" : undefined;
    },
    close: async () => void calls.push("close"),
    // 화면(`useLevelMeter`)처럼: 거절이면 녹음 중으로 두고 원하는 상태를 다시 넘긴다.
    onBusy: () => {
      recording = true;
      preview.update(micPreviewWanted({ visible: true, focused: true, recording }));
    },
  });
  // 받아쓰기 녹음 중에 탭을 열었다(알약 상태는 다음 바뀜부터 온다).
  preview.update(micPreviewWanted({ visible: true, focused: true, recording }));
  await preview.idle();
  assert.equal(recording, true);
  // 녹음이 끝났다(`pill-state` processing).
  busy = false;
  recording = false;
  preview.update(micPreviewWanted({ visible: true, focused: true, recording }));
  await preview.idle();
  assert.deepEqual(calls, ["open", "open"]);
});
