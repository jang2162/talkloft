import type { CommandError, NoticeId } from "../bindings";
import { t } from "../i18n/index.ts";

type Read = (id: NoticeId) => Promise<{ status: "ok"; data: string } | { status: "error"; error: CommandError }>;

export type NoticesLoad = { status: "ok"; text: string } | { status: "error"; error: CommandError };

/**
 * 「오픈소스 라이선스」 원문(distribution.md 「라이선스 고지」): 고지를 한꺼번에 읽어 `ids` 차례대로 한 텍스트로 잇는다.
 * 하나라도 못 읽으면 일부만 보이지 않고 처음 실패한 것의 오류를 돌려준다 — 빠진 고지를 모른 채 넘어가지 않게.
 */
export async function loadNotices(ids: NoticeId[], read: Read): Promise<NoticesLoad> {
  const results = await Promise.all(ids.map((id) => read(id)));
  const parts: string[] = [];
  for (const [i, r] of results.entries()) {
    if (r.status === "error") return r;
    parts.push(`${noticeHeading(t().about.notices[ids[i]])}\n\n${r.data.trimEnd()}`);
  }
  return { status: "ok", text: [t().about.appLicenseHeading, ...parts].join("\n\n") };
}

function noticeHeading(name: string): string {
  return `===== ${name} =====`;
}
