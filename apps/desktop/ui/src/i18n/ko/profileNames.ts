// 기본 프로필 셋의 화면 언어 이름(D-70 「기본 프로필 이름」). 키는 기본 YAML(`crates/config/defaults/profiles.yaml`)의 `id`,
// 한국어 값은 그 YAML 의 `name` 과 같다(`profileName.test.ts` 가 본다). 셸이 「기본 이름 그대로」(`name_is_default`)라고
// 알린 프로필만 이 이름으로 보인다.

export const profileNames = {
  ai_coding: "AI 코딩 도구",
  messenger: "메신저",
  document: "문서",
};
