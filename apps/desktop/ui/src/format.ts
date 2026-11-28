import type {
  ClipboardReason,
  CommandError,
  CommandReason,
  DownloadFailure,
  ModelProblem,
  Notice,
  NotReadyReason,
  TodoItem,
} from "./bindings";
import { lookup, t } from "./i18n/index.ts";
import { syncProblemText } from "./settings/syncLogic.ts";

// 화면 문구와 표시를 정하는 순수 함수. `*.test.ts` 가 `node --test` 로 시험한다(값을 가져오는 import 는 `.ts` 를 붙인다).

export function bytes(value: number | null | undefined): string {
  if (value == null) return "-";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let n = value;
  let i = 0;
  while (n >= 1000 && i < units.length - 1) {
    n /= 1000;
    i += 1;
  }
  return `${n.toFixed(i === 0 ? 0 : 1)} ${units[i]}`;
}

export function elapsed(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `${m}:${s.toString().padStart(2, "0")}`;
}

/** 색으로 나눈 알림·상태의 성격. 글자색은 styles.css 의 `--warn` 등이다. */
export type Tone = "ok" | "info" | "warn" | "error";

const clipboardReasons: Record<ClipboardReason, string> = {
  focus_changed: "다른 앱으로 옮겨 가서 클립보드에만 남겼어요",
  focus_unknown: "붙여넣을 앱을 알 수 없어 클립보드에만 남겼어요",
  accessibility_denied: "접근성 권한이 없어 클립보드에만 남겼어요",
  input_blocked: "관리자 권한 앱이라 클립보드에만 남겼어요",
  paste_failed: "붙여넣지 못해 클립보드에만 남겼어요",
  selection_changed: "선택이 바뀌어 바꾸지 않고 클립보드에만 남겼어요",
  not_editable: "편집할 수 없는 곳이라 바꾸지 않고 클립보드에만 남겼어요",
};

/** 녹음을 시작하지 못한 까닭. src-tauri 는 오류 문장 대신 이 코드를 보낸다(문장은 로그에만). */
export function notReadyText(reason: NotReadyReason): string {
  switch (reason.kind) {
    case "model_missing":
      return `STT 모델(${reason.model})을 아직 받지 않았어요`;
    case "model_downloading":
      return "STT 모델을 받는 중이에요";
    case "model_loading":
      return "STT 모델을 올리는 중이에요";
    case "model_failed":
      return "STT 모델을 쓸 수 없어요";
    case "no_microphone":
      return "마이크를 찾지 못했어요";
    case "microphone_denied":
      return "마이크 권한이 없어요";
    case "microphone_failed":
      return "마이크를 열지 못했어요";
    case "vad_failed":
      return "음성 구간 감지를 준비하지 못했어요";
  }
}

/** 설정이 가리키는 STT 모델을 쓸 수 없는 까닭(준비 상태 할 일, 모델 단계의 파일 상태). */
export function modelProblemText(problem: ModelProblem): string {
  switch (problem.kind) {
    case "unknown_provider":
      return `설정의 STT 제공자(${problem.provider})가 stt.providers 에 없어요`;
    case "no_model":
      return "STT 제공자 설정에 모델이 없어요";
    case "unknown_model":
      return `카탈로그에 없는 모델이에요(${problem.model}). 카탈로그 밖 모델은 모델 파일을 직접 골라 주세요`;
    case "unknown_quant":
      return `모델(${problem.model})에 양자화 ${problem.quant}가 없어요`;
    case "not_downloaded":
      return `STT 모델(${problem.model})을 아직 받지 않았어요`;
    case "missing_file":
      return `모델 파일이 없어요: ${problem.path}`;
    case "unverified":
      return "받은 모델 파일을 확인하지 못했어요. 받기를 누르면 먼저 확인해요";
    case "unreadable":
      return "모델 파일을 읽지 못했어요";
    case "load_failed":
      return "모델을 올리지 못했어요";
  }
}

/** 모델 받기에 실패한 까닭. */
export function downloadFailureText(failure: DownloadFailure): string {
  const text = t().errors.download;
  switch (failure.kind) {
    case "no_space":
      return text.no_space(bytes(failure.needed), bytes(failure.available));
    case "http":
      return text.http(failure.status);
    case "io":
      return text.io(failure.detail);
    default:
      return text[failure.kind];
  }
}

/**
 * 명령이 실패한 까닭. src-tauri 는 오류 문장 대신 이 코드를 보낸다(문장은 로그에만). 경로·파일 이름·OS 오류 문장처럼
 * 사용자가 고칠 때 필요한 원문만 문구 뒤에 붙는다.
 */
export function commandErrorText(error: CommandError): string {
  const text = t().errors.command;
  switch (error.kind) {
    case "capture_failed":
      return error.reason === "accessibility" ? text.captureAccessibility : text.capture_failed;
    case "settings_unreadable":
      return error.messages.length > 0 ? text.settingsUnreadableWith(error.messages.join("\n")) : text.settings_unreadable;
    case "settings_reset":
      return text.settings_reset(error.detail);
    case "microphone":
      return notReadyText(error.reason);
    case "model":
      return modelProblemText(error.problem);
    case "export_exists":
      return text.export_exists(error.files.join(", "));
    case "diagnostics_unreadable":
      return text.diagnostics_unreadable(error.detail);
    case "file_write":
      return text.file_write(error.detail);
    case "playground_too_many_calls":
      return text.playground_too_many_calls(error.estimated, error.limit);
    case "sync":
      return syncProblemText(error.problem);
    default:
      return text[error.kind];
  }
}

export function noticeText(notice: Notice): string {
  switch (notice.kind) {
    case "clipboard_only":
      return clipboardReasons[notice.reason];
    case "insert_failed":
      return "입력하지 못했어요. 기록에서 다시 붙여넣을 수 있어요";
    case "transcription_failed":
      return "받아쓰지 못했어요";
    case "nothing_heard":
      return "들린 말이 없어요";
    case "not_ready":
      return `녹음할 수 없어요: ${notReadyText(notice.reason)}`;
    case "no_history":
      return "아직 기록이 없어요";
    case "no_retry_audio":
      return "다시 처리할 녹음이 없어요";
    case "preview_open":
      return "미리보기를 먼저 끝내 주세요";
    case "command":
      return commandReasonText(notice.reason);
  }
}

/** 선택 텍스트 명령 방식(D-20)을 하지 않은 까닭. 시작하지 않았으면 녹음은 남지 않는다(D-66). */
export function commandReasonText(reason: CommandReason): string {
  switch (reason.kind) {
    case "no_selection":
      return "고칠 텍스트를 먼저 선택해 주세요";
    case "excluded":
      return "이 앱에서는 선택 텍스트를 읽지 않아요";
    case "refused":
      return "비밀번호 칸에서는 선택 텍스트를 읽지 않아요";
    case "too_long":
      return `선택 텍스트가 너무 길어요(${reason.chars.toLocaleString("ko-KR")}자, 최대 ${reason.max.toLocaleString("ko-KR")}자)`;
    case "llm_disabled":
      return "이 프로필은 LLM 이 꺼져 있어요";
    case "rewrite_failed":
      return "선택 텍스트를 다시 쓰지 못했어요. 선택은 그대로예요";
  }
}

/** 알약의 알림 문구. 다음 녹음 중에 끝난 앞 발화의 알림이면 그렇다고 앞에 밝힌다. */
export function pillNoticeText(notice: Notice, earlier: boolean): string {
  const text = noticeText(notice);
  return earlier ? `앞 받아쓰기: ${text}` : text;
}

export function noticeTone(notice: Notice): Tone {
  switch (notice.kind) {
    case "clipboard_only":
      return "warn";
    case "insert_failed":
    case "transcription_failed":
    case "not_ready":
      return "error";
    case "nothing_heard":
    case "no_history":
    case "no_retry_audio":
    case "preview_open":
      return "info";
    case "command":
      return notice.reason.kind === "rewrite_failed" ? "error" : "info";
  }
}

export function todoText(item: TodoItem): string {
  const text = t().errors.todo;
  switch (item.kind) {
    case "settings_unreadable":
      return text.settings_unreadable(item.label);
    case "model_missing":
      return text.model_missing(item.model);
    case "model_downloading":
      return text.model_downloading(item.percent);
    case "model_failed":
      return text.model_failed(modelProblemText(item.problem));
    case "hotkeys_not_started":
      return text.hotkeyStart[item.reason];
    case "hotkey_failed":
      return text.hotkey_failed(item.keys, hotkeyActionText(item.action), text.hotkeyFailure[item.reason]);
    case "sync_trouble":
      return text.sync_trouble(syncProblemText(item.problem));
    default:
      return text[item.kind];
  }
}

/** 등록 실패에 보일 단축키 이름. 미리보기 `Tab` 은 설정 칸이 없는 고정 키라(D-51) 동작 이름 대신 이것으로 보인다. */
function hotkeyActionText(action: string): string {
  return action === "preview" ? t().errors.todo.previewTab : action;
}

/** 기록 한 줄의 상태 표시. `hint` 는 사용자가 할 수 있는 일이 있을 때만 있다. */
export type HistoryStatus = { label: string; tone: Tone; hint: string | null };

export function historyStatus(status: string): HistoryStatus {
  const text = t().errors.historyStatus;
  switch (status) {
    case "inserted":
      return { label: text.inserted, tone: "ok", hint: null };
    case "insert_unconfirmed":
      return { label: text.insertUnconfirmed, tone: "warn", hint: text.insertUnconfirmedHint };
    case "insert_failed":
      return { label: text.insertFailed, tone: "error", hint: text.insertFailedHint };
    case "clipboard_only":
      return { label: text.clipboardOnly, tone: "warn", hint: text.clipboardOnlyHint };
    case "cancelled":
      return { label: text.cancelled, tone: "info", hint: null };
    case "empty":
      return { label: text.empty, tone: "info", hint: null };
    case "failed":
      return { label: text.failed, tone: "error", hint: text.failedHint };
    default:
      return { label: status, tone: "info", hint: null };
  }
}

/** 설치된 앱 목록(`installed_apps`)을 번들 id → 표시 이름으로. */
export function appNameMap(apps: { bundle_id: string; name: string }[]): Map<string, string> {
  return new Map(apps.map((app) => [app.bundle_id, app.name]));
}

/**
 * 기록의 앱 이름. 설치된 앱 목록에 있으면 표시 이름, 없으면(지운 앱, 목록을 아직 못 읽음) 번들 id 그대로다(D-68 「기록」).
 * 홈과 기록 화면이 같이 쓴다.
 */
export function appLabel(appId: string | null, names: ReadonlyMap<string, string>): string | null {
  if (appId == null) return null;
  return names.get(appId) ?? appId;
}

/** 기록의 시각. 오늘이면 시각만, 어제면 「어제」, 그보다 전이면 날짜를 붙인다(사용자 시간대). */
export function formatWhen(ms: number | null, now: number): string {
  if (ms == null) return "";
  const at = new Date(ms);
  const time = `${at.getHours()}:${at.getMinutes().toString().padStart(2, "0")}`;
  const day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((day(new Date(now)) - day(at)) / 86_400_000);
  if (days === 0) return time;
  const when = t().errors.when;
  if (days === 1) return when.yesterday(time);
  const date = when.date(at.getMonth() + 1, at.getDate());
  return at.getFullYear() === new Date(now).getFullYear() ? `${date} ${time}` : `${when.withYear(at.getFullYear(), date)} ${time}`;
}

/** `save_correction` 결과 문구. `null` 은 지금 보이는 결과와 같아 저장하지 않은 것이다. */
export function saveMessage(
  result: { status: "ok"; data: string | null } | { status: "error"; error: CommandError },
): { text: string; tone: Tone } {
  if (result.status === "error") return { text: commandErrorText(result.error), tone: "error" };
  return result.data == null
    ? { text: t().errors.correctionUnchanged, tone: "info" }
    : { text: t().errors.correctionSaved, tone: "ok" };
}

const KEY_NAMES: Record<string, [mac: string, other: string]> = {
  option: ["⌥ Option", "Alt"],
  alt: ["⌥ Option", "Alt"],
  cmd: ["⌘ Command", "Win"],
  command: ["⌘ Command", "Win"],
  meta: ["⌘ Command", "Win"],
  ctrl: ["⌃ Control", "Ctrl"],
  control: ["⌃ Control", "Ctrl"],
  shift: ["⇧ Shift", "Shift"],
  fn: ["fn", "Fn"],
  space: ["Space", "Space"],
  escape: ["esc", "Esc"],
  enter: ["Return", "Enter"],
  tab: ["Tab", "Tab"],
};

/** handy-keys 표기(`right_option`, `cmd+shift+space`)를 사람이 읽는 키 이름으로. 모르는 키는 그대로 대문자로. */
export function keyLabel(keys: string, mac: boolean): string {
  return keys
    .split("+")
    .map((part) => {
      const side = part.match(/^(left|right)_(.+)$/);
      const name = side ? side[2] : part;
      const known = KEY_NAMES[name.toLowerCase()];
      const label = known ? known[mac ? 0 : 1] : name.length === 1 ? name.toUpperCase() : name;
      if (!side) return label;
      const sides = t().prefs.keySide;
      return `${side[1] === "right" ? sides.right : sides.left} ${label}`;
    })
    .join(" + ");
}

/** 녹음 단축키 방식(hotkeys-profiles.md 「녹음 방식」). */
export function modeLabel(mode: string): string {
  return lookup(t().prefs.modes, mode) ?? mode;
}
