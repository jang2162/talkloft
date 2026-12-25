// 화면이 보이는 값으로 바꾸는 순수 함수.
import { type Key, t } from "./i18n/index.ts";
import type { OverviewRelay, RelayState } from "./types.ts";

export type Route = "overview" | "accounts" | "relay";
export type Tone = "ok" | "info" | "warn" | "error";

/** 화면 주소는 해시다(`#/accounts`, `#/relay`). 그 밖은 개요다. */
export function routeOf(hash: string): Route {
  if (hash === "#/accounts") return "accounts";
  if (hash === "#/relay") return "relay";
  return "overview";
}

const RELAY: Record<RelayState, { tone: Tone; label: Key; hint: Key | null }> = {
  off: { tone: "info", label: "relay.state.off", hint: "relay.hint.off" },
  empty: { tone: "info", label: "relay.state.empty", hint: "relay.hint.empty" },
  ready: { tone: "ok", label: "relay.state.ready", hint: null },
  missing_keys: { tone: "warn", label: "relay.state.missing_keys", hint: "relay.hint.missing_keys" },
  invalid: { tone: "error", label: "relay.state.invalid", hint: "relay.hint.invalid" },
};

/**
 * 릴레이 상태의 문구. `problems` 는 서버가 쓴 문장이라 언어가 섞여 있어, 화면은 `hint` 를 먼저 보이고 그 문장을 덧붙인다.
 */
export function relaySummary(relay: OverviewRelay) {
  if (!Object.hasOwn(RELAY, relay.state))
    return { tone: "warn" as Tone, label: String(relay.state), hint: null, problems: relay.problems };
  const { tone, label, hint } = RELAY[relay.state];
  return { tone, label: t(label), hint: hint && t(hint), problems: relay.problems };
}

const ERRORS: Record<string, Key> = {
  bad_key: "error.bad_key",
  network: "error.network",
  bad_host: "error.bad_host",
  bad_origin: "error.bad_origin",
  not_found: "error.not_found",
  bad_name: "error.bad_name",
  not_relay_device: "error.not_relay_device",
  bad_expiry: "error.bad_expiry",
  bad_limit: "error.bad_limit",
  no_public_url: "error.no_public_url",
  role_off: "error.role_off",
  no_recovery_key: "error.no_recovery_key",
  name_mismatch: "error.name_mismatch",
  internal: "error.internal",
  bad_request: "error.bad_request",
  unexpected: "error.unexpected",
  relay_off: "error.relay_off",
  stale: "error.stale",
  not_editable: "error.not_editable",
  no_previous: "error.no_previous",
  key_required: "error.key_required",
  cloud_not_confirmed: "error.cloud_not_confirmed",
  invalid: "error.invalid",
  missing_key: "error.missing_key",
  too_large: "error.too_large",
  not_json: "error.not_json",
  method_not_allowed: "error.method_not_allowed",
};

export function errorText(code: string): string {
  return Object.hasOwn(ERRORS, code) ? t(ERRORS[code]) : t("error.other", { code });
}
