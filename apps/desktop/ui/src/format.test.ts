// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  appLabel,
  appNameMap,
  bytes,
  commandErrorText,
  downloadFailureText,
  formatWhen,
  historyStatus,
  keyLabel,
  modeLabel,
  modelProblemText,
  noticeText,
  noticeTone,
  notReadyText,
  pillNoticeText,
  saveMessage,
  todoText,
} from "./format.ts";

test("save_correction 이 null 이면 저장하지 않았다고 알린다", () => {
  assert.deepEqual(saveMessage({ status: "ok", data: null }), {
    text: "바뀐 것이 없어 저장하지 않았어요.",
    tone: "info",
  });
  assert.deepEqual(saveMessage({ status: "ok", data: "01JC0000000000000000000000" }), {
    text: "저장했어요.",
    tone: "ok",
  });
  assert.deepEqual(saveMessage({ status: "error", error: { kind: "history_not_found" } }), {
    text: "그 기록을 찾지 못했어요",
    tone: "error",
  });
});

test("앞 발화의 알림은 그렇다고 밝힌다", () => {
  const notice = { kind: "clipboard_only", reason: "focus_changed" } as const;
  assert.equal(pillNoticeText(notice, false), "다른 앱으로 옮겨 가서 클립보드에만 남겼어요");
  assert.equal(pillNoticeText(notice, true), "앞 받아쓰기: 다른 앱으로 옮겨 가서 클립보드에만 남겼어요");
});

test("알림 색: 클립보드는 주의, 입력 실패는 오류, 기록 없음은 안내", () => {
  assert.equal(noticeTone({ kind: "clipboard_only", reason: "paste_failed" }), "warn");
  assert.equal(noticeTone({ kind: "insert_failed" }), "error");
  assert.equal(noticeTone({ kind: "not_ready", reason: { kind: "model_failed" } }), "error");
  assert.equal(noticeTone({ kind: "no_history" }), "info");
});

test("기록 상태: 클립보드에만·실패는 눈에 띄고 할 일을 알린다", () => {
  for (const status of ["clipboard_only", "failed", "insert_unconfirmed", "insert_failed"]) {
    const view = historyStatus(status);
    assert.ok(view.tone === "warn" || view.tone === "error", status);
    assert.ok(view.hint, status);
  }
  assert.deepEqual(historyStatus("inserted"), { label: "입력함", tone: "ok", hint: null });
  // 키보드가 넣지 못했다고 알린 발화(D-78)는 실패 색이다. 데스크톱 알림의 `insert_failed`(기록은 `failed`)와 다르다.
  assert.deepEqual([historyStatus("insert_failed").label, historyStatus("insert_failed").tone], ["입력하지 못함", "error"]);
  assert.equal(historyStatus("cancelled").hint, null);
  // 무음(결정 6)은 실패가 아니다. 할 일도 없다.
  assert.deepEqual(historyStatus("empty"), { label: "들린 말 없음", tone: "info", hint: null });
  // 모르는 값(새 status)은 그대로 보인다.
  assert.equal(historyStatus("preview").label, "preview");
});

test("기록 시각은 오늘·어제·그 전으로 나눈다", () => {
  const now = new Date(2026, 9, 15, 14, 0).getTime();
  assert.equal(formatWhen(new Date(2026, 9, 15, 9, 5).getTime(), now), "9:05");
  assert.equal(formatWhen(new Date(2026, 9, 14, 23, 59).getTime(), now), "어제 23:59");
  assert.equal(formatWhen(new Date(2026, 8, 30, 8, 0).getTime(), now), "9월 30일 8:00");
  assert.equal(formatWhen(new Date(2025, 11, 31, 8, 0).getTime(), now), "2025년 12월 31일 8:00");
  assert.equal(formatWhen(null, now), "");
});

test("단축키 표기를 사람이 읽는 이름으로", () => {
  assert.equal(keyLabel("right_option", true), "오른쪽 ⌥ Option");
  assert.equal(keyLabel("right_alt", false), "오른쪽 Alt");
  assert.equal(keyLabel("cmd+shift+space", true), "⌘ Command + ⇧ Shift + Space");
  assert.equal(keyLabel("ctrl+k", false), "Ctrl + K");
  assert.equal(keyLabel("f13", true), "f13");
});

test("녹음 방식 설명", () => {
  assert.match(modeLabel("hybrid"), /누른 채/);
  assert.equal(modeLabel("push_to_talk"), "누르는 동안 녹음");
  assert.equal(modeLabel("something_new"), "something_new");
});

test("설정을 읽지 못함은 사유의 종류와 함께 할 일로 보인다", () => {
  assert.equal(
    todoText({ kind: "settings_unreadable", label: "더 새 판" }),
    "설정을 읽지 못해 받아쓰기를 시작하지 않았어요(더 새 판)",
  );
});

/** 화면 문구가 「~어요」체로 끝나는지(덧붙인 원문 앞에서 끊어 본다). */
function assertPolite(text: string, label: string) {
  const sentence = text.split(": ")[0].replace(/\(.*\)$/, "");
  assert.match(sentence, /요$/, label);
  assert.doesNotMatch(text, /다\.?$/, label);
}

test("할 일의 모델·단축키 문제는 까닭 코드로 문구를 고른다", () => {
  const problems = [
    { kind: "unknown_provider", provider: "local" },
    { kind: "no_model" },
    { kind: "unknown_model", model: "whisper-tiny" },
    { kind: "unknown_quant", model: "whisper-small", quant: "Q2" },
    { kind: "not_downloaded", model: "whisper-small" },
    { kind: "missing_file", path: "/m/a.gguf" },
    { kind: "unverified" },
    { kind: "unreadable" },
    { kind: "load_failed" },
  ] as const;
  for (const problem of problems) {
    assertPolite(modelProblemText(problem), problem.kind);
  }
  // 사용자가 고칠 때 필요한 경로는 문구 뒤에 붙인다.
  assert.equal(modelProblemText({ kind: "missing_file", path: "/m/a.gguf" }), "모델 파일이 없어요: /m/a.gguf");
  assert.equal(
    todoText({ kind: "model_failed", problem: { kind: "load_failed" } }),
    "STT 모델을 쓸 수 없어요: 모델을 올리지 못했어요",
  );
  for (const reason of ["not_yet", "accessibility", "failed", "stopped", "settings_unreadable"] as const) {
    assertPolite(todoText({ kind: "hotkeys_not_started", reason, restart_suggested: true }), reason);
  }
  assert.equal(
    todoText({ kind: "hotkey_failed", action: "cancel", keys: "escape", reason: "refused" }),
    "단축키 escape (cancel)를 등록하지 못했어요. 다른 단축키와 겹치거나 다른 앱이 쓰고 있을 수 있어요",
  );
  assertPolite(todoText({ kind: "hotkey_failed", action: "record", keys: "x", reason: "invalid_keys" }), "invalid");
  // 녹음 중 두 키는 설정 줄과 같은 이름으로 보인다. 키는 사용자가 바꿀 수 있어 이름에 넣지 않는다.
  const failed = (action: string, keys: string) => todoText({ kind: "hotkey_failed", action, keys, reason: "refused" });
  assert.equal(
    failed("preview", "f5"),
    "단축키 f5 (이번만 미리보기)를 등록하지 못했어요. 다른 단축키와 겹치거나 다른 앱이 쓰고 있을 수 있어요",
  );
  assert.match(failed("finish_recording", "enter"), /^단축키 enter \(녹음 끝내고 제출\)를 등록하지 못했어요/);
});

test("모델 받기 실패는 까닭 코드로 문구를 고른다", () => {
  const failures = [
    { kind: "no_space", needed: 2_000_000_000, available: 1_000_000_000 },
    { kind: "network" },
    { kind: "http", status: 404 },
    { kind: "verification" },
    { kind: "busy" },
    { kind: "io", detail: "Permission denied (os error 13)" },
    { kind: "other" },
  ] as const;
  for (const failure of failures) {
    assertPolite(downloadFailureText(failure), failure.kind);
  }
  assert.equal(
    downloadFailureText({ kind: "no_space", needed: 2_000_000_000, available: 1_000_000_000 }),
    `디스크 공간이 모자라요(필요 ${bytes(2_000_000_000)}, 남은 공간 ${bytes(1_000_000_000)})`,
  );
  assert.equal(
    downloadFailureText({ kind: "io", detail: "Permission denied (os error 13)" }),
    "파일을 쓰지 못했어요: Permission denied (os error 13)",
  );
});

test("녹음할 수 없는 까닭은 「~어요」체 문구로, Rust 오류 문장 없이", () => {
  assert.equal(
    noticeText({ kind: "not_ready", reason: { kind: "model_missing", model: "whisper-small" } }),
    "녹음할 수 없어요: STT 모델(whisper-small)을 아직 받지 않았어요",
  );
  assert.equal(
    noticeText({ kind: "not_ready", reason: { kind: "no_microphone" } }),
    "녹음할 수 없어요: 마이크를 찾지 못했어요",
  );
  const kinds = [
    "model_downloading",
    "model_loading",
    "model_failed",
    "no_microphone",
    "microphone_denied",
    "microphone_failed",
    "vad_failed",
  ] as const;
  for (const kind of kinds) {
    const text = notReadyText({ kind });
    assert.match(text, /요$/, kind);
    assert.doesNotMatch(text, /다$/, kind);
  }
});

test("명령 오류는 까닭 코드로 「~어요」체 문구를 고르고, 고칠 때 필요한 원문만 붙인다", () => {
  const errors = [
    { kind: "starting" },
    { kind: "start_failed" },
    { kind: "not_recovering" },
    { kind: "dictation_busy" },
    { kind: "capture_busy" },
    { kind: "capture_failed", reason: "accessibility" },
    { kind: "capture_failed", reason: "failed" },
    { kind: "history_store" },
    { kind: "history_not_found" },
    { kind: "empty_text" },
    { kind: "onboarding_file" },
    { kind: "settings_unreadable", messages: [] },
    { kind: "settings_write" },
    { kind: "settings_reset", detail: "device_id: x" },
    { kind: "change_not_found" },
    { kind: "change_unreadable" },
    { kind: "expired" },
    { kind: "keychain" },
    { kind: "microphone", reason: { kind: "microphone_denied" } },
    { kind: "input_devices" },
    { kind: "open_system_settings" },
    { kind: "model", problem: { kind: "no_model" } },
    { kind: "external_model" },
    { kind: "picked_path" },
    { kind: "export_exists", files: ["config.yaml"] },
    { kind: "diagnostics_exists" },
    { kind: "diagnostics_unreadable", detail: "logs: x" },
    { kind: "file_write", detail: "config.yaml: x" },
    { kind: "internal" },
  ] as const;
  for (const error of errors) {
    assertPolite(commandErrorText(error), error.kind);
  }
  assert.equal(
    commandErrorText({ kind: "export_exists", files: ["config.yaml", "profiles.yaml"] }),
    "같은 이름 파일이 있어 아무것도 쓰지 않았어요: config.yaml, profiles.yaml",
  );
  assert.equal(
    commandErrorText({ kind: "microphone", reason: { kind: "microphone_denied" } }),
    "마이크 권한이 없어요",
  );
  // 초기화하지 못한 까닭은 어느 파일을 고칠지 알도록 원문째 붙는다(로그에는 남기지 않는다).
  assert.equal(
    commandErrorText({ kind: "settings_reset", detail: "/data/device_id: ULID 한 줄이 아니다" }),
    "설정을 처음 값으로 다시 만들지 못했어요: /data/device_id: ULID 한 줄이 아니다",
  );
  // 저장된 설정의 진단 줄(CLI 와 같은 꼴)은 「~어요」체 안내 아래에 그대로 붙는다.
  assert.equal(
    commandErrorText({ kind: "settings_unreadable", messages: ["config: error: stt.default: 없는 제공자다"] }),
    "저장된 설정을 읽지 못했어요:\nconfig: error: stt.default: 없는 제공자다",
  );
});

test("명령 방식(D-20)을 하지 않은 까닭과 선택이 바뀐 대체를 알린다", () => {
  assert.equal(noticeText({ kind: "command", reason: { kind: "no_selection" } }), "고칠 텍스트를 먼저 선택해 주세요");
  assert.equal(
    noticeText({ kind: "command", reason: { kind: "too_long", chars: 4321, max: 4000 } }),
    "선택 텍스트가 너무 길어요(4,321자, 최대 4,000자)",
  );
  assert.equal(
    noticeText({ kind: "command", reason: { kind: "rewrite_failed" } }),
    "선택 텍스트를 다시 쓰지 못했어요. 선택은 그대로예요",
  );
  assert.equal(noticeTone({ kind: "command", reason: { kind: "rewrite_failed" } }), "error");
  assert.equal(noticeTone({ kind: "command", reason: { kind: "excluded" } }), "info");
  assert.equal(
    noticeText({ kind: "clipboard_only", reason: "selection_changed" }),
    "선택이 바뀌어 바꾸지 않고 클립보드에만 남겼어요",
  );
  assert.equal(
    noticeText({ kind: "clipboard_only", reason: "not_editable" }),
    "편집할 수 없는 곳이라 바꾸지 않고 클립보드에만 남겼어요",
  );
});

test("앱 표시 이름: 설치된 앱 목록에 있으면 이름, 없으면 번들 id 그대로(D-68 「기록」)", () => {
  const names = appNameMap([
    { bundle_id: "com.tinyspeck.slackmacgap", name: "Slack" },
    { bundle_id: "com.apple.mail", name: "Mail" },
  ]);
  assert.equal(appLabel("com.tinyspeck.slackmacgap", names), "Slack");
  assert.equal(appLabel("com.todesktop.cursor", names), "com.todesktop.cursor");
  assert.equal(appLabel(null, names), null);
  assert.equal(appLabel("com.apple.mail", new Map()), "com.apple.mail", "목록을 아직 못 읽었으면 id");
});
