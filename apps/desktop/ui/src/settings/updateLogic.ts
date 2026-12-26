import type { UpdateChannel, UpdateFailure, UpdatePhase, UpdateView } from "../bindings";
import type { Tone } from "../format";
import { formatDateTime, t } from "../i18n/index.ts";

/**
 * 「정보」의 업데이트 칸과 홈 알림의 문구(distribution.md 「자동 업데이트」). 재시작 단추는 셸이 정한 `restart_offer` 로만
 * 보인다 — 녹음·처리·미리보기 중이면 셸이 끄고(`restart_waiting`), 화면은 그 동안 재시작을 묻지 않는다.
 */
export function updateStatus(phase: UpdatePhase): { text: string; tone: Tone } {
  const text = t().about.update;
  switch (phase.kind) {
    case "idle":
      return { text: text.status.idle, tone: "info" };
    case "checking":
      return { text: text.status.checking, tone: "info" };
    case "up_to_date":
      return { text: text.status.up_to_date, tone: "ok" };
    case "downloading":
      return { text: text.status.downloading(phase.version, phase.percent), tone: "info" };
    case "ready":
      return { text: text.status.ready(phase.version), tone: "ok" };
    case "failed":
      return { text: updateFailureText(phase.reason), tone: phase.reason.kind === "bad_signature" ? "error" : "warn" };
    case "install_failed":
      return { text: text.status.install_failed(phase.version, updateFailureText(phase.reason)), tone: "warn" };
  }
}

export function updateFailureText(reason: UpdateFailure): string {
  return t().about.update.failed[reason.kind];
}

export function lastCheckedText(ms: number | null): string {
  return ms == null ? t().about.update.never : formatDateTime(ms, { dateStyle: "medium", timeStyle: "short" });
}

/** 「업데이트 채널」의 두 값(distribution.md 「업데이트 채널」). */
export function updateChannelOptions(): { value: UpdateChannel; label: string }[] {
  const text = t().about.update.channels;
  return [
    { value: "stable", label: text.stable },
    { value: "preview", label: text.preview },
  ];
}

/** 확인 단추를 막는 동안(확인·받는 중, 받아 둔 판이 있음). */
export function checkDisabled(phase: UpdatePhase): boolean {
  return phase.kind === "checking" || phase.kind === "downloading" || phase.kind === "ready";
}

/** 재시작 칸: 단추를 보일지, 바빠서 기다린다는 줄을 보일지. 둘 다 아니면 아무것도 보이지 않는다. */
export function restartPrompt(view: UpdateView): "offer" | "waiting" | null {
  if (view.restart_offer) return "offer";
  if (view.restart_waiting) return "waiting";
  return null;
}

/** 홈 알림: 받아 둔 새 판이 있거나, 지난 실행이 끝날 때 설치하지 못했을 때. */
export function homeUpdateNotice(view: UpdateView | null): { text: string; tone: Tone } | null {
  if (view?.phase.kind === "ready") return { text: t().home.updateReady(view.phase.version), tone: "ok" };
  if (view?.phase.kind === "install_failed") return updateStatus(view.phase);
  return null;
}
