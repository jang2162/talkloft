// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { HistoryItem, LlmView, ProfileView, Readiness, Todo, TodoItem } from "../bindings.ts";
import { formatWhen } from "../format.ts";
import { setLang } from "../i18n/index.ts";
import {
  type HomeScreen,
  homeSummaryLine,
  recentChip,
  recentMeta,
  relativeWhen,
  statusCard,
  todayCards,
  todoShortLabel,
} from "./homeLogic.ts";

const todo = (item: TodoItem, step: Todo["step"], route: string | null = null): Todo => ({ item, step, route });

test("상태 카드: 읽기 전에는 확인 중, 준비됐으면 녹음 키, 아니면 남은 할 일과 첫 할 일 단계", () => {
  assert.deepEqual(statusCard(null), { kind: "checking" });
  assert.deepEqual(statusCard({ ready: true, todos: [] }), { kind: "ready" });
  const readiness: Readiness = {
    ready: false,
    todos: [
      todo({ kind: "microphone_not_asked" }, "permissions"),
      todo({ kind: "model_missing", model: "whisper-large-v3-turbo" }, "model"),
    ],
  };
  assert.deepEqual(statusCard(readiness), {
    kind: "todos",
    count: 2,
    text: "남은 할 일 2개: 마이크 권한, 음성 인식 모델 다운로드",
    step: "permissions",
    route: null,
  });
});

test("상태 카드: 같은 짧은 이름은 한 번만 적고, 개수는 할 일 수 그대로다", () => {
  const failed = (keys: string): TodoItem => ({ kind: "hotkey_failed", action: "record", keys, reason: "refused" });
  const card = statusCard({ ready: false, todos: [todo(failed("f13"), "practice"), todo(failed("f14"), "practice")] });
  assert.deepEqual(card, { kind: "todos", count: 2, text: "남은 할 일 2개: 단축키 등록", step: "practice", route: null });
});

test("상태 카드: 준비 안 됨인데 할 일이 비었으면(있을 수 없는 값) 설정 도우미 첫 단계로 간다", () => {
  assert.deepEqual(statusCard({ ready: false, todos: [] }), {
    kind: "todos",
    count: 0,
    text: "남은 할 일이 있습니다",
    step: "intro",
    route: null,
  });
});

test("할 일 짧은 이름: 마이크 둘은 「마이크 권한」, 받는 중은 진행률을 싣는다", () => {
  assert.equal(todoShortLabel({ kind: "microphone_denied" }), "마이크 권한");
  assert.equal(todoShortLabel({ kind: "microphone_not_asked" }), "마이크 권한");
  assert.equal(todoShortLabel({ kind: "accessibility_missing" }), "접근성 권한");
  assert.equal(todoShortLabel({ kind: "model_missing", model: "m" }), "음성 인식 모델 다운로드");
  assert.equal(todoShortLabel({ kind: "model_downloading", percent: 42 }), "음성 인식 모델 다운로드 중 42%");
  assert.equal(todoShortLabel({ kind: "model_loading" }), "음성 인식 모델 불러오는 중");
  assert.equal(todoShortLabel({ kind: "vad_model_missing" }), "음성 구간 모델");
  assert.equal(todoShortLabel({ kind: "settings_unreadable", label: "깨짐" }), "설정 확인");
});

const profile = (id: string, over: Partial<ProfileView> = {}): ProfileView =>
  ({ id, name: null, enabled: true, is_default: false, ...over }) as ProfileView;

const screen = (over: { mode?: string; profiles?: ProfileView[]; llm?: Partial<LlmView> } = {}): HomeScreen => ({
  record_mode: { value: over.mode ?? "push_to_talk", origin: "stored" },
  profiles: { profiles: over.profiles ?? [], default: null, styles: [], orphan_overrides: [] },
  llm: { method: "api_then_local", chain: [], api_model: "claude-haiku-4-5", local_model: "qwen3:4b", ...over.llm } as LlmView,
});

test("요약 줄: 녹음 방식 · 기본을 뺀 켜진 프로필 · 정리 제공자", () => {
  const profiles = [
    profile("default", { is_default: true, name: "기본" }),
    profile("slack", { name: "Slack" }),
    profile("code"),
    profile("mail"),
    profile("off", { enabled: false }),
  ];
  assert.equal(
    homeSummaryLine(screen({ profiles })),
    "누르는 동안 녹음 · 프로필 Slack 외 2개 켜짐 · 정리 claude-haiku-4-5",
  );
});

test("요약 줄: 프로필이 하나면 그 이름, 없으면 「켜진 프로필 없음」, 이름이 없으면 id", () => {
  assert.match(homeSummaryLine(screen({ profiles: [profile("code")] })), / · 프로필 code 켜짐 · /);
  assert.match(homeSummaryLine(screen({ profiles: [profile("d", { is_default: true })] })), / · 켜진 프로필 없음 · /);
});

test("요약 줄: 녹음 방식 넷과 모르는 값", () => {
  const mode = (m: string) => homeSummaryLine(screen({ mode: m })).split(" · ")[0];
  assert.equal(mode("hybrid"), "길게 누르거나 짧게 눌러 녹음");
  assert.equal(mode("push_to_talk"), "누르는 동안 녹음");
  assert.equal(mode("toggle"), "눌러서 시작하고 종료");
  assert.equal(mode("double_tap"), "두 번 눌러 시작하고 종료");
  assert.equal(mode("later_mode"), "later_mode");
});

test("요약 줄: 정리 제공자는 방식의 첫 제공자 모델, 모델이 없으면 API·로컬, 끔·사용자 지정", () => {
  const cleanup = (llm: Partial<LlmView>) => homeSummaryLine(screen({ llm })).split(" · ").at(-1);
  assert.equal(cleanup({ method: "api_then_local" }), "정리 claude-haiku-4-5");
  assert.equal(cleanup({ method: "api_only", api_model: null }), "정리 API");
  assert.equal(cleanup({ method: "local_only" }), "정리 qwen3:4b");
  assert.equal(cleanup({ method: "local_only", local_model: null }), "정리 로컬");
  assert.equal(cleanup({ method: "no_llm" }), "정리 안 함");
  assert.equal(cleanup({ method: null, chain: ["local"] }), "정리 사용자 지정");
});

test("오늘 요약: 받아쓰기 회·입력한 글자 자(천 단위 쉼표)·절약한 시간", () => {
  const cards = todayCards({ dictations: 24, chars: 1820, saved_ms: 11 * 60_000 + 40_000 });
  assert.deepEqual(cards, [
    { label: "받아쓰기", value: "24", unit: "회" },
    { label: "입력한 글자", value: "1,820", unit: "자" },
    { label: "절약한 시간(추정)", value: "11", unit: "분" },
  ]);
});

test("오늘 요약: 절약한 시간은 1분 미만이면 초, 1시간부터 시간과 분, 음수는 앞에 -", () => {
  const saved = (ms: number) => {
    const card = todayCards({ dictations: 0, chars: 0, saved_ms: ms })[2];
    return `${card.value}${card.unit}`;
  };
  assert.equal(saved(0), "0초");
  assert.equal(saved(42_500), "42초");
  assert.equal(saved(60_000), "1분");
  assert.equal(saved(3_600_000 + 5 * 60_000), "1시간 5분");
  assert.equal(saved(-90_000), "-1분");
  assert.equal(saved(-20_000), "-20초");
});

test("최근 기록 칩: 「주의 필요」 넷만 아이콘 칩, 나머지는 칩 없음", () => {
  assert.deepEqual(recentChip("clipboard_only"), { label: "클립보드에만", tone: "warn", icon: "clip" });
  assert.deepEqual(recentChip("insert_unconfirmed"), { label: "붙여넣기 확인 안 됨", tone: "warn", icon: "alert" });
  assert.deepEqual(recentChip("failed"), { label: "실패", tone: "error", icon: "alert" });
  assert.deepEqual(recentChip("insert_failed"), { label: "입력하지 못함", tone: "error", icon: "alert" });
  for (const status of ["inserted", "cancelled", "empty", "later_status"]) {
    assert.equal(recentChip(status), null, status);
  }
});

test("최근 기록 시각: 방금·N분 전·N시간 전, 하루가 넘으면 기록 화면과 같은 꼴", () => {
  const now = new Date(2026, 10, 23, 15, 0).getTime();
  assert.equal(relativeWhen(now - 20_000, now), "방금");
  assert.equal(relativeWhen(now + 5_000, now), "방금", "시계가 조금 앞서도 「방금」");
  assert.equal(relativeWhen(now - 3 * 60_000, now), "3분 전");
  assert.equal(relativeWhen(now - 59 * 60_000, now), "59분 전");
  assert.equal(relativeWhen(now - 60 * 60_000, now), "1시간 전");
  assert.equal(relativeWhen(now - 23 * 3_600_000, now), "23시간 전");
  const old = now - 26 * 3_600_000;
  assert.equal(relativeWhen(old, now), formatWhen(old, now));
  assert.equal(relativeWhen(null, now), "");
});

test("최근 기록 둘째 줄: 앱 표시 이름(목록에 없으면 번들 id) · 프로필 이름(없으면 id), 빈 것은 뺀다", () => {
  const item = (app_id: string | null, profile_id: string | null) => ({ app_id, profile_id }) as HistoryItem;
  const profiles = [profile("slack", { name: "Slack 프로필" }), profile("code")];
  const apps = new Map([["com.tinyspeck.slackmacgap", "Slack"]]);
  assert.equal(recentMeta(item("com.tinyspeck.slackmacgap", "slack"), profiles, apps), "Slack · Slack 프로필");
  assert.equal(recentMeta(item("com.todesktop.cursor", "code"), profiles, apps), "com.todesktop.cursor · code");
  assert.equal(recentMeta(item(null, "gone"), profiles, apps), "gone");
  assert.equal(recentMeta(item("com.apple.mail", null), [], new Map()), "com.apple.mail");
  assert.equal(recentMeta(item(null, null), profiles, apps), "");
});

test("영어 홈: 요약 줄과 최근 기록의 기본 프로필 이름은 화면 언어로, 고친 이름은 그대로", () => {
  const messenger = profile("messenger", { name: "메신저", name_is_default: true });
  const team = profile("team", { name: "팀 채널", name_is_default: false });
  const item = { app_id: null, profile_id: "messenger" };
  assert.match(homeSummaryLine(screen({ profiles: [messenger] })), / · 프로필 메신저 켜짐 · /);
  setLang("en");
  try {
    assert.match(homeSummaryLine(screen({ profiles: [messenger] })), / · Profile Messenger on · /);
    assert.match(homeSummaryLine(screen({ profiles: [team, messenger] })), / · Profile 팀 채널 and 1 other on · /);
    assert.equal(recentMeta(item, [messenger], new Map()), "Messenger");
    assert.equal(recentMeta({ ...item, profile_id: "team" }, [team], new Map()), "팀 채널");
  } finally {
    setLang("ko");
  }
});

test("상태 카드: 동기화 할 일(D-71)은 안내 단계가 아니라 「동기화」 화면으로 간다", () => {
  const card = statusCard({ ready: false, todos: [todo({ kind: "sync_trouble", problem: "unauthorized" }, "intro", "/sync")] });
  assert.deepEqual(card, { kind: "todos", count: 1, text: "남은 할 일 1개: 동기화", step: "intro", route: "/sync" });
});
