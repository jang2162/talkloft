import { lookup, t } from "./index.ts";

/**
 * 프로필 이름을 보이는 자리가 받는 꼴. 이름을 화면에 내는 함수·부품은 `Pick<ProfileView, "id" | "name">` 대신 이것을 받는다 —
 * `name_is_default` 가 빠진 꼴로 받으면 `profileName` 을 거치지 않고 `name` 을 그대로 내도 `tsc` 가 모른다(D-70 작업 B 리뷰).
 */
export type NamedProfile = { id: string; name: string | null; name_is_default: boolean };

/**
 * 화면에 보일 프로필 이름(D-70 「기본 프로필 이름」). 셸이 저장된 이름이 기본 YAML 의 이름 그대로라고 알렸으면
 * (`name_is_default`) 화면 언어의 이름을, 아니면 저장된 이름을, 이름이 없으면 `id` 를 보인다. 저장된 값은 바꾸지 않는다.
 */
export function profileName(profile: NamedProfile): string {
  if (profile.name_is_default) {
    const shown = lookup(t().profileNames, profile.id);
    if (shown) return shown;
  }
  return profile.name ?? profile.id;
}
