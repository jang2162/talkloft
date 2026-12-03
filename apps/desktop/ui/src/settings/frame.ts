import { type ConfigReloaded, type HotkeyField, type Origin, ROUTES } from "../bindings.ts";
import type { Tone } from "../format.ts";
import { t } from "../i18n/index.ts";
import type { IconName } from "../iconPaths.ts";
import { hrefOf, type Route, type Section } from "./logic.ts";

// 설정 창의 틀(config.md 「설정 창의 틀」, D-68)을 정하는 순수 함수와 값. `frame.test.ts` 가 시험한다.

type NavSection = Exclude<Section, "onboarding">;

export type NavItem = { section: NavSection; href: string; label: string; icon: IconName };

/**
 * 내비 네 묶음. 홈 묶음은 항목이 하나라 제목을 두지 않는다(시안). 설정 도우미는 내비에 없다 — 홈의 「설정 도우미 다시
 * 실행」과 준비 상태 할 일이 연다. 이름은 지금 화면 언어다(그릴 때마다 부른다).
 */
export function navGroups(): { title: string | null; items: NavItem[] }[] {
  const nav = t().frame.nav;
  return [
    { title: null, items: [item("home", nav.home, "home")] },
    {
      title: nav.dictation,
      // 플레이그라운드는 받아쓰기 묶음 끝이다(D-69 「자리와 구성」).
      items: [
        item("settings", nav.settings, "sliders"),
        item("profiles", nav.profiles, "users"),
        item("dictionary", nav.dictionary, "book"),
        item("playground", nav.playground, "flask"),
      ],
    },
    { title: nav.activity, items: [item("history", nav.history, "clock"), item("stats", nav.stats, "chart")] },
    {
      title: nav.manage,
      items: [
        item("api_keys", nav.apiKeys, "key"),
        // 「동기화」는 API 키 다음이다(D-71 「데스크톱에서 보이는 것」).
        item("sync", nav.sync, "reset"),
        // 「릴레이」는 동기화 다음이다(D-74 「기기 쪽 설정과 화면」).
        item("relay", nav.relay, "relay"),
        item("transfer", nav.transfer, "swap"),
        item("troubleshoot", nav.troubleshoot, "wrench"),
        // 「정보」(판·라이선스 고지)는 관리 묶음 끝이다(distribution.md 「라이선스 고지」).
        item("about", nav.about, "info"),
      ],
    },
  ];
}

function item(section: NavSection, label: string, icon: IconName): NavItem {
  return { section, href: hrefOf(ROUTES[section]), label, icon };
}

/** 내비 「기록」 옆 주의 수. 값이 없거나 0 이면 배지를 숨긴다(`null`). 세 자리는 폭을 밀어 `99+` 로 줄인다(작성자 판단). */
export function navCountText(count: number | null | undefined): string | null {
  if (count == null || count <= 0) return null;
  return count > 99 ? "99+" : String(count);
}

/**
 * 본문 폭. 대시보드(기록·통계)와 플레이그라운드(노드 다섯 개, D-69)는 창 폭, 나머지 화면(기록 안의 편집 포함)은 640px 폼 폭이다. 프로필은 왼쪽 목록 곁에 편집
 * 폼이 서므로 목록 + 640px 편집이다(`split`, 작성자 판단 — 편집 칸 자체는 다른 폼과 같은 폭이다).
 */
export function contentWidth(route: Route): "form" | "split" | "wide" {
  if (route.section === "history" || route.section === "stats" || route.section === "playground") return "wide";
  if (route.section === "profiles") return "split";
  return "form";
}

/**
 * 창의 틀. 설정 도우미는 내비를 숨긴 전용 화면이다(D-68 「설정 도우미 (첫 실행 안내)」) — 처음 켠 사람이 준비가 끝나기
 * 전에 다른 화면으로 빠지지 않게. 나머지는 내비 틀이다.
 */
export function frameOf(route: Route): "wizard" | "nav" {
  return route.section === "onboarding" ? "wizard" : "nav";
}

/** 「바뀜」 점과 되돌리기 아이콘을 보일 칸. 설정 DB에 사용자 값이 있는 것이다. */
export const isChanged = (origin: Origin) => origin === "stored";

/** 저장 체크 표시를 보이는 시간(D-68 「저장 방식은 하나다」). */
export const SAVED_CHECK_MS = 1500;

/** 깨끗한 설정 반영 토스트가 사라지기까지. 원본에 값이 없어 작성자 판단이다. */
export const RELOAD_TOAST_MS = 4000;

export type ReloadToast = { tone: Tone; text: string; details: string[]; sticky: boolean };

/**
 * `config-reloaded` 를 창 아래 토스트로. 창 밖(CLI 등)에서 온 변경만 알린다 — 창 안에서 쓴 것은 그 결과를 쓴 화면이 칸
 * 옆에 보이므로 `null`(D-68 「저장 방식은 하나다」). 진단 줄이 있는 알림(적용하지 못함·경고)은 사람이 읽어야 하므로 닫을
 * 때까지 남고, 깨끗한 성공만 저절로 사라진다(config.md 「설정 창의 틀」).
 */
export function reloadToast(reloaded: ConfigReloaded): ReloadToast | null {
  if (reloaded.source !== "outside") return null;
  const details = reloaded.messages;
  const text = t().frame.toast;
  if (!reloaded.applied) {
    return { tone: "error", text: text.notApplied, details, sticky: true };
  }
  return { tone: details.length ? "warn" : "ok", text: text.applied, details, sticky: details.length > 0 };
}

/** 탭 줄의 키보드 이동(WAI-ARIA 탭 꼴). 옮길 탭의 번호, 이 키가 탭 이동이 아니면 `null`. */
export function tabKeyTarget(key: string, current: number, count: number): number | null {
  if (count <= 0) return null;
  switch (key) {
    case "ArrowRight":
      return (current + 1) % count;
    case "ArrowLeft":
      return (current - 1 + count) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}

/** 내비 아래에 보일 녹음 단축키(설정 표기). 없으면 `null`. */
export function recordHotkey(hotkeys: HotkeyField[]): string | null {
  return hotkeys.find((h) => h.action === "record")?.keys ?? null;
}
