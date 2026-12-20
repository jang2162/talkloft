import type {
  ApiKeyView,
  CommandError,
  ContentDebugStatus,
  CatalogChoice,
  ExportPlan,
  FieldError,
  FieldErrorCode,
  HotkeyOverrideView,
  InstalledAppView,
  HotkeyField,
  HotkeyName,
  InputDevice,
  KeyCheck,
  LlmMethod,
  LocalServerInstall,
  LocalServerProbe,
  ModelList,
  ModelListFailure,
  PartView,
  ProfileLanguage,
  ProfileLlmMethod,
  ProfileLlmView,
  ProfileSpeechView,
  ProfileView,
  RemoteCheck,
  RemoteChoiceView,
  RemoteKind,
  RetentionView,
  Saved,
  SpeechMode,
  SttDisclosureView,
  YieldView,
} from "../bindings.ts";
import { commandErrorText, keyLabel, type Tone } from "../format.ts";
import { lookup, t } from "../i18n/index.ts";
import { type NamedProfile, profileName } from "../i18n/profileName.ts";

// 설정 화면(config.md 「1단계 설정 화면」·「설정 화면: 정리 방식(LLM)」)의 상태 → 문구. `screen.test.ts` 가 시험한다.

// --- 칸 문구 ---------------------------------------------------------------------------------

/** hotkeys-profiles.md 「전역 단축키 목록」의 설명을 줄인 이름. */
export function hotkeyTitles(): Record<HotkeyName, string> {
  return t().prefs.hotkeyTitles;
}

export function hotkeyText(field: HotkeyField, mac: boolean): string {
  return field.keys == null ? t().common.none : keyLabel(field.keys, mac);
}

/** 겹친 상대의 이름: 단축키 줄의 이름, 프로필, 선택 텍스트 빼기. 목록에 없는 프로필은 `id` 로 부른다. */
function ownerName(by: YieldView, profiles: readonly NamedProfile[]): string {
  const text = t().common.hotkey;
  switch (by.kind) {
    case "hotkey":
      return hotkeyTitles()[by.name];
    case "profile": {
      const profile = profiles.find((p) => p.id === by.id);
      return text.ownerProfile(profile ? profileName(profile) : by.id);
    }
    case "drop_selection":
      return text.ownerDropSelection;
  }
}

/** 다른 단축키와 같은 키라 쓰지 않는 줄(`HotkeyField.yields_to`)의 까닭. */
export function yieldsToText(to: YieldView, profiles: readonly NamedProfile[] = []): string {
  return t().common.hotkey.yieldsTo(ownerName(to, profiles));
}

export const MODES = ["hybrid", "push_to_talk", "toggle", "double_tap"] as const;

/** 화면에서 고르는 받아쓰기 언어(config.md 「1단계 설정 화면」). `null` 은 자동 감지. */
export function languages(): { value: string | null; label: string }[] {
  const text = t().prefs.languages;
  return [
    { value: "ko", label: text.ko },
    { value: "en", label: text.en },
    { value: null, label: text.auto },
  ];
}

export function languageLabel(value: string | null): string {
  return languages().find((l) => l.value === value)?.label ?? value ?? t().prefs.languages.auto;
}

/** 입력 장치 고르기. `default` 는 시스템 기본 장치이고, 저장된 장치가 지금 없으면 끝에 「연결 안 됨」으로 둔다. */
export function deviceOptions(devices: InputDevice[], configured: string): { value: string; label: string }[] {
  const text = t().prefs;
  const system = devices.find((d) => d.is_default);
  const options = [
    { value: "default", label: system ? text.systemDeviceNamed(system.name) : text.systemDevice },
    ...devices.map((d) => ({ value: d.name, label: d.name })),
  ];
  if (!options.some((o) => o.value === configured)) {
    options.push({ value: configured, label: text.disconnected(configured) });
  }
  return options;
}

/** 칸 옆 오류 한 줄(설정 화면과 첫 실행 안내가 같이 쓴다). 칸 대부분은 기기 설정이라 다른 몫일 때만 몫 이름을 붙인다. */
export function fieldErrorText(error: FieldError, profiles: readonly NamedProfile[] = []): string {
  const where = [error.part === "config" ? "" : partLabel(error.part), error.path].filter(Boolean).join(" ");
  const message = fieldErrorMessage(error, profiles);
  return where ? `${where}: ${message}` : message;
}

/**
 * 칸 거절의 이유. 코드가 있으면(화면에서 고칠 수 있는 칸의 거절, D-70) 지금 언어의 문장이고, 없으면(설정 검증 진단 등)
 * 셸의 한국어 문장 그대로다.
 */
export function fieldErrorMessage(error: FieldError, profiles: readonly NamedProfile[] = []): string {
  return error.code ? fieldErrorCodeText(error.code, profiles) : error.message;
}

function fieldErrorCodeText(code: FieldErrorCode, profiles: readonly NamedProfile[]): string {
  const text = t().fieldErrors;
  switch (code.kind) {
    case "keys_unknown":
      return text.keys_unknown(code.notation);
    case "hotkey_taken":
      return text.hotkey_taken(ownerName(code.by, profiles));
    case "unknown_hotkey_mode":
      return text.unknown_hotkey_mode(code.value);
    case "unknown_value":
      return text.unknown_value(code.value);
    case "unknown_model":
      return text.unknown_model(code.model);
    case "unknown_quant":
      return text.unknown_quant(code.model, code.quant);
    case "language_not_pickable":
      return text.language_not_pickable(code.value);
    case "unknown_ui_language":
      return text.unknown_ui_language(code.value);
    case "id_taken":
      return text.id_taken(code.id);
    case "profile_missing":
      return text.profile_missing(code.id);
    case "not_remote_provider":
      return text.not_remote_provider(code.id);
    case "pack_not_here":
      return text.pack_not_here(code.id);
    case "mixed_not_in_pack":
      return text.mixed_not_in_pack(code.value);
    case "new_relay_id":
      return text.new_relay_id(code.id);
    default:
      // 값이 없는 코드는 글자 그대로다. 값이 있는 코드를 위에 두지 않으면 함수가 그대로 와 `tsc` 가 막는다.
      return text[code.kind];
  }
}

/** 칸 저장 결과. 저장하지 않았으면 오류 줄(키 경로와 이유)을 그 칸 옆에 보인다. */
export function savedMessage(
  result: Saved | { status: "error"; error: CommandError },
  profiles: readonly NamedProfile[] = [],
): {
  text: string;
  tone: Tone;
  details: string[];
} {
  const text = t().common;
  switch (result.status) {
    case "saved":
      return result.warnings.length
        ? { text: text.savedWithWarnings, tone: "warn", details: result.warnings }
        : { text: text.saved, tone: "ok", details: [] };
    case "rejected":
      return { text: text.notSaved, tone: "error", details: result.errors.map((e) => fieldErrorText(e, profiles)) };
    case "error":
      return { text: text.saveFailed(commandErrorText(result.error)), tone: "error", details: [] };
  }
}

// --- 미리보기·변경 기록 --------------------------------------------------------------------------

export function partLabel(name: string): string {
  return lookup(t().transfer.parts, name) ?? name;
}

export function changeSourceLabel(source: string): string {
  return lookup(t().transfer.sources, source) ?? source;
}

/** 몫 하나의 미리보기(config.md 「가져오기」 6, 「되돌리기」). 순서 바뀜은 수와 따로 보인다. */
export function previewSummary(part: PartView): {
  title: string;
  counts: string;
  lines: { label: string; items: string[] }[];
  empty: boolean;
} {
  const text = t().transfer.summary;
  const groups = [
    [text.groups.keys, part.keys],
    [text.groups.profiles, part.profiles],
    [text.groups.vocabulary, part.vocabulary],
    [text.groups.replacements, part.replacements],
  ] as const;
  const lines: { label: string; items: string[] }[] = [];
  let added = 0;
  let changed = 0;
  let removed = 0;
  let reordered = false;
  for (const [label, changes] of groups) {
    added += changes.added.length;
    changed += changes.changed.length;
    removed += changes.removed.length;
    reordered ||= changes.reordered;
    for (const [verb, items] of [
      [text.added, changes.added],
      [text.changed, changes.changed],
      [text.removed, changes.removed],
    ] as const) {
      if (items.length) lines.push({ label: text.line(label, verb), items: items.map((i) => i || text.wholeBody) });
    }
    if (changes.reordered) lines.push({ label: text.reordered(label), items: [] });
  }
  const empty = added + changed + removed === 0 && !reordered;
  return {
    title: `${partLabel(part.part)} (${part.file})`,
    counts: empty
      ? text.nothing
      : [
          text.count(text.added, added),
          text.count(text.changed, changed),
          text.count(text.removed, removed),
          ...(reordered ? [text.orderChanged] : []),
        ].join(" · "),

    lines,
    empty,
  };
}

/** 내보낼 폴더에 이미 있는 같은 이름 파일. 있으면 그 목록을 보이고 덮어쓸지 묻는다. */
export function exportConflicts(plan: ExportPlan): string[] {
  return plan.files.filter((f) => f.exists).map((f) => f.file);
}

// --- API 키·내용 디버그 ---------------------------------------------------------------------------

/** 키 상태 문구. 읽지 못했으면(저장소 잠김·거부) 「없음」과 나눠 보이고 그 이유를 칸 옆에 둔다. */
export function apiKeyText(key: ApiKeyView): { label: string; tone: Tone; reason: string | null } {
  const env = key.source === "env";
  const text = t().keys.state;
  switch (key.state.kind) {
    case "present":
      return { label: env ? text.envPresent(key.name) : text.present, tone: "ok", reason: null };
    case "missing":
      return { label: env ? text.envMissing(key.name) : text.missing, tone: "warn", reason: null };
    case "unreadable":
      return { label: env ? text.envUnreadable(key.name) : text.unreadable, tone: "error", reason: key.state.reason };
    case "other_server":
      return {
        label: text.otherServer,
        tone: "error",
        reason: `${t().common.tokenOtherServer} ${text.otherServerProviders(key.other_server.join(", "))}`,
      };
    case "reserved":
      return { label: text.reserved, tone: "error", reason: t().common.secretNameReserved };
    case "token_unreadable":
      return { label: text.unreadable, tone: "error", reason: t().common.tokenUnreadable };
  }
}

/**
 * 키 줄의 주 줄 이름과 「자세히」에 내릴 참조. 주 줄에는 그 키를 쓰는 제공자 이름을 보이고, 구현 용어인 참조
 * (`keychain:<이름>`·`env:<변수>`)는 「자세히」 아래로 내린다(D-68, config.md 「설정 창의 틀」). 참조하는 제공자가
 * 없는 줄은 생기지 않지만, 비면 키 이름으로 둔다.
 */
export function apiKeyLabels(key: ApiKeyView): { title: string; reference: string; input: string } {
  const title = key.providers.length > 0 ? key.providers.join(", ") : key.name;
  return {
    title,
    reference: `${key.source === "keychain" ? "keychain" : "env"}:${key.name}`,
    // 입력 칸의 이름(`aria-label`)은 보이는 주 줄 이름을 따른다. 화면 읽기가 보이지 않는 참조 이름을 읽지 않게 한다.
    input: t().keys.input(title),
  };
}

/** 「문제 해결」의 내용 디버그(logging.md 「내용 디버그 모드」). 켜져 있어도 시간을 다시 고르면 지금부터 다시 센다. */
export function contentDebugView(status: ContentDebugStatus): {
  text: string;
  tone: Tone;
  canTurnOn: boolean;
  canTurnOff: boolean;
} {
  const text = t().troubleshoot.contentDebug;
  if (status.unavailable) {
    return { text: text.unavailable, tone: "warn", canTurnOn: false, canTurnOff: false };
  }
  if (status.active) {
    return {
      text: text.on(status.until_local ?? ""),
      tone: "warn",
      canTurnOn: true,
      canTurnOff: true,
    };
  }
  return { text: text.off, tone: "info", canTurnOn: true, canTurnOff: false };
}

// --- 정리 방식(LLM) (config.md 「설정 화면: 정리 방식(LLM)」, D-48) ----------------------------------------

/** 방식 네 가지. 순서는 설계 표 그대로다. */
export function llmMethods(): { value: LlmMethod; label: string }[] {
  const text = t().prefs.cleanup.methods;
  return (["api_then_local", "local_only", "api_only", "no_llm"] as const).map((value) => ({ value, label: text[value] }));
}

/** 저장된 체인이 넷과 다르면(`null`) 「사용자 지정」과 그 체인. */
export function llmMethodLabel(method: LlmMethod | null, chain: string[]): string {
  if (method == null) return t().prefs.cleanup.custom(chainText(chain));
  return llmMethods().find((m) => m.value === method)?.label ?? method;
}

export function chainText(chain: string[]): string {
  return chain.length ? `[${chain.join(", ")}]` : "[]";
}

const usesLocal = (method: LlmMethod | null) => method === "api_then_local" || method === "local_only";
const usesApi = (method: LlmMethod | null) => method === "api_then_local" || method === "api_only";

/**
 * 방식이 쓰지 않는 칸은 숨기지 않고 흐리게 둔다(값은 남는다). 「사용자 지정」이면 어느 칸이 쓰이는지 화면이 판단하지
 * 않으므로 흐리게 하지 않는다.
 */
export function llmFieldDimmed(method: LlmMethod | null, field: "api" | "local"): boolean {
  if (method == null) return false;
  return field === "api" ? !usesApi(method) : !usesLocal(method);
}

export function lowMemoryText(): string {
  return t().prefs.cleanup.lowMemory;
}

/**
 * D-46 메모리 경고: 방식이 로컬을 쓰고(「API 먼저」·「로컬만」) 자체 서버 주소가 없거나 루프백이고(D-55 — 내 서버로 보내면
 * 이 기기 메모리를 쓰지 않는다) macOS 기기 메모리가 24GB 미만일 때만. 판정하지 못했으면(`null`) 보이지 않는다. 고르는
 * 것은 막지 않는다.
 */
export function lowMemoryWarning(
  method: LlmMethod | null,
  belowRecommended: boolean | null,
  localOnThisDevice = true,
): boolean {
  return usesLocal(method) && localOnThisDevice && belowRecommended === true;
}

/** 자체 서버가 이 기기에 있는가: 주소가 없거나 루프백이다(`OpenAiCompatibleLlm` 의 `text_leaves_device` 와 같은 판정). */
export function localOnThisDevice(llm: { local_base_url: string | null; local_loopback: boolean }): boolean {
  return llm.local_base_url == null || llm.local_loopback;
}

/** 방식이 로컬을 쓰고 자체 서버 주소가 루프백이 아니면 「받아쓴 텍스트가 <호스트>로 전송돼요」(D-55). */
export function localTransmissionText(
  method: LlmMethod | null,
  llm: { local_base_url: string | null; local_loopback: boolean; local_host: string | null },
): string | null {
  if (!usesLocal(method) || localOnThisDevice(llm)) return null;
  const text = t().prefs.cleanup;
  return text.localSentTo(llm.local_host ?? text.localFallbackHost);
}

export function apiTransmissionText(): string {
  return t().prefs.cleanup.apiSent;
}

/** 방식이 API 를 쓰면 전송 안내(첫 실행 안내 1단계와 같은 표현). */
export function apiTransmissionNotice(method: LlmMethod | null): boolean {
  return usesApi(method);
}

/** 이 칸을 따르지 않는 프로필 한 줄. */
export function profileLlmText(profile: ProfileLlmView): string {
  if (!profile.cleanup) return t().prefs.cleanup.profileOff(profileName(profile));
  return `${profileName(profile)}: ${chainText(profile.chain ?? [])}`;
}

export function modelListFailureText(reason: ModelListFailure): string {
  return t().prefs.cleanup.listFailure[reason];
}

/** 「찾기」 결과: 응답한 서버와, 하나도 없는지. */
export function foundServers(probes: LocalServerProbe[]): {
  found: { name: string; baseUrl: string; models: string[] }[];
  none: boolean;
} {
  const found = probes.flatMap((p) =>
    p.result.kind === "listed" ? [{ name: p.name, baseUrl: p.base_url, models: p.result.models }] : [],
  );
  return { found, none: found.length === 0 };
}

/**
 * 「찾기」로 못 찾았을 때 보일 설치 안내 링크. 누르면 백엔드가 고정 주소를 기본 브라우저로 연다(`openLocalServerInstall`) —
 * 화면은 어느 서버인지만 넘긴다.
 */
export function localServerInstall(): { server: LocalServerInstall; name: string }[] {
  const text = t().prefs.cleanup.install;
  return [
    { server: "ollama", name: text.ollama },
    { server: "lm_studio", name: text.lm_studio },
  ];
}

/**
 * 「정리 방식」 묶음을 열 때(또는 다른 곳에서 설정이 바뀌어 다시 읽을 때) 저장된 주소의 모델 목록을 읽을지. 방식이 로컬을
 * 쓸 때(「API 먼저」·「로컬만」)만, 저장된 주소가 있고 그 주소를 아직 읽지 않았을 때만이다(config.md, 규칙 11). 주소 칸을
 * 저장한 뒤에는 방식과 상관없이 읽는다 — 그것은 저장한 자리에서 따로 부른다.
 */
export function listModelsOnOpen(method: LlmMethod | null, url: string | null, listedFor: string | null): boolean {
  return usesLocal(method) && url != null && url !== listedFor;
}

/**
 * 안내의 API 고르기에서 키를 다시 넣지 않고 「API만」을 고를 수 있는가: `anthropic-fast` 가 참조하는 `keychain:` 키가 이미
 * 보안 저장소에 있다(「설정 도우미 다시 실행」).
 */
export function apiKeyReady(keys: ApiKeyView[] | null, llm: { api_key: string | null; api_key_env: boolean }): boolean {
  if (!keys || !llm.api_key || llm.api_key_env) return false;
  return keys.some((k) => k.source === "keychain" && k.name === llm.api_key && k.state.kind === "present");
}

/** 로컬 모델 칸: 목록을 받았으면 고르기, 못 받았으면 글칸과 이유. 지금 모델이 목록에 없으면 끝에 둔다. */
export function localModelChoices(
  list: ModelList | null,
  current: string | null,
): { kind: "list"; models: string[] } | { kind: "text"; reason: string | null } {
  if (list == null) return { kind: "text", reason: null };
  if (list.kind === "failed") return { kind: "text", reason: modelListFailureText(list.reason) };
  const models = current != null && !list.models.includes(current) ? [...list.models, current] : list.models;
  return { kind: "list", models };
}

/** 첫 실행 안내의 키 확인 결과(onboarding.md 「정리 방식(LLM)」). 실패해도 키는 저장했다. */
export function keyCheckText(check: KeyCheck): { text: string; tone: Tone } {
  const text = t().onboarding.llm.check;
  switch (check.kind) {
    case "valid":
      return { text: text.valid, tone: "ok" };
    case "invalid_key":
      return { text: text.invalid_key, tone: "error" };
    case "model_not_found":
      return { text: text.model_not_found(check.model), tone: "error" };
    case "unreachable":
      return { text: text.unreachable, tone: "warn" };
    case "failed":
      return { text: text.failed(check.detail), tone: "warn" };
    case "not_configured":
      return { text: text.not_configured, tone: "warn" };
    case "settings_unreadable":
      return { text: text.settings_unreadable, tone: "warn" };
  }
}

// --- 프로필 (config.md 「설정 화면: 프로필」, D-49) -------------------------------------------------

/** 목록 위에 적는 한 줄(config.md: 순서는 앱 매칭에서 처음 맞는 것을 고르는 순서다). */
export function profileOrderText(): string {
  return t().profiles.list.orderText;
}

/** 화면에 보일 프로필 이름. 기본 이름 그대로면 화면 언어로, `name` 이 없으면 `id`(`i18n/profileName.ts`). */
export { profileName };


/** 프로필 정리 방식 다섯(D-49). 체인 셋의 말은 「정리 방식」 칸과 같다. */
export function profileLlmMethods(): { value: ProfileLlmMethod; label: string }[] {
  const text = t().profiles.cleanup;
  const methods = t().prefs.cleanup.methods;
  return [
    { value: "follow", label: text.follow },
    { value: "api_then_local", label: methods.api_then_local },
    { value: "local_only", label: methods.local_only },
    { value: "api_only", label: methods.api_only },
    { value: "off", label: text.off },
  ];
}

/** 저장된 체인이 넷과 다르면(`null`) 「사용자 지정」과 그 체인. */
export function profileLlmMethodLabel(method: ProfileLlmMethod | null, chain: string[] | null): string {
  if (method == null) return t().prefs.cleanup.custom(chainText(chain ?? []));
  return profileLlmMethods().find((m) => m.value === method)?.label ?? method;
}

/**
 * 프로필이 실제로 쓰는 방식(전송 안내·메모리 경고 판정용). 「따름」이면 설정 화면의 방식, 「정리 안 함」·「사용자 지정」이면
 * 판단하지 않는다(`null`) — D-48 칸과 같은 조건이다.
 */
export function profileEffectiveMethod(method: ProfileLlmMethod | null, global: LlmMethod | null): LlmMethod | null {
  switch (method) {
    case "follow":
      return global;
    case "api_then_local":
    case "local_only":
    case "api_only":
      return method;
    default:
      return null;
  }
}

/** 언어 칸: 「기본 따름」(키 지움)·한국어·영어·자동 감지(`null`). */
export function profileLanguages(): { value: ProfileLanguage; label: string }[] {
  const text = t().profiles.speech.languages;
  return (["follow", "ko", "en", "auto"] as const).map((value) => ({ value, label: text[value] }));
}

/** 저장된 언어 → 고르기 값. 가져온 다른 값(`ja` 등)은 `null` 이고 화면이 그 값을 그대로 보인다. */
export function profileLanguageChoice(language: ProfileView["language"]): ProfileLanguage | null {
  if (language.follows) return "follow";
  if (language.value == null) return "auto";
  if (language.value === "ko" || language.value === "en") return language.value;
  return null;
}

/** 저장된 번들 ID 의 보일 이름: 설치된 앱이면 그 이름, 아니면 ID 그대로(대소문자 무시로 비교한다). */
export function appLabel(bundleId: string, installed: InstalledAppView[]): string {
  return installed.find((a) => a.bundle_id.toLowerCase() === bundleId.toLowerCase())?.name ?? bundleId;
}

/** 목록에서 더할 수 있는 앱: 이미 고른 번들 ID 는 뺀다. */
export function appChoices(installed: InstalledAppView[], picked: string[]): InstalledAppView[] {
  const taken = new Set(picked.map((b) => b.toLowerCase()));
  return installed.filter((a) => !taken.has(a.bundle_id.toLowerCase()));
}

/** 7단계: `match.macos_bundle` 중 이 기기에 설치된 앱의 이름(onboarding.md 「프로필」). 없으면 그 문구. */
export function noMatchingAppText(): string {
  return t().profiles.noMatchingApp;
}

export function installedMatches(bundles: string[], installed: InstalledAppView[]): string[] {
  const names: string[] = [];
  for (const bundle of bundles) {
    const app = installed.find((a) => a.bundle_id.toLowerCase() === bundle.toLowerCase());
    if (app && !names.includes(app.name)) names.push(app.name);
  }
  return names;
}

export function matchedAppsText(bundles: string[], installed: InstalledAppView[]): string {
  const names = installedMatches(bundles, installed);
  return names.length ? names.join(", ") : noMatchingAppText();
}

/** 전용 단축키 문구. 없으면 「없음」. */
export function profileHotkeyText(profile: Pick<ProfileView, "hotkey">, mac: boolean): string {
  return profile.hotkey == null ? t().profiles.target.none : keyLabel(profile.hotkey, mac);
}

/** 이 기기 덮어쓰기 문구(`hotkeys.profiles.<id>`). `null` 값은 이 기기에서 끈 것이다. */
export function hotkeyOverrideText(override: HotkeyOverrideView, mac: boolean): string {
  return override.keys == null
    ? t().profiles.target.overrideOff
    : t().profiles.target.overrideKeys(keyLabel(override.keys, mac));
}

/** 지우기 확인 문구. 기본 프로필이면 D-49 의 문장을 더한다. */
export function deleteConfirmText(
  profile: Pick<ProfileView, "id" | "name" | "name_is_default" | "is_default" | "hotkey_override">,
): string {
  const text = t().profiles.head;
  const lines = [text.deleteQuestion(profileName(profile))];
  if (profile.is_default) lines.push(text.deleteDefault);
  if (profile.hotkey_override) lines.push(text.deleteOverride);
  return lines.join(" ");
}

/** STT 모델 칸의 고르기 값: 「기본 모델 따름」은 빈 값, 카탈로그 모델은 그 ID, 카탈로그가 아닌 제공자는 `custom`. */
export const PROFILE_MODEL_FOLLOW = "";
export const PROFILE_MODEL_CUSTOM = "__custom__";

export function profileModelValue(stt: ProfileView["stt"], catalog: CatalogChoice[]): string {
  if (stt.provider == null) return PROFILE_MODEL_FOLLOW;
  if (stt.custom || stt.model == null) return PROFILE_MODEL_CUSTOM;
  return catalog.find((c) => c.id.toLowerCase() === stt.model!.toLowerCase())?.id ?? PROFILE_MODEL_CUSTOM;
}

export function loadsAnotherModelText(): string {
  return t().profiles.speech.loadsAnother;
}

/** 받기 단추를 보일까: 카탈로그 모델이고 아직 받지 않았을 때만. */
export function profileModelNeedsDownload(stt: ProfileView["stt"]): boolean {
  return stt.model_ready === false;
}

// --- 음성 인식(STT) 방식 (D-55) ------------------------------------------------------------------

/** 화면의 방식 셋(config.md 「설정 화면: 음성 인식(STT) 방식」). */
export function speechModes(): { value: SpeechMode; label: string }[] {
  const text = t().prefs.speech.modes;
  return (["local", "remote_first", "remote_only"] as const).map((value) => ({ value, label: text[value] }));
}

/** 프로필 편집의 방식 칸: 「기본 방식 따름」(`null`, 키를 지운다)과 셋. */
export function profileSpeechModes(): { value: SpeechMode | null; label: string }[] {
  return [{ value: null, label: t().prefs.speech.followDefault }, ...speechModes()];
}

export function speechModeLabel(mode: SpeechMode): string {
  return speechModes().find((m) => m.value === mode)?.label ?? mode;
}

export const usesRemote = (mode: SpeechMode) => mode !== "local";

/** 방식이 원격을 쓰지 않으면 원격 칸은 흐리게 두고 값은 남긴다(D-48 과 같다). */
export function remoteFieldsDimmed(mode: SpeechMode): boolean {
  return !usesRemote(mode);
}

/** 클라우드 회사 이름(host `SttDestination::Cloud` 의 `vendor`). 상표라 두 언어가 같다. 모르는 값은 그대로 보인다. */
const VENDOR_NAMES: Record<string, string> = {
  deepgram: "Deepgram",
  elevenlabs: "ElevenLabs",
  openai: "OpenAI",
  groq: "Groq",
};

export function vendorName(vendor: string): string {
  return VENDOR_NAMES[vendor] ?? vendor;
}

/**
 * STT 전송 표시(config.md 「설정 화면: 음성 인식(STT) 방식」, D-73): host `SttDisclosure` 로 고른다. 없으면(방식이 원격을
 * 쓰지 않음) `null`. 루프백이면 「이 기기의 서버로 보내요」, 아니면 나가는 것(말한 오디오, 사전 용어·선택한 글의 용어·앞 문장
 * 중 나가는 것)과 보내는 곳(클라우드면 회사 이름·호스트·「클라우드」), 클라우드면 보존 한 문장을 더한다.
 */
export function sttDisclosureText(disclosure: SttDisclosureView | null): string | null {
  if (!disclosure) return null;
  const text = t().prefs.speech;
  const { destination } = disclosure;
  if (destination.kind === "this_device") return text.loopback;
  const items = [text.sentItems.audio];
  if (disclosure.vocabulary) items.push(text.sentItems.vocabulary);
  if (disclosure.selection_terms) items.push(text.sentItems.selectionTerms);
  if (disclosure.context) items.push(text.sentItems.context);
  const host = disclosure.host ?? text.remoteFallbackHost;
  const place = destination.kind === "cloud" ? text.cloudPlace(vendorName(destination.vendor), host) : host;
  const sent = text.sentTo(place, ...items);
  const kept = destination.kind === "cloud" ? retentionText(destination.vendor, disclosure.retention) : null;
  return kept ? `${sent} ${kept}` : sent;
}

function retentionText(vendor: string, retention: RetentionView): string | null {
  const text = t().prefs.speech;
  switch (retention) {
    case "not_stored":
      // Deepgram 은 학습 제외(`mip_opt_out`), ElevenLabs 는 무보존(`enable_logging=false`)이다(D-73).
      return vendor === "deepgram" ? text.retentionNoTraining : text.retentionNotStored;
    case "vendor_policy":
      return text.retentionKept(vendorName(vendor));
    case "unknown":
      return null;
  }
}

/** 원격 종류 칸(D-73)의 셋. */
export function remoteKindSplit(): { value: RemoteKind; label: string }[] {
  const kinds = t().prefs.speech.remoteKinds;
  return (["own_server", "deepgram", "elevenlabs"] as const).map((value) => ({ value, label: kinds[value] }));
}

/**
 * 종류 칸에 보일 종류: 방금 고른 것(「내 서버」가 아직 없어 쓰지 않은 것), 없으면 `stt.remote` 의 종류, 그것도 없으면 「내
 * 서버」(주소·모델을 함께 저장하는 칸).
 */
export function shownRemoteKind(remoteKind: RemoteKind | null, picked: RemoteKind | null): RemoteKind {
  return picked ?? remoteKind ?? "own_server";
}

/** 종류를 고르면 쓰는가. 「내 서버」 제공자가 없으면 쓰지 않고 주소·모델 칸을 보인다(그 칸이 만든다). */
export function remoteKindWrites(kind: RemoteKind, remotes: RemoteChoiceView[]): boolean {
  return kind !== "own_server" || remotes.some((r) => r.kind === "own_server");
}

/** 프로필 「원격 서버」 목록의 한 줄: 「<ID> (<종류>)」. */
export function profileRemoteOption(remote: RemoteChoiceView): string {
  return t().profiles.speech.remoteOption(remote.id, t().prefs.speech.remoteKinds[remote.kind]);
}

export function remoteFirstNoModelText(): string {
  return t().prefs.speech.remoteFirstNoModel;
}

export function remoteOnlyModelText(): string {
  return t().prefs.speech.remoteOnlyModel;
}

/** 「원격 먼저」인데 이 기기 모델(`stt.default`)을 받지 않았다: 안내와 받기 단추. 판정하지 못했으면(`null`) 보이지 않는다. */
export function remoteFirstWithoutModel(mode: SpeechMode, defaultModelReady: boolean | null): boolean {
  return mode === "remote_first" && defaultModelReady === false;
}

/** 기본 방식 칸 아래 자기 방식 프로필 한 줄. */
export function profileSpeechText(profile: ProfileSpeechView): string {
  return t().prefs.speech.profileLine(profileName(profile), speechModeLabel(profile.mode));
}

/** 연결 확인 결과 문구(config.md 「설정 화면: 음성 인식(STT) 방식」의 분류). */
export function remoteCheckText(
  check: RemoteCheck,
  target: { key: string | null; cloud: boolean } = { key: "remote-stt", cloud: false },
): { tone: Tone; text: string } {
  const text = t().prefs.speech;
  switch (check.kind) {
    case "connected":
      return { tone: "ok", text: text.connected((check.elapsed_ms / 1000).toFixed(1)) };
    case "auth_failed":
      return { tone: "error", text: text.authFailed(check.status) };
    case "not_found":
      return { tone: "error", text: text.notFound };
    case "server_error":
      return { tone: "error", text: text.serverError(check.status) };
    case "connect_failed":
      return { tone: "error", text: text.connectFailed };
    case "timed_out":
      return { tone: "error", text: text.timedOut };
    case "malformed_response":
      return { tone: "error", text: target.cloud ? text.malformedCloud : text.malformed };
    case "missing_key":
      return { tone: "error", text: text.missingKey(target.key) };
    case "invalid_address":
      return { tone: "error", text: text.invalidAddress };
    case "not_configured":
      return { tone: "warn", text: text.notConfigured };
    case "token_other_server":
      return { tone: "error", text: t().common.tokenOtherServer };
    case "secret_name_reserved":
      return { tone: "error", text: t().common.secretNameReserved };
    case "token_unreadable":
      return { tone: "error", text: t().common.tokenUnreadable };
  }
}

export function remoteFallbackModelText(): string {
  return t().profiles.speech.remoteFallback;
}

/**
 * 프로필 STT 모델 칸 아래 안내(D-55): 원격 먼저면 폴백 모델이라는 것, 원격만이면 쓰지 않는다는 것, 이 기기만이고 녹음할 때
 * 모델을 올리면 첫 조각이 늦다는 것.
 */
export function profileModelNote(stt: ProfileView["stt"]): string | null {
  switch (stt.effective_mode) {
    case "remote_first":
      return remoteFallbackModelText();
    case "remote_only":
      return remoteOnlyModelText();
    case "local":
      return stt.loads_another_model ? loadsAnotherModelText() : null;
  }
}

/** 원격만이면 프로필 STT 모델 칸을 흐리게 둔다(값은 남는다). */
export function profileModelDimmed(stt: ProfileView["stt"]): boolean {
  return stt.effective_mode === "remote_only";
}

/** 프로필 방식 칸의 고르기 값(`""` 은 「기본 방식 따름」). */
export function profileSpeechValue(stt: ProfileView["stt"]): string {
  return stt.mode ?? "";
}
