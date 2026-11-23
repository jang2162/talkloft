import type { HistoryItem, OnboardingStep, ProfileView, Readiness, ScreenView, TodoItem } from "../bindings.ts";
import { appLabel, formatWhen, historyStatus, type Tone } from "../format.ts";
import type { IconName } from "../iconPaths.ts";

// 「홈」 화면(D-68 「홈」, config.md 「설정 창의 틀」)의 순수 함수. `homeLogic.test.ts` 가 시험한다.

export type StatusCard =
  | { kind: "checking" }
  | { kind: "ready" }
  | { kind: "todos"; count: number; text: string; step: OnboardingStep };

/**
 * 상태 카드의 모양. 준비 안 됨이면 「남은 할 일 N개: …」 단추 하나이고 누르면 첫 할 일의 안내 단계로 간다(트레이 맨
 * 위가 첫 할 일로 가는 것과 같다, onboarding.md 「준비 상태와 다시 실행」).
 */
export function statusCard(readiness: Readiness | null): StatusCard {
  if (!readiness) return { kind: "checking" };
  if (readiness.ready) return { kind: "ready" };
  const { todos } = readiness;
  if (todos.length === 0) return { kind: "todos", count: 0, text: "남은 할 일이 있어요", step: "intro" };
  // 단축키 둘이 등록되지 않으면 「단축키 등록」이 두 번 붙는다. 이름은 한 번만, 개수는 할 일 수 그대로다.
  const labels = [...new Set(todos.map((t) => todoShortLabel(t.item)))];
  return {
    kind: "todos",
    count: todos.length,
    text: `남은 할 일 ${todos.length}개: ${labels.join(", ")}`,
    step: todos[0].step,
  };
}

/** 상태 카드 단추에 넣는 할 일 이름. 까닭·경로 같은 원문은 단추 아래 목록(`todoText`)이 싣는다. */
export function todoShortLabel(item: TodoItem): string {
  switch (item.kind) {
    case "settings_unreadable":
      return "설정 읽기";
    case "accessibility_missing":
      return "접근성 권한";
    case "microphone_denied":
    case "microphone_not_asked":
      return "마이크 권한";
    case "model_missing":
      return "STT 모델 받기";
    case "model_downloading":
      return `STT 모델 받는 중 ${item.percent}%`;
    case "model_loading":
      return "STT 모델 올리는 중";
    case "model_failed":
      return "STT 모델 확인";
    case "vad_model_missing":
      return "음성 구간 모델";
    case "hotkeys_not_started":
      return "단축키 감시";
    case "hotkey_failed":
      return "단축키 등록";
  }
}

/** 요약 줄이 읽는 화면 값의 몫. */
export type HomeScreen = Pick<ScreenView, "record_mode" | "profiles" | "llm">;

/** 한 줄에 들어가도록 줄인 녹음 방식. 설정 화면의 긴 설명은 `format.ts` 의 `modeLabel`. */
const SHORT_MODES: Record<string, string> = {
  hybrid: "길게 누르거나 눌러서 켜고 끄기",
  push_to_talk: "누르고 있는 동안 녹음",
  toggle: "눌러서 켜고 끄기",
  double_tap: "두 번 눌러 켜고 끄기",
};

const profileLabel = (p: Pick<ProfileView, "id" | "name">) => p.name ?? p.id;

/**
 * 준비됨 상태 카드의 한 줄 요약: 녹음 방식 · 켜진 프로필 · 정리 제공자(D-68 「홈」). 프로필은 「기본」을 빼고 센다 —
 * 기본은 맞는 프로필이 없을 때 늘 쓰여 세면 모든 기기에서 같은 수가 붙는다(작성자 판단).
 */
export function homeSummaryLine(screen: HomeScreen): string {
  const mode = SHORT_MODES[screen.record_mode.value] ?? screen.record_mode.value;
  const on = screen.profiles.profiles.filter((p) => p.enabled && !p.is_default);
  const profiles =
    on.length === 0
      ? "켜진 프로필 없음"
      : on.length === 1
        ? `프로필 ${profileLabel(on[0])} 켜짐`
        : `프로필 ${profileLabel(on[0])} 외 ${on.length - 1}개 켜짐`;
  return [mode, profiles, cleanupText(screen.llm)].join(" · ");
}

/** 정리 제공자: 방식이 먼저 부르는 제공자의 모델 이름. 모델 표시 이름 규칙은 아직 없다(D-68 「녹음 알약」 행). */
function cleanupText(llm: HomeScreen["llm"]): string {
  switch (llm.method) {
    case "api_then_local":
    case "api_only":
      return `정리 ${llm.api_model ?? "API"}`;
    case "local_only":
      return `정리 ${llm.local_model ?? "로컬"}`;
    case "no_llm":
      return "정리 안 함";
    case null:
      return "정리 사용자 지정";
  }
}

export type TodayCard = { label: string; value: string; unit: string };

/** 「오늘」 요약 셋. 값은 통계 보고서 `summary` 그대로이고, 숫자와 단위를 나눠 숫자만 크게 보인다. */
export function todayCards(summary: { dictations: number; chars: number; saved_ms: number }): TodayCard[] {
  return [
    { label: "받아쓰기", value: summary.dictations.toLocaleString("ko-KR"), unit: "회" },
    { label: "입력한 글자", value: summary.chars.toLocaleString("ko-KR"), unit: "자" },
    { label: "절약한 시간(추정)", ...savedParts(summary.saved_ms) },
  ];
}

/** 절약한 시간은 받아쓰기가 타이핑보다 느리면 음수다(stats-dashboard.md 「지표」). 숨기지 않고 `-` 를 붙인다. */
function savedParts(ms: number): { value: string; unit: string } {
  const sign = ms < 0 ? "-" : "";
  const total = Math.floor(Math.abs(ms) / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor(total / 60) % 60;
  if (h > 0) return { value: `${sign}${h}시간 ${m}`, unit: "분" };
  if (m > 0) return { value: `${sign}${m}`, unit: "분" };
  return { value: `${sign}${total}`, unit: "초" };
}

export type RecentChip = { label: string; tone: Tone; icon: IconName };

const CHIP_ICONS: Record<string, IconName> = {
  clipboard_only: "clip",
  insert_unconfirmed: "alert",
  failed: "alert",
};

/**
 * 최근 기록 한 줄의 상태 칩. 「주의 필요」 셋(storage.md 「수정을 어떻게 수집하나」)만 칩이고 나머지는 칩 없이 꺾쇠다.
 * 글자는 기록 화면과 같은 `historyStatus` 다.
 */
export function recentChip(status: string): RecentChip | null {
  const icon = CHIP_ICONS[status];
  if (!icon) return null;
  const { label, tone } = historyStatus(status);
  return { label, tone, icon };
}

/** 최근 기록 시각(시안의 「3분 전」). 하루가 넘으면 기록 화면과 같은 `formatWhen` 이다. */
export function relativeWhen(ms: number | null, now: number): string {
  if (ms == null) return "";
  const minutes = Math.floor((now - ms) / 60_000);
  if (minutes < 1) return "방금";
  if (minutes < 60) return `${minutes}분 전`;
  if (minutes < 24 * 60) return `${Math.floor(minutes / 60)}시간 전`;
  return formatWhen(ms, now);
}

/** 최근 기록 둘째 줄: 앱 표시 이름 · 프로필 이름. 지금 목록에 없는 프로필은 id 그대로다. */
export function recentMeta(
  item: Pick<HistoryItem, "app_id" | "profile_id">,
  profiles: Pick<ProfileView, "id" | "name">[],
  appNames: ReadonlyMap<string, string>,
): string {
  const profile = item.profile_id && profiles.find((p) => p.id === item.profile_id);
  const profileText = profile ? profileLabel(profile) : item.profile_id;
  return [appLabel(item.app_id, appNames), profileText].filter(Boolean).join(" · ");
}
