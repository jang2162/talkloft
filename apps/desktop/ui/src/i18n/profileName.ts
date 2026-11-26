import { lookup, t } from "./index.ts";

/**
 * 화면에 보일 프로필 이름(D-70 「기본 프로필 이름」). 셸이 저장된 이름이 기본 YAML 의 이름 그대로라고 알렸으면
 * (`name_is_default`) 화면 언어의 이름을, 아니면 저장된 이름을, 이름이 없으면 `id` 를 보인다. 저장된 값은 바꾸지 않는다.
 */
export function profileName(profile: { id: string; name: string | null; name_is_default: boolean }): string {
  if (profile.name_is_default) {
    const shown = lookup(t().profileNames, profile.id);
    if (shown) return shown;
  }
  return profile.name ?? profile.id;
}
