import type {
  ClipboardReason,
  CommandError,
  CommandReason,
  DownloadFailure,
  HotkeyFailureReason,
  HotkeyStartFailure,
  ModelProblem,
  Notice,
  NotReadyReason,
  TodoItem,
} from "./bindings";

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
  switch (failure.kind) {
    case "no_space":
      return `디스크 공간이 모자라요(필요 ${bytes(failure.needed)}, 남은 공간 ${bytes(failure.available)})`;
    case "network":
      return "서버에 연결하지 못했어요. 네트워크를 확인해 주세요";
    case "http":
      return `서버가 오류로 답했어요(HTTP ${failure.status})`;
    case "verification":
      return "받은 파일이 카탈로그와 맞지 않아요. 다시 받아 주세요";
    case "busy":
      return "다른 talkloft(CLI 등)가 이 모델을 받는 중이에요";
    case "io":
      return `파일을 쓰지 못했어요: ${failure.detail}`;
    case "other":
      return "모델을 받지 못했어요";
  }
}

/**
 * 명령이 실패한 까닭. src-tauri 는 오류 문장 대신 이 코드를 보낸다(문장은 로그에만). 경로·파일 이름·OS 오류 문장처럼
 * 사용자가 고칠 때 필요한 원문만 문구 뒤에 붙는다.
 */
export function commandErrorText(error: CommandError): string {
  switch (error.kind) {
    case "starting":
      return "앱이 아직 시작 중이에요. 잠시 뒤 다시 해 주세요";
    case "start_failed":
      return "앱이 시작하지 못했어요. 앱을 다시 켜 주세요";
    case "not_recovering":
      return "설정을 읽지 못한 채 떴을 때만 할 수 있어요";
    case "dictation_busy":
      return "받아쓰기가 끝난 뒤 다시 해 주세요";
    case "capture_busy":
      return "이미 단축키를 기록하는 중이에요";
    case "capture_failed":
      return error.reason === "accessibility" ? "접근성 권한이 없어 키를 기록하지 못했어요" : "키를 기록하지 못했어요";
    case "history_store":
      return "기록을 읽거나 저장하지 못했어요";
    case "history_not_found":
      return "그 기록을 찾지 못했어요";
    case "clipboard":
      return "클립보드에 올리지 못했어요";
    case "stats_period":
      return "기간이 올바르지 않아요. 끝일이 시작일보다 앞이 아닌지 보세요";
    case "empty_text":
      return "고친 텍스트가 비었어요";
    case "onboarding_file":
      return "안내 진행 상태를 저장하지 못했어요";
    case "settings_unreadable":
      return error.messages.length > 0
        ? `저장된 설정을 읽지 못했어요:\n${error.messages.join("\n")}`
        : "저장된 설정을 읽지 못했어요";
    case "settings_write":
      return "설정을 저장하지 못했어요";
    case "settings_reset":
      return `설정을 처음 값으로 다시 만들지 못했어요: ${error.detail}`;
    case "change_not_found":
      return "그 변경 기록이 없어요(최근 50개만 남아요)";
    case "change_unreadable":
      return "그 변경 기록의 이전 값을 읽지 못했어요";
    case "expired":
      return "그사이 미리보기가 바뀌었어요. 처음부터 다시 해 주세요";
    case "keychain":
      return "보안 저장소(키체인)를 쓰지 못했어요";
    case "microphone":
      return notReadyText(error.reason);
    case "input_devices":
      return "입력 장치 목록을 읽지 못했어요";
    case "open_system_settings":
      return "시스템 설정을 열지 못했어요";
    case "open_link":
      return "브라우저로 열지 못했어요";
    case "model":
      return modelProblemText(error.problem);
    case "external_model":
      return "직접 고른 모델 파일(model_path)은 받지 않아요";
    case "model_download_busy":
      return "다른 모델을 받는 중이에요. 끝난 뒤 다시 눌러 주세요";
    case "picked_path":
      return "고른 것을 파일 경로로 쓸 수 없어요";
    case "export_exists":
      return `같은 이름 파일이 있어 아무것도 쓰지 않았어요: ${error.files.join(", ")}`;
    case "diagnostics_exists":
      return "이미 같은 이름의 파일이 있어 덮어쓰지 않았어요. 다른 이름을 고르세요";
    case "diagnostics_unreadable":
      return `진단 정보에 넣을 것을 모으지 못했어요: ${error.detail}`;
    case "file_write":
      return `파일을 쓰지 못했어요: ${error.detail}`;
    case "preview_closed":
      return "미리보기가 이미 닫혔어요";
    case "preview_segment":
      return "그 문장이 없어요";
    case "preview_busy":
      return "다시 정리하거나 다시 말하는 중이에요. 끝난 뒤 다시 해 주세요";
    case "preview_profile":
      return "그 번호의 프로필이 없어요";
    case "preview_command":
      return "선택 텍스트를 고치는 미리보기에서는 할 수 없어요";
    case "playground_too_many_calls":
      return `이번에 부를 호출이 ${error.estimated}회로 한 번에 허용하는 ${error.limit}회를 넘어요. 확인한 뒤 다시 돌려 주세요`;
    case "playground_values":
      return "실험 값이 지금 설정과 맞지 않아요. 시작 프로필을 다시 골라 주세요";
    case "playground_engine":
      return "정리나 음성 인식을 준비하지 못해 돌리지 않았어요. API 키와 모델을 확인해 주세요";
    case "playground_save":
      return "실험 결과 파일을 쓰지 못해 돌리지 않았어요. 데이터 폴더의 쓰기 권한을 확인해 주세요";
    case "playground_recording_gone":
      return "녹음이 없어요(받아쓰기가 시작됐거나 화면을 떠나 버렸어요). 다시 녹음해 주세요";
    case "internal":
      return "앱 안에서 오류가 났어요. 문제 해결의 진단 정보로 알려 주세요";
  }
}

const hotkeyStartFailures: Record<HotkeyStartFailure, string> = {
  not_yet: "단축키를 아직 등록하지 않았어요",
  accessibility: "접근성 권한이 없어 단축키를 등록하지 못했어요",
  failed: "단축키 감시를 시작하지 못했어요",
  stopped: "단축키 감시가 멈췄어요",
  settings_unreadable: "설정을 읽지 못해 단축키를 등록하지 않았어요",
};

const hotkeyFailureReasons: Record<HotkeyFailureReason, string> = {
  invalid_keys: "키 이름을 읽을 수 없어요",
  refused: "다른 단축키와 겹치거나 다른 앱이 쓰고 있을 수 있어요",
};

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
  switch (item.kind) {
    case "settings_unreadable":
      return `설정을 읽지 못해 받아쓰기를 시작하지 않았어요(${item.label})`;
    case "accessibility_missing":
      return "접근성 권한이 없어요";
    case "microphone_denied":
      return "마이크 권한이 꺼져 있어요";
    case "microphone_not_asked":
      return "마이크 권한을 아직 묻지 않았어요";
    case "model_missing":
      return `STT 모델(${item.model})을 받아야 해요`;
    case "model_downloading":
      return `STT 모델 받는 중 (${item.percent}%)`;
    case "model_loading":
      return "STT 모델을 올리는 중이에요";
    case "model_failed":
      return `STT 모델을 쓸 수 없어요: ${modelProblemText(item.problem)}`;
    case "vad_model_missing":
      return "음성 구간 모델(Silero VAD)이 없어 녹음할 수 없어요. 설정에서 vad.backend 를 earshot 으로 바꾸거나 TALKLOFT_SILERO_MODEL 로 모델 파일을 알려 주세요";
    case "hotkeys_not_started":
      return hotkeyStartFailures[item.reason];
    case "hotkey_failed":
      return `단축키 ${item.keys} (${hotkeyActionText(item.action)})를 등록하지 못했어요. ${hotkeyFailureReasons[item.reason]}`;
  }
}

/** 등록 실패에 보일 단축키 이름. 미리보기 `Tab` 은 설정 칸이 없는 고정 키라(D-51) 동작 이름 대신 이것으로 보인다. */
function hotkeyActionText(action: string): string {
  return action === "preview" ? "미리보기 Tab" : action;
}

/** 기록 한 줄의 상태 표시. `hint` 는 사용자가 할 수 있는 일이 있을 때만 있다. */
export type HistoryStatus = { label: string; tone: Tone; hint: string | null };

export function historyStatus(status: string): HistoryStatus {
  switch (status) {
    case "inserted":
      return { label: "입력함", tone: "ok", hint: null };
    case "insert_unconfirmed":
      return {
        label: "붙여넣기 확인 안 됨",
        tone: "warn",
        hint: "앱이 붙여넣기를 받았는지 확인하지 못했어요. 안 들어갔으면 눌러서 텍스트를 가져가세요",
      };
    case "clipboard_only":
      return {
        label: "클립보드에만",
        tone: "warn",
        hint: "붙여넣지 않고 클립보드에만 남겼어요. 그 뒤에 다른 것을 복사했다면 눌러서 텍스트를 가져가세요",
      };
    case "cancelled":
      return { label: "취소", tone: "info", hint: null };
    case "empty":
      return { label: "들린 말 없음", tone: "info", hint: null };
    case "failed":
      return { label: "실패", tone: "error", hint: "입력하지 못했어요. 받아쓴 것이 있으면 눌러서 볼 수 있어요" };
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
  if (days === 1) return `어제 ${time}`;
  const date = `${at.getMonth() + 1}월 ${at.getDate()}일`;
  return at.getFullYear() === new Date(now).getFullYear()
    ? `${date} ${time}`
    : `${at.getFullYear()}년 ${date} ${time}`;
}

/** `save_correction` 결과 문구. `null` 은 지금 보이는 결과와 같아 저장하지 않은 것이다. */
export function saveMessage(
  result: { status: "ok"; data: string | null } | { status: "error"; error: CommandError },
): { text: string; tone: Tone } {
  if (result.status === "error") return { text: commandErrorText(result.error), tone: "error" };
  return result.data == null
    ? { text: "바뀐 것이 없어 저장하지 않았어요.", tone: "info" }
    : { text: "저장했어요.", tone: "ok" };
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
      return `${side[1] === "right" ? "오른쪽" : "왼쪽"} ${label}`;
    })
    .join(" + ");
}

/** 녹음 단축키 방식(hotkeys-profiles.md 「녹음 방식」). */
export function modeLabel(mode: string): string {
  switch (mode) {
    case "hybrid":
      return "누른 채 말하거나(0.5초 이상), 짧게 눌러 켜고 다시 눌러 끄기";
    case "push_to_talk":
      return "누르는 동안 녹음";
    case "toggle":
      return "한 번 눌러 시작, 다시 눌러 끝";
    case "double_tap":
      return "빠르게 두 번 눌러 시작하고, 다시 두 번 눌러 끝";
    default:
      return mode;
  }
}
