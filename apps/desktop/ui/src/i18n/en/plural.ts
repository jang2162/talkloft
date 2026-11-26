// 영어 복수형(D-70 「번역 형식」). 한국어는 단위 명사(「3개」)라 복수형이 없다.

const rules = new Intl.PluralRules("en");

/** `count` 에 맞는 꼴. `other` 를 생략하면 `one` 에 s 를 붙인다. */
export function plural(count: number, one: string, other = `${one}s`): string {
  return rules.select(count) === "one" ? one : other;
}

const ordinals = new Intl.PluralRules("en", { type: "ordinal" });
const SUFFIXES: Record<string, string> = { one: "st", two: "nd", few: "rd", other: "th" };

/** 「1st」·「22nd」·「113th」꼴의 서수. */
export function ordinal(n: number): string {
  return `${n}${SUFFIXES[ordinals.select(n)] ?? "th"}`;
}

/** 「3 profiles」꼴. 숫자는 `en-US` 로 묶는다. */
export function count(n: number, one: string, other?: string): string {
  return `${n.toLocaleString("en-US")} ${plural(n, one, other)}`;
}
