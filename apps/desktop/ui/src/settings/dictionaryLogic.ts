import type { ReplacementView, RuleHitsView, ScreenEdit } from "../bindings";
import { formatNumber, t } from "../i18n/index.ts";

// 「사전」 화면(config.md 「1단계 설정 화면」의 사전 화면, D-68 「사전」)의 판단. 그리는 것은 `Dictionary.tsx`.

/** 방식 칩: 기본값(글자 그대로·조사 살림)과 다른 것만. 기본이면 비운다. */
export function ruleChips(rule: ReplacementView): string[] {
  const chips: string[] = [];
  const text = t().dictionary.rules;
  if (rule.regex) chips.push(text.chipRegex);
  if (!rule.particles) chips.push(text.chipNoParticles);
  return chips;
}

/** 「규칙 찾기」: 화면 안 거르기. 찾을 말·바꿀 말에 검색어가 들어 있는 규칙만, 대소문자는 가리지 않는다. */
export function filterRules(rules: ReplacementView[], query: string): ReplacementView[] {
  const q = query.trim().toLowerCase();
  if (!q) return rules;
  return rules.filter((r) => r.match.toLowerCase().includes(q) || r.to.toLowerCase().includes(q));
}

/** 규칙별 횟수를 `match` 로 찾게. 읽지 못했으면 `null`. */
export function hitsOf(list: RuleHitsView[] | null): Map<string, number> | null {
  return list && new Map(list.map((h) => [h.match, h.hits]));
}

/**
 * 행 끝의 최근 30일 적용 횟수. 0회는 흐리게 한다. 목록에 없는 규칙(횟수를 읽은 뒤 더한 것)은 맞은 적이 없어 0회다. 횟수를
 * 못 읽었으면 아무것도 보이지 않는다(0회로 보이면 「안 쓰인 규칙」으로 잘못 읽힌다).
 */
export function hitsLabel(hits: Map<string, number> | null, match: string): { text: string; dim: boolean } | null {
  if (!hits) return null;
  const n = hits.get(match) ?? 0;
  const text = t().dictionary.rules;
  return n === 0 ? { text: text.hitsNone, dim: true } : { text: text.hits(formatNumber(n)), dim: false };
}

export function addTermEdit(term: string): ScreenEdit | null {
  const value = term.trim();
  return value ? { kind: "add_term", term: value } : null;
}

/** 첫 행의 더하기. 방식은 기본값으로 더하고 고치기는 행을 눌러서 한다. 같은 찾을 말이 있으면 쓰기 경로가 그 자리에서 바꾼다. */
export function addRuleEdit(match: string, to: string): ScreenEdit | null {
  if (!match.trim()) return null;
  return { kind: "put_replacement", replacement: { match, to, regex: false, particles: true } };
}

/** 더하려는 찾을 말과 같은 규칙. 있으면 첫 행 아래에 「그 규칙을 바꿔요」를 알린다. */
export function sameRule(rules: ReplacementView[], match: string): ReplacementView | undefined {
  return match ? rules.find((r) => r.match === match) : undefined;
}

/**
 * 행 안 고치기에서 칸 하나를 바꾼 것. 값이 그대로면 `null`(손대지 않고 떠나면 쓰지 않는다), 찾을 말이 비면 `null`. 찾을 말이
 * 같아도 `edit_replacement` 로 쓴다 — 그 사이 다른 곳에서 지운 규칙을 `put_replacement` 처럼 끝에 다시 더하지 않는다.
 */
export function ruleFieldEdit(rule: ReplacementView, change: Partial<ReplacementView>): ScreenEdit | null {
  const next = { ...rule, ...change };
  if (!next.match.trim()) return null;
  const same = next.match === rule.match && next.to === rule.to && next.regex === rule.regex && next.particles === rule.particles;
  return same ? null : { kind: "edit_replacement", from: rule.match, replacement: next };
}

/**
 * 행 안 고치기 한 번의 편집 기준. 편집은 규칙 전체(네 칸)를 보내므로 저장된 값(`rule` prop) 위에 얹으면, 앞 저장이 돌아오기
 * 전에 다른 칸을 바꿨을 때(글칸을 떠나며 스위치를 누름) 둘째 쓰기가 첫째 쓰기를 되돌린다. 그래서 마지막으로 보낸 값 위에
 * 얹는다(찾을 말을 바꿨으면 `from` 도 새 찾을 말). 저장은 부르는 쪽이 보낸 차례대로 줄 세우고 끝날 때마다 `settle` 을 부른다.
 * 거절되면 기준을 그 편집 앞의 값(그때 저장돼 있던 값)으로 되돌린다. 기다리는 저장이 없을 때만 저장된 값을 따라간다(`follow`).
 */
export function ruleEditSession(initial: ReplacementView) {
  let base = initial;
  // 보냈지만 아직 끝나지 않은 편집마다 그 앞의 기준. 저장은 보낸 차례대로 끝난다.
  const before: ReplacementView[] = [];
  return {
    edit(change: Partial<ReplacementView>): ScreenEdit | null {
      const edit = ruleFieldEdit(base, change);
      if (edit?.kind === "edit_replacement") {
        before.push(base);
        base = edit.replacement;
      }
      return edit;
    },
    settle(saved: boolean) {
      const prior = before.shift();
      if (!saved && prior) base = prior;
    },
    follow(stored: ReplacementView) {
      if (before.length === 0) base = stored;
    },
    base: () => base,
  };
}
