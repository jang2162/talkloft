import type {
  GatewayUserView,
  PipelineDisclosureView,
  RelayCheckView,
  RelayProfileView,
  RelayScreenView,
} from "../bindings.ts";
import { t } from "../i18n/index.ts";
import { profileName } from "../i18n/profileName.ts";
import { vendorName } from "./screen.ts";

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
export function checkLine(check: RelayCheckView): { text: string; tone: "ok" | "warn" | "error"; warning: string | null } {
  const text = t().relay.status;
  if (check.status === "failed") {
    return { text: text.failures[check.code] ?? text.failed, tone: "error", warning: null };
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

/** 끊으면 키가 없어지는 게이트웨이 제공자. 없으면 `null`. */
export function gatewayUsersLine(users: GatewayUserView[]): string | null {
  if (users.length === 0) return null;
  const text = t().relay.gateway;
  return text.users(users.map((u) => `${text.parts[u.part]} ${u.provider}`).join(", "));
}

/** 해제 안내: 이 기기 토큰을 지운다 + 릴레이 서버의 토큰 해제 + (동기화를 쓰면) 동기화 기기 목록. D-74 「대가」. */
export function disconnectNotes(view: RelayScreenView): string[] {
  const text = t().relay.disconnect;
  return view.sync_connected ? [text.serverToken, text.alsoSync] : [text.serverToken];
}

/** 「릴레이 주소 쓰기」가 이미 있는 다른 주소를 덮으면 묻는 문장. 덮을 주소가 없거나 이미 게이트웨이면 `null`(바로 쓴다). */
export function gatewayReplaceText(current: string | null | undefined, gateway: string): string | null {
  if (!current || current === gateway) return null;
  return t().relay.gateway.replace(current, gateway);
}
