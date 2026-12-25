import type {
  CommandError,
  GatewayUserView,
  PipelineDisclosureView,
  RelayCheckView,
  RelayConnected,
  RelayProfileView,
  RelayScreenView,
  SyncDisconnectView,
  SyncRelayOfferView,
  SyncView,
  NotAppliedReason,
  SharedRelaysView,
} from "../bindings.ts";
import { commandErrorText } from "../format.ts";
import { lookup, t } from "../i18n/index.ts";
import { profileName } from "../i18n/profileName.ts";
import { fieldErrorText, vendorName } from "./screen.ts";
import { syncProblemText } from "./syncLogic.ts";
import type { Notice } from "./uikit.tsx";

// 「릴레이」 화면(D-74 「기기 쪽 설정과 화면」)의 상태 → 문구. `relayLogic.test.ts` 가 시험한다.

/** 연결 링크 칸: `talkloft-relay:` 로 시작할 때만 「연결」을 누를 수 있다. 꼴 검사는 셸(host `ConnectUri::parse`)이 한다. */
export function connectInputOk(input: string): boolean {
  return input.trim().startsWith("talkloft-relay:");
}

/** 전송 표시 문장들: 무엇이 어느 릴레이로 가는가, 그리고 연결 확인 뒤면 업스트림의 자기 신고(자체 서버 수, 클라우드 회사). */
export function disclosureLines(disclosure: PipelineDisclosureView): string[] {
  const text = t().relay.disclosure;
  const items = [text.audio];
  if (disclosure.dictionary) items.push(text.dictionary);
  if (disclosure.style_and_instructions) items.push(text.style);
  if (disclosure.selected_text) items.push(text.selectedText);
  const lines = [text.sends(disclosure.relay_host, text.join(...items))];
  if (!disclosure.upstreams) {
    lines.push(text.unchecked);
    return lines;
  }
  const own = disclosure.upstreams.filter((u) => u.vendor == null).length;
  if (own > 0) lines.push(text.ownServers(own));
  if (disclosure.cloud_vendors.length > 0) lines.push(text.cloud(disclosure.cloud_vendors.map(vendorName).join(", ")));
  lines.push(text.selfReport);
  return lines;
}

/** 연결 확인 결과 한 줄과 그 색. 묶음을 읽지 못하는 릴레이면 경고를 더한다. */
export function checkLine(
  check: RelayCheckView,
  synced = false,
): { text: string; tone: "ok" | "warn" | "error"; warning: string | null } {
  const text = t().relay.status;
  if (check.status === "failed") {
    // 동기화와 같은 토큰은 연결 링크가 없고, 새 링크로 풀리지도 않는다.
    const line = synced && check.code === "unauthorized" ? text.syncedUnauthorized : (text.failures[check.code] ?? text.failed);
    return { text: line, tone: "error", warning: null };
  }
  return {
    text: text.ok(check.relay_version),
    tone: check.reads_bundle ? "ok" : "warn",
    warning: check.reads_bundle ? null : text.oldRelay,
  };
}

function names(profiles: RelayProfileView[]): string {
  return profiles.map(profileName).join(", ");
}

/** 부작용 ①: 자기 방식이 통합 처리인 프로필은 「통합 처리로 받아쓰기」와 상관없이 릴레이로 간다. 없으면 `null`. */
export function integratedProfilesLine(view: RelayScreenView): string | null {
  if (view.integrated_profiles.length === 0) return null;
  return t().relay.integrated.profiles(names(view.integrated_profiles));
}

function providerNames(users: GatewayUserView[]): string {
  const { parts } = t().relay.gateway;
  return users.map((u) => `${parts[u.part]} ${u.provider}`).join(", ");
}

/** 끊으면 키가 없어지는 게이트웨이 제공자. 없으면 `null`. */
export function gatewayUsersLine(users: GatewayUserView[]): string | null {
  if (users.length === 0) return null;
  return t().relay.gateway.users(providerNames(users));
}

/**
 * 해제 안내: 서버의 토큰 해제 + (동기화를 쓰면) 동기화 기기 목록. D-74 「대가」. 동기화와 같은 기기 토큰(`shared`)이면 기기
 * 해제 하나가 둘을 끊는다(D-91).
 */
export function disconnectNotes(view: RelayScreenView, shared: string[] | null = null): string[] {
  const text = t().relay.disconnect;
  if (view.relay && shared?.includes(view.relay.id)) return [text.sharedDevice];
  return view.sync_connected ? [text.serverToken, text.alsoSync] : [text.serverToken];
}

/** 「릴레이 주소 쓰기」가 이미 있는 다른 주소를 덮으면 묻는 문장. 덮을 주소가 없거나 이미 게이트웨이면 `null`(바로 쓴다). */
export function gatewayReplaceText(current: string | null | undefined, gateway: string): string | null {
  if (!current || current === gateway) return null;
  return t().relay.gateway.replace(current, gateway);
}

// ---- 동기화 서버의 릴레이(D-91 「앱의 연결」) ----

/** 연결한 결과: 성공 문구, 지운 키의 제공자, 다른 릴레이를 바꿨으면 옛 기기 해제 부탁. */
export function relayConnectedLines(result: Extract<RelayConnected, { status: "connected" }>): string[] {
  const text = t().relay.connect;
  const lines = [result.reconnected ? text.reconnected : text.connected];
  if (result.keys_removed.length > 0) lines.push(text.keysRemoved(providerNames(result.keys_removed)));
  if (result.replaced_other) lines.push(text.replacedOther);
  return lines;
}

/** 적용하지 못한 까닭(구성 오류 코드와 제공자). 모르는 코드면 적지 않는다. */
function reasonLines(reason: NotAppliedReason | null): string[] {
  const texts = t().relay.connect.notAppliedReason;
  if (!reason || !Object.hasOwn(texts, reason.code)) return [];
  return [texts[reason.code as keyof typeof texts](reason.provider)];
}

/** 연결하지 못한 까닭과 할 일. */
export function linkFailureLines(result: Exclude<RelayConnected, { status: "connected" }>): string[] {
  const text = t().relay.connect;
  if (result.status === "rejected") return result.errors.map((e) => fieldErrorText(e));
  if (result.status === "key_required") return [text.keyRequired(result.providers.join(", "))];
  const lines =
    result.status === "not_applied"
      ? [text.notApplied, ...reasonLines(result.reason)]
      : [text.tokenNotStored];
  if (result.keys_removed.length > 0) lines.push(text.keysRemoved(providerNames(result.keys_removed)));
  if (result.replaced_other) lines.push(text.replacedOther);
  return lines;
}

/** 연결 흐름의 제안 자리에 적을 한 줄. 묻는 중(`null`)과 릴레이 없음 밖의 실패에만 있다. */
export function offerStatusLine(offer: SyncRelayOfferView | null): string | null {
  const text = t().relay.syncRelay;
  if (offer === null) return text.asking;
  return offer.status === "none" && offer.code !== "no_relay" ? text.offerFailed : null;
}

/** 제안을 보일 때: 서버에 쓸 릴레이가 있고 아직 쓰고 있지 않다. */
export function offerVisible(offer: SyncRelayOfferView | null): offer is Extract<SyncRelayOfferView, { status: "offer" }> {
  return offer?.status === "offer" && !offer.already_used;
}

/** 「이 서버의 릴레이도 쓰기」가 켜졌는가. 사람이 고르기 전(`choice` 가 `null`)에는 제안의 처음 값이다. */
export function relayWanted(offer: SyncRelayOfferView | null, choice: boolean | null): boolean {
  return offerVisible(offer) && (choice ?? offer.preselected);
}

type UseResult = { status: "ok"; data: RelayConnected } | { status: "error"; error: CommandError };

/** 연결 흐름에서 「다음」을 눌렀다. 고른 때에만 릴레이를 쓰고, 알릴 것이 있으면 돌려준다. 실패해도 동기화 연결은 남는다. */
export async function leaveScopes(wanted: boolean, useRelay: () => Promise<UseResult>): Promise<Notice | null> {
  if (!wanted) return null;
  const result = await useRelay();
  const text = t().relay.syncRelay;
  if (result.status === "error") {
    return { tone: "error", text: [text.onlyRelayFailed, commandErrorText(result.error)].join(" ") };
  }
  const data = result.data;
  if (data.status !== "connected") {
    return { tone: "error", text: [text.onlyRelayFailed, ...linkFailureLines(data)].join(" ") };
  }
  const warn = data.keys_removed.length > 0 || data.replaced_other;
  const [, ...rest] = relayConnectedLines(data);
  return { tone: warn ? "warn" : "ok", text: [text.connected, ...rest].join(" ") };
}

/** 제안하지 못한 까닭(`RelayOfferFailure::code`): 릴레이 없음, 연결 확인의 코드, 동기화 오류의 종류. */
export function offerNoneText(code: string): string {
  if (code === "no_relay") return t().relay.syncRelay.none;
  return lookup(t().relay.status.failures, code) ?? syncProblemText(code);
}

/** 「동기화 서버의 릴레이 쓰기」 단추: 동기화에 연결했고 그 릴레이를 쓰는 중(`syncRelayInUse`)이 아닐 때. 묻는 중(`null`)에는 숨긴다. */
export function showSyncRelayButton(view: RelayScreenView, inUse: boolean | null): boolean {
  return view.sync_connected && inUse === false;
}

/**
 * 함께 끊기는 릴레이를 묻고, 그 답(실패 포함)이 온 뒤에 쓰는 중인지 묻는다 — 두 명령이 같은 키체인 항목을 읽어 나란히
 * 부르면 허용 창이 겹친다. 돌려주는 함수를 부르면 더 묻지 않고 늦은 답을 버린다.
 */
export function askSyncRelay(
  ask: {
    shared: () => Promise<{ status: "ok"; data: SharedRelaysView } | { status: "error" }>;
    inUse: () => Promise<{ status: "ok"; data: boolean } | { status: "error" }>;
  },
  on: { shared: (ids: string[] | null) => void; inUse: (inUse: boolean) => void },
): () => void {
  let live = true;
  const failed = () => ({ status: "error" as const });
  void (async () => {
    const shared = await ask.shared().catch(failed);
    if (!live) return;
    on.shared(sharedFromResult(shared));
    const inUse = await ask.inUse().catch(failed);
    if (live) on.inUse(inUse.status === "ok" ? inUse.data : false);
  })();
  return () => {
    live = false;
  };
}

/** 동기화를 끊으면 함께 끊기는 릴레이. 없으면 `null`. */
export function sharedRelayLine({ relays, keyless_providers }: SharedRelaysView): string | null {
  const lines = relays.length > 0 ? [t().sync.disconnect.shared(relays.join(", "))] : [];
  if (keyless_providers.length > 0) lines.push(t().relay.gateway.users(keyless_providers.join(", ")));
  return lines.length > 0 ? lines.join(" ") : null;
}

/** `syncSharedRelays` 의 답. 읽지 못하면 `null`(모름) — 빈 목록으로 보면 「같은 릴레이 없음」이 된다. */
export function sharedFromResult(result: { status: "ok"; data: SharedRelaysView } | { status: "error" }): string[] | null {
  return result.status === "ok" ? result.data.relays : null;
}

/** 동기화 끊기의 결과: 릴레이에 막힘(까닭), 동기화를 못 끊음, 끊음. `force` 는 「그래도 끊기」로 부른 것. */
export function disconnectOutcome(
  result: SyncDisconnectView,
  force: boolean,
): { kind: "blocked" | "failed" | "done"; text: string; keys?: string } {
  const text = t().sync.disconnect;
  const lost = result.keyless_providers.length > 0 ? text.keysRemoved(result.keyless_providers.join(", ")) : null;
  if (result.status === "relay_blocked") {
    const reason = result.errors.map((e) => fieldErrorText(e)).join(" ") || commandErrorText(result.error);
    return { kind: "blocked", text: reason, ...(lost && { keys: lost }) };
  }
  const keyless = lost ? [lost] : [];
  if (result.status === "sync_failed") {
    const reason = commandErrorText(result.error);
    const failed = result.relays.length > 0 ? text.syncFailed(reason, result.relays.join(", ")) : `${reason}.`;
    return { kind: "failed", text: [failed, ...keyless].join(" ") };
  }
  const lines = [result.revoked ? text.done : text.doneNotRevoked, ...keyless];
  if (force) lines.push(text.tokenMayRemain);
  return { kind: "done", text: lines.join(" ") };
}

/**
 * 끊기 명령의 답을 정리한다. 어느 답이든 상태를 다시 읽는다 — 실패해도 host 가 연결을 먼저 지웠거나 릴레이 일부를 끊었을 수
 * 있다. `view` 가 `null` 이면 읽지 못한 것이다.
 */
export async function settleDisconnect(
  result: { status: "ok"; data: SyncDisconnectView } | { status: "error"; error: CommandError },
  force: boolean,
  readStatus: () => Promise<{ status: "ok"; data: SyncView } | { status: "error" }>,
): Promise<{ view: SyncView | null; kind: "blocked" | "failed" | "done"; text: string; keys?: string }> {
  const outcome =
    result.status === "ok"
      ? disconnectOutcome(result.data, force)
      : { kind: "failed" as const, text: commandErrorText(result.error) };
  const status = await readStatus();
  return { ...outcome, view: status.status === "ok" ? status.data : null };
}
