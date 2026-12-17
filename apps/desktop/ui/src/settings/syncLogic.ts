import type { FirstSyncScopeView, HeldView, SyncScope, SyncScopeCount, SyncScopeView, SyncView } from "../bindings.ts";
import type { Tone } from "../format.ts";
import { formatDateTime, lookup, t } from "../i18n/index.ts";

// 「동기화」 화면(D-71 「데스크톱에서 보이는 것」)의 순수 함수. `syncLogic.test.ts` 가 시험한다.

/** 복구 암호문구의 가장 짧은 길이(글자 수). `talkloft-sync` 의 `MIN_PASSPHRASE_CHARS` 와 같다(NFC 뒤 유니코드 스칼라). */
export const MIN_PASSPHRASE_CHARS = 12;

/** 연결 코드의 앞부분. 붙여 넣은 것이 초대 링크인지 연결 코드인지 가린다. */
export const LINK_CODE_PREFIX = "talkloft-sync:";

export function passphraseLength(text: string): number {
  return [...text.normalize("NFC")].length;
}

export function passphraseOk(text: string): boolean {
  return passphraseLength(text) >= MIN_PASSPHRASE_CHARS;
}

/**
 * 「동기화 키 바꾸기」를 물을 수 있는가: 복구 암호문구가 길이 하한을 넘거나, 「없이 바꾸기」를 골랐다. 단추와 칸의 Enter 가
 * 같은 판정을 쓴다 — 짧거나 빈 암호문구로 확인 단계까지 가면 셸이 키를 바꾸기 전에 거절해(`wrap_key_with` 의 길이 하한)
 * 확인하고 나서야 오류를 본다.
 */
export function rotateReady(noRecovery: boolean, passphrase: string): boolean {
  return noRecovery || passphraseOk(passphrase);
}

/** 동기화 오류(`SyncProblem::kind`)의 문구. 모르는 값이면 일반 문구다. */
export function syncProblemText(problem: string): string {
  const text = t().sync;
  return lookup(text.problems, problem) ?? text.problemUnknown;
}

export function scopeName(scope: SyncScope): string {
  return t().sync.scopes[scope];
}

/** 보류 사유 문구와 붙일 진단 줄. */
export function heldText(held: HeldView): { text: string; details: string[] } {
  const text = t().sync.held;
  switch (held.kind) {
    case "newer_schema":
      return { text: text.newer_schema(held.found, held.supported), details: [] };
    case "rejected": {
      // 없는 언어 팩(D-76 작업 F)은 팩 `id` 만 온다 — 팩 이름만 보이고 팩 내용은 이 기기에 없다. 다른 문제가 함께 있으면
      // 그 진단 줄과 일반 문구를 뒤에 붙인다.
      if (held.missing_language_packs.length === 0) return { text: text.rejected, details: held.messages };
      const packs = text.missingLanguagePacks(held.missing_language_packs.join(", "));
      if (held.messages.length === 0) return { text: packs, details: [] };
      return { text: `${packs} ${text.rejected}`, details: held.messages };
    }
    default:
      return { text: text[held.kind], details: [] };
  }
}

/**
 * 몫 한 줄 아래의 알림. 보류면 그 사유, 아니면 기록 몫에는 켜는 대가 문장(D-71 「대가」)을 늘 보인다 — 꺼져 있을 때 켜기 전에
 * 읽게, 켜져 있을 때 무엇이 모이는지 잊지 않게.
 */
export function scopeNote(scope: SyncScopeView): { tone: Tone; text: string; details: string[] } | null {
  if (scope.held) {
    // 기록 몫의 거절은 서버에서 가리키는 행이 사라진 때뿐이라 설정 몫의 「이 기기에서 고치면」 대신 회복할 일을 보인다.
    if (scope.scope === "history" && scope.held.kind === "rejected") {
      return { tone: "warn", text: t().sync.held.history_missing, details: [] };
    }
    const held = heldText(scope.held);
    return { tone: "warn", text: held.text, details: held.details };
  }
  if (scope.scope === "history") return { tone: "info", text: t().sync.historyCost, details: [] };
  return null;
}

/** 상태 줄: 마지막 동기화, 올리지 못한 변경, 보류 수. `tone` 은 보류·오류가 있으면 경고다. */
export function statusSummary(view: SyncView): { lastSynced: string; pending: number; held: number; tone: Tone } {
  const text = t().sync.status;
  const held = view.scopes.filter((s) => s.held).length;
  return {
    lastSynced: view.last_synced_at == null ? text.never : formatDateTime(view.last_synced_at, { dateStyle: "medium", timeStyle: "short" }),
    pending: view.pending,
    held,
    tone: view.needs_attention || view.last_error ? "error" : held > 0 ? "warn" : "ok",
  };
}

/** 「다른 기기의 더 나중 값으로 바뀜: 프로필 N개, 사전 M개」. 없으면 `null`. */
export function overwrittenText(counts: SyncScopeCount[]): string | null {
  const shown = counts.filter((c) => c.count > 0);
  if (shown.length === 0) return null;
  const text = t().sync;
  return text.overwritten(shown.map((c) => text.overwrittenPart(scopeName(c.scope), c.count)).join(", "));
}

/** 첫 동기화 미리보기 한 몫의 한 줄(「프로필: 서버 값으로 2개, 이 기기에서 1개 지움」). */
export function firstSyncLine(scope: FirstSyncScopeView): string {
  const text = t().sync.firstLine;
  const parts = [
    scope.from_server > 0 ? text.fromServer(scope.from_server) : null,
    scope.kept_local > 0 ? text.keptLocal(scope.kept_local) : null,
    scope.removed_local > 0 ? text.removedLocal(scope.removed_local) : null,
  ].filter((p): p is string => p !== null);
  return `${scopeName(scope.scope)}: ${parts.length > 0 ? parts.join(", ") : text.nothing}`;
}

/** 붙여 넣은 글자가 연결할 수 있는 모양인가(초대 링크 또는 연결 코드). 서버 주소 검사는 셸이 한다. */
export function connectInputOk(input: string): boolean {
  const trimmed = input.trim();
  return trimmed.startsWith(LINK_CODE_PREFIX) || /^https?:\/\/.+\/invite\/[A-Za-z0-9_-]+$/.test(trimmed);
}

/** 붙여 넣은 글자가 복구 초대 링크(`…/recover/<코드>`, D-79) 모양인가. */
export function recoveryLinkOk(input: string): boolean {
  return /^https?:\/\/.+\/recover\/[A-Za-z0-9_-]+$/.test(input.trim());
}

/**
 * 이 기기에 맞는 동기화 키가 없는가(D-79): 다른 기기가 키를 바꿔 몫이 `key_version` 으로 보류됐거나, 복구 초대로 붙은 뒤
 * 암호문구를 아직 맞히지 못했다. 「동기화 키 되찾기」 카드를 보일 때. `missing` 이면 키가 아예 없다.
 */
export function keyTrouble(view: SyncView): "changed" | "missing" | null {
  if (!view.connection) return null;
  if (view.needs_key) return "missing";
  return view.scopes.some((s) => s.held?.kind === "key_version") ? "changed" : null;
}

/**
 * 「동기화 키 되찾기」 뒤 연결 흐름을 밟는가(D-79, sync.md 「복구」). 키가 아예 없던 새 기기(`fresh`, 복구 초대 뒤 암호문구를
 * 틀렸다)는 연결 코드로 붙을 때처럼 몫 고르기부터 — 새 기기의 처음 값이 서버의 옛 톰스톤을 이길 수 있어 ④의 「바꾸기」를 고를
 * 자리가 필요하다. 옛 키만 있던 기기는 흐름 없이 합친다.
 */
export function flowAfterUnlock(fresh: boolean): "scopes" | null {
  return fresh ? "scopes" : null;
}

/** 무엇으로 붙었는가. 초대 링크면 이 기기가 계정을 만든 첫 기기다. */
export type ConnectOrigin = "invite" | "link";

export function connectOrigin(input: string): ConnectOrigin {
  return input.trim().startsWith(LINK_CODE_PREFIX) ? "link" : "invite";
}

/**
 * 연결 흐름 ② 다음. 복구 암호문구(③)는 계정을 만든 첫 기기만 정한다 — 복구본은 계정에 하나라 연결 코드로 붙은 기기가
 * 정하면 첫 기기의 암호문구를 말없이 바꾼다(D-71 「종단간 암호화」). 나중 기기에서 바꾸는 것은 연결 뒤 「복구 암호문구
 * 바꾸기」다.
 */
export function stepAfterScopes(origin: ConnectOrigin): "recovery" | "first" {
  return origin === "invite" ? "recovery" : "first";
}
