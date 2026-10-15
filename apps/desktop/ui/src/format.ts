import type { ClipboardReason, Notice, TodoItem } from "./bindings";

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

const clipboardReasons: Record<ClipboardReason, string> = {
  focus_changed: "다른 앱으로 옮겨 가서 클립보드에만 남겼어요",
  focus_unknown: "붙여넣을 앱을 알 수 없어 클립보드에만 남겼어요",
  accessibility_denied: "접근성 권한이 없어 클립보드에만 남겼어요",
  input_blocked: "관리자 권한 앱이라 클립보드에만 남겼어요",
  paste_failed: "붙여넣지 못해 클립보드에만 남겼어요",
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
      return `녹음할 수 없어요: ${notice.detail}`;
    case "no_history":
      return "아직 기록이 없어요";
    case "no_retry_audio":
      return "다시 처리할 녹음이 없어요";
    case "unsupported":
      return `${notice.action} 은 아직 지원하지 않아요`;
  }
}

export function todoText(item: TodoItem): string {
  switch (item.kind) {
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
      return "STT 모델을 올리는 중";
    case "model_failed":
      return `STT 모델 문제: ${item.detail}`;
    case "vad_model_missing":
      return "음성 구간 모델(Silero VAD)이 없어 녹음할 수 없어요. 설정에서 vad.backend 를 earshot 으로 바꾸거나 TALKLOFT_SILERO_MODEL 로 모델 파일을 알려 주세요";
    case "hotkeys_not_started":
      return `단축키를 등록하지 못했어요: ${item.detail}`;
    case "hotkey_failed":
      return `단축키 ${item.keys} (${item.action}) 등록 실패: ${item.error}`;
  }
}

export const statusText: Record<string, string> = {
  inserted: "입력함",
  insert_unconfirmed: "붙여넣기 확인 안 됨",
  clipboard_only: "클립보드에만",
  cancelled: "취소",
  failed: "실패",
};
