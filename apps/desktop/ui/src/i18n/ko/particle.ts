// 한국어 사전이 문장 안에서 쓰는 조사 고르기. 영어 사전은 쓰지 않는다.

/**
 * 목적격 조사(을/를). 끝 글자의 받침으로 고른다: 한글은 받침, 숫자는 한국어 읽기(일·삼·육·칠·팔·영), 영문 한 글자는 이름
 * (엘·엠·엔·알), 영문 낱말은 끝 글자(b·k·l·m·n·p 와 ng — 탭·슬랙·메일·리턴). 낱말 읽기는 어림이라 「Shift」(시프트) 같은
 * 것은 틀릴 수 있다. 앱 이름·키 이름 뒤에만 쓴다.
 */
export function objectParticle(word: string): "을" | "를" {
  const trimmed = word.replace(/[^\p{L}\p{N}]+$/u, "");
  const last = trimmed.at(-1);
  if (last == null) return "를";
  const code = last.charCodeAt(0) - 0xac00;
  if (code >= 0 && code < 11172) return code % 28 === 0 ? "를" : "을";
  if (/[0-9]/.test(last)) return "013678".includes(last) ? "을" : "를";
  const token = trimmed.match(/[A-Za-z]+$/)?.[0];
  if (token == null) return "를";
  if (token.length === 1) return "LMNR".includes(token.toUpperCase()) ? "을" : "를";
  return /(?:[bklmnp]|ng)$/i.test(token) ? "을" : "를";
}

/** 공동격 조사(과/와). 끝 글자가 한글일 때만 받침으로 고르고, 그 밖은 「와」다. 한국어 낱말로 끝나는 이름 뒤에만 쓴다. */
export function withParticle(word: string): "과" | "와" {
  return subjectParticle(word) === "이" ? "과" : "와";
}

/** 주격 조사(이/가). 끝 글자가 한글일 때만 받침으로 고르고, 그 밖은 「가」다. 전송 표시처럼 한국어 낱말로 끝나는 말 뒤에만 쓴다. */
export function subjectParticle(word: string): "이" | "가" {
  const last = word.at(-1);
  if (last == null) return "가";
  const code = last.charCodeAt(0) - 0xac00;
  return code >= 0 && code < 11172 && code % 28 !== 0 ? "이" : "가";
}
