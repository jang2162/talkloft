import type { ReplacementView, RuleHitsView, ScreenEdit } from "../bindings";

// 「사전」 화면(config.md 「1단계 설정 화면」의 사전 화면, D-68 「사전」)의 판단. 그리는 것은 `Dictionary.tsx`.

/** 방식 칩: 기본값(글자 그대로·조사 살림)과 다른 것만. 기본이면 비운다. */
export function ruleChips(rule: ReplacementView): string[] {
  const chips: string[] = [];
  if (rule.regex) chips.push("정규식");
  if (!rule.particles) chips.push("조사 안 살림");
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
  return n === 0 ? { text: "30일간 0회", dim: true } : { text: `${n}회`, dim: false };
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
