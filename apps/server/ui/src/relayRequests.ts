// 릴레이 화면의 요청과, 서버의 자리를 사람이 읽는 이름으로 바꾸는 것.
import { type Api, ApiError } from "./api.ts";
import { type Key, t } from "./i18n/index.ts";
import { type Draft, type Item, type Role, savedOf, toEntry, toSave } from "./relayLogic.ts";
import { type Event, locate, type Located } from "./relayState.ts";
import type { RelayTestReply, RelayTestRequest, RelayView } from "./types.ts";

const FIELD_LABELS: Record<string, Key> = {
  id: "relayScreen.field.id",
  type: "relayScreen.field.type",
  base_url: "relayScreen.field.base_url",
  model: "relayScreen.field.model",
  timeout_ms: "relayScreen.field.timeout_ms",
  api_key: "relayScreen.field.api_key",
  vocabulary: "relayScreen.field.vocabulary",
  language: "relayScreen.field.language",
  reasoning_effort: "relayScreen.field.effort",
  effort: "relayScreen.field.effort",
  allow_cloud: "relayScreen.field.allow_cloud",
};

/** 모르는 칸은 서버가 적은 이름 그대로다. */
export function fieldName(field: string): string {
  return Object.hasOwn(FIELD_LABELS, field) ? t(FIELD_LABELS[field]) : field;
}

/** `정리 2번 「claude」 · API 키` */
export function placeName(place: Located): string {
  const name = t("relayScreen.place", {
    role: t(`relayScreen.${place.role!}`),
    n: place.index + 1,
    id: place.id ?? "?",
  });
  return place.field ? `${name} · ${fieldName(place.field)}` : name;
}

/** 시험은 항목 하나를 보내 서버의 번호가 늘 `[0]` 이다. 칸 이름을 앞에 두고 번호를 뗀다. */
export function testLine(place: Located): string {
  if (!place.role) return place.line;
  const why = place.line.replace(/^(stt|llm)\[\d+\](\.[A-Za-z0-9_-]+)?:?\s*/, "");
  return [place.field && fieldName(place.field), why].filter(Boolean).join(": ");
}

/** `ApiError` 가 아닌 예외의 글은 쓰지 않는다. */
const refusal = (error: unknown) =>
  error instanceof ApiError ? { code: error.code, problems: error.problems } : { code: "unexpected", problems: [] };

export async function saveRelay(api: Api, view: RelayView, draft: Draft): Promise<Event> {
  try {
    const next = await api.post<RelayView>("/api/relay/save", toSave(view, draft));
    return { type: "saved", view: next, notice: "saved" };
  } catch (error) {
    const { code, problems } = refusal(error);
    return { type: "saveFailed", failure: { code, places: locate(problems, draft) } };
  }
}

export async function testUpstream(api: Api, view: RelayView, role: Role, item: Item): Promise<Event> {
  const body: RelayTestRequest = { role, entry: toEntry(savedOf(view, role, item), item) };
  try {
    return { type: "tested", item, reply: await api.post<RelayTestReply>("/api/relay/test", body) };
  } catch (error) {
    const { code, problems } = refusal(error);
    return { type: "tested", item, failure: { code, places: locate(problems, { stt: [item], llm: [item] }) } };
  }
}

/** 거절의 자리는 직전 판의 것이라 그 이름을 붙여 던진다. */
export async function restoreRelay(api: Api, view: RelayView): Promise<RelayView> {
  try {
    return await api.post<RelayView>("/api/relay/restore", { revision: view.revision });
  } catch (error) {
    if (!(error instanceof ApiError)) throw error;
    const lines = locate(error.problems, view.previous!).map((p) => (p.role ? `${placeName(p)} — ${p.line}` : p.line));
    if (error.code === "missing_key") lines.push(t("relayScreen.restoreKeyHint"));
    throw new ApiError(error.status, error.code, lines);
  }
}
