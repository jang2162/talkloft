import type {
  ApiKeyView,
  CommandError,
  ContentDebugStatus,
  CatalogChoice,
  ExportPlan,
  FieldError,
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
  RemoteSttView,
  Saved,
  SpeechMode,
} from "../bindings.ts";
import { commandErrorText, keyLabel, type Tone } from "../format.ts";

// 설정 화면(config.md 「1단계 설정 화면」·「설정 화면: 정리 방식(LLM)」)의 상태 → 문구. `screen.test.ts` 가 시험한다.

// --- 칸 문구 ---------------------------------------------------------------------------------

/** hotkeys-profiles.md 「전역 단축키 목록」의 설명을 줄인 이름. */
export const HOTKEY_TITLES: Record<HotkeyName, string> = {
  record: "녹음",
  cancel: "녹음·처리 취소",
  paste_last: "마지막 결과 다시 붙여넣기",
  retry_last: "마지막 발화 다시 처리",
  fix_last: "마지막 결과 고치기",
  edit_selection: "선택 텍스트 고치기",
};

export function hotkeyText(field: HotkeyField, mac: boolean): string {
  return field.keys == null ? "없음" : keyLabel(field.keys, mac);
}

export const MODES = ["hybrid", "push_to_talk", "toggle", "double_tap"] as const;

/** 화면에서 고르는 언어(config.md 「1단계 설정 화면」). `null` 은 자동 감지. */
export const LANGUAGES: { value: string | null; label: string }[] = [
  { value: "ko", label: "한국어" },
  { value: "en", label: "영어" },
  { value: null, label: "자동 감지" },
];

export function languageLabel(value: string | null): string {
  return LANGUAGES.find((l) => l.value === value)?.label ?? value ?? "자동 감지";
}

/** 입력 장치 고르기. `default` 는 시스템 기본 장치이고, 저장된 장치가 지금 없으면 끝에 「연결 안 됨」으로 둔다. */
export function deviceOptions(devices: InputDevice[], configured: string): { value: string; label: string }[] {
  const system = devices.find((d) => d.is_default);
  const options = [
    { value: "default", label: system ? `시스템 기본 장치 (${system.name})` : "시스템 기본 장치" },
    ...devices.map((d) => ({ value: d.name, label: d.name })),
  ];
  if (!options.some((o) => o.value === configured)) {
    options.push({ value: configured, label: `${configured} (연결 안 됨)` });
  }
  return options;
}

/** 칸 옆 오류 한 줄(설정 화면과 첫 실행 안내가 같이 쓴다). 칸 대부분은 기기 설정이라 다른 몫일 때만 몫 이름을 붙인다. */
export function fieldErrorText(error: FieldError): string {
  const where = [error.part === "config" ? "" : partLabel(error.part), error.path].filter(Boolean).join(" ");
  return where ? `${where}: ${error.message}` : error.message;
}

/** 칸 저장 결과. 저장하지 않았으면 오류 줄(키 경로와 이유)을 그 칸 옆에 보인다. */
export function savedMessage(result: Saved | { status: "error"; error: CommandError }): {
  text: string;
  tone: Tone;
  details: string[];
} {
  switch (result.status) {
    case "saved":
      return result.warnings.length
        ? { text: "저장했어요. 확인할 것이 있어요.", tone: "warn", details: result.warnings }
        : { text: "저장했어요.", tone: "ok", details: [] };
    case "rejected":
      return { text: "저장하지 않았어요.", tone: "error", details: result.errors.map(fieldErrorText) };
    case "error":
      return { text: `저장하지 못했어요: ${commandErrorText(result.error)}`, tone: "error", details: [] };
  }
}

// --- 미리보기·변경 기록 --------------------------------------------------------------------------

const PARTS: Record<string, string> = {
  config: "기기 설정",
  profiles: "프로필",
  dictionary: "사전",
  prompt_rules: "프롬프트 공통 지침",
  prompt_styles: "프롬프트 스타일",
  prompt_examples: "프롬프트 예시",
};

export function partLabel(name: string): string {
  return PARTS[name] ?? name;
}

const SOURCES: Record<string, string> = {
  import: "가져오기",
  agent_apply: "에이전트 제안 적용",
  undo: "되돌리기",
  playground: "플레이그라운드",
};

export function changeSourceLabel(source: string): string {
  return SOURCES[source] ?? source;
}

/** 몫 하나의 미리보기(config.md 「가져오기」 6, 「되돌리기」). 순서 바뀜은 수와 따로 보인다. */
export function previewSummary(part: PartView): {
  title: string;
  counts: string;
  lines: { label: string; items: string[] }[];
  empty: boolean;
} {
  const groups = [
    ["키", part.keys],
    ["프로필", part.profiles],
    ["용어", part.vocabulary],
    ["치환", part.replacements],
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
      ["더함", changes.added],
      ["바뀜", changes.changed],
      ["지움", changes.removed],
    ] as const) {
      if (items.length) lines.push({ label: `${label} ${verb}`, items: items.map((i) => i || "(본문 전체)") });
    }
    if (changes.reordered) lines.push({ label: `${label} 순서 바뀜`, items: [] });
  }
  const empty = added + changed + removed === 0 && !reordered;
  return {
    title: `${partLabel(part.part)} (${part.file})`,
    counts: empty
      ? "바뀌는 것 없음"
      : [`더함 ${added}`, `바뀜 ${changed}`, `지움 ${removed}`, ...(reordered ? ["순서 바뀜"] : [])].join(" · "),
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
  switch (key.state.kind) {
    case "present":
      return { label: env ? `환경 변수 ${key.name} 에서 읽어요` : "넣어 둠", tone: "ok", reason: null };
    case "missing":
      return { label: env ? `환경 변수 ${key.name} 가 없어요` : "아직 없음", tone: "warn", reason: null };
    case "unreadable":
      return { label: env ? `환경 변수 ${key.name} 를 읽지 못함` : "읽지 못함", tone: "error", reason: key.state.reason };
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
    input: `${title} 키`,
  };
}

/** 「문제 해결」의 내용 디버그(logging.md 「내용 디버그 모드」). 켜져 있어도 시간을 다시 고르면 지금부터 다시 센다. */
export function contentDebugView(status: ContentDebugStatus): {
  text: string;
  tone: Tone;
  canTurnOn: boolean;
  canTurnOff: boolean;
} {
  if (status.unavailable) {
    return { text: "로그를 걸지 못해 쓸 수 없어요.", tone: "warn", canTurnOn: false, canTurnOff: false };
  }
  if (status.active) {
    return {
      text: `켜져 있어요. ${status.until_local ?? ""}까지 받아쓴 내용을 별도 로그 파일에 남겨요.`,
      tone: "warn",
      canTurnOn: true,
      canTurnOff: true,
    };
  }
  return { text: "꺼져 있어요. 받아쓴 내용은 로그에 남지 않아요.", tone: "info", canTurnOn: true, canTurnOff: false };
}

// --- 정리 방식(LLM) (config.md 「설정 화면: 정리 방식(LLM)」, D-48) ----------------------------------------

/** 방식 네 가지. 순서는 설계 표 그대로다. */
export const LLM_METHODS: { value: LlmMethod; label: string }[] = [
  { value: "api_then_local", label: "API 먼저, 실패하면 로컬" },
  { value: "local_only", label: "로컬만" },
  { value: "api_only", label: "API만" },
  { value: "no_llm", label: "LLM 없이 (사전 치환까지)" },
];

/** 저장된 체인이 넷과 다르면(`null`) 「사용자 지정」과 그 체인. */
export function llmMethodLabel(method: LlmMethod | null, chain: string[]): string {
  if (method == null) return `사용자 지정 (${chainText(chain)})`;
  return LLM_METHODS.find((m) => m.value === method)?.label ?? method;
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

export const LOW_MEMORY_TEXT = "메모리가 권장 사양(24GB)보다 작아 다른 앱이 느려질 수 있어요.";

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
  return `받아쓴 텍스트가 ${llm.local_host ?? "자체 서버"}로 전송돼요. 목소리는 가지 않아요.`;
}

export const API_TRANSMISSION_TEXT = "받아쓴 텍스트가 Anthropic으로 전송돼요. 목소리는 가지 않아요.";

/** 방식이 API 를 쓰면 전송 안내(첫 실행 안내 1단계와 같은 표현). */
export function apiTransmissionNotice(method: LlmMethod | null): boolean {
  return usesApi(method);
}

/** 이 칸을 따르지 않는 프로필 한 줄. */
export function profileLlmText(profile: ProfileLlmView): string {
  if (!profile.cleanup) return `${profile.name}: 정리 안 함`;
  return `${profile.name}: ${chainText(profile.chain ?? [])}`;
}

export function modelListFailureText(reason: ModelListFailure): string {
  switch (reason) {
    case "invalid_url":
      return "주소가 http:// 나 https:// 로 시작하는 주소가 아니에요";
    case "timeout":
      return "2초 안에 응답하지 않았어요";
    case "connect":
      return "서버가 켜져 있지 않아요";
    case "status":
      return "서버가 모델 목록을 주지 않았어요";
    case "not_openai_compatible":
      return "OpenAI 호환 서버의 응답이 아니에요";
    case "request":
      return "요청이 실패했어요";
  }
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
export const LOCAL_SERVER_INSTALL: { server: LocalServerInstall; name: string }[] = [
  { server: "ollama", name: "Ollama 내려받기" },
  { server: "lm_studio", name: "LM Studio 내려받기" },
];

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
  switch (check.kind) {
    case "valid":
      return { text: "키를 저장했고, 정리 요청이 통과했어요.", tone: "ok" };
    case "invalid_key":
      return { text: "키를 저장했지만 Anthropic 이 이 키를 받지 않았어요. 키를 다시 확인해 주세요.", tone: "error" };
    case "model_not_found":
      return { text: `키를 저장했지만 모델 ${check.model} 을 찾지 못했어요. 설정 창에서 API 모델을 고쳐 주세요.`, tone: "error" };
    case "unreachable":
      return { text: "키를 저장했어요. 네트워크에 닿지 않아 확인하지는 못했어요.", tone: "warn" };
    case "failed":
      return { text: `키를 저장했어요. 확인 요청이 실패했어요(${check.detail}).`, tone: "warn" };
    case "not_configured":
      return { text: "키를 저장했어요. 설정에 anthropic-fast 제공자가 없어 확인하지 못했어요.", tone: "warn" };
    case "settings_unreadable":
      return { text: "키를 저장했어요. 설정을 읽지 못해 확인하지는 못했어요.", tone: "warn" };
  }
}

// --- 프로필 (config.md 「설정 화면: 프로필」, D-49) -------------------------------------------------

/** 목록 위에 적는 한 줄(config.md: 순서는 앱 매칭에서 처음 맞는 것을 고르는 순서다). */
export const PROFILE_ORDER_TEXT = "앱 매칭은 위에서부터 처음 맞는 프로필을 써요.";

/** 녹음 알약에 보일 이름. `name` 이 없으면 `id`. */
export function profileName(profile: Pick<ProfileView, "id" | "name">): string {
  return profile.name ?? profile.id;
}

/** 프로필 정리 방식 다섯(D-49). 체인 셋의 말은 「정리 방식」 칸과 같다. */
export const PROFILE_LLM_METHODS: { value: ProfileLlmMethod; label: string }[] = [
  { value: "follow", label: "설정 화면의 방식 따름" },
  { value: "api_then_local", label: "API 먼저, 실패하면 로컬" },
  { value: "local_only", label: "로컬만" },
  { value: "api_only", label: "API만" },
  { value: "off", label: "정리 안 함" },
];

/** 저장된 체인이 넷과 다르면(`null`) 「사용자 지정」과 그 체인. */
export function profileLlmMethodLabel(method: ProfileLlmMethod | null, chain: string[] | null): string {
  if (method == null) return `사용자 지정 (${chainText(chain ?? [])})`;
  return PROFILE_LLM_METHODS.find((m) => m.value === method)?.label ?? method;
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
export const PROFILE_LANGUAGES: { value: ProfileLanguage; label: string }[] = [
  { value: "follow", label: "기본 따름" },
  { value: "ko", label: "한국어" },
  { value: "en", label: "영어" },
  { value: "auto", label: "자동 감지" },
];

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
export const NO_MATCHING_APP_TEXT = "이 기기에 맞는 앱이 없어요";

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
  return names.length ? names.join(", ") : NO_MATCHING_APP_TEXT;
}

/** 전용 단축키 문구. 없으면 「없음」. */
export function profileHotkeyText(profile: Pick<ProfileView, "hotkey">, mac: boolean): string {
  return profile.hotkey == null ? "없음" : keyLabel(profile.hotkey, mac);
}

/** 이 기기 덮어쓰기 문구(`hotkeys.profiles.<id>`). `null` 값은 이 기기에서 끈 것이다. */
export function hotkeyOverrideText(override: HotkeyOverrideView, mac: boolean): string {
  return override.keys == null
    ? "이 기기에서는 전용 단축키를 꺼 두었어요"
    : `이 기기에서는 ${keyLabel(override.keys, mac)} 로 덮어써요`;
}

/** 지우기 확인 문구. 기본 프로필이면 D-49 의 문장을 더한다. */
export function deleteConfirmText(profile: Pick<ProfileView, "id" | "name" | "is_default" | "hotkey_override">): string {
  const lines = [`「${profileName(profile)}」 프로필을 지울까요?`];
  if (profile.is_default) lines.push("기본 프로필이 없어지면 맞는 프로필이 없는 앱은 기본 설정으로 받아써요.");
  if (profile.hotkey_override) lines.push("이 기기의 전용 단축키 덮어쓰기는 남아요(설정 검증이 경고해요).");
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

export const LOADS_ANOTHER_MODEL_TEXT = "녹음을 시작할 때 모델을 바꿔 올려 첫 조각이 늦어져요.";

/** 받기 단추를 보일까: 카탈로그 모델이고 아직 받지 않았을 때만. */
export function profileModelNeedsDownload(stt: ProfileView["stt"]): boolean {
  return stt.model_ready === false;
}

// --- 음성 인식(STT) 방식 (D-55) ------------------------------------------------------------------

/** 화면의 방식 셋(config.md 「설정 화면: 음성 인식(STT) 방식」). */
export const SPEECH_MODES: { value: SpeechMode; label: string }[] = [
  { value: "local", label: "이 기기만" },
  { value: "remote_first", label: "원격 먼저, 실패하면 이 기기" },
  { value: "remote_only", label: "원격만" },
];

/** 프로필 편집의 방식 칸: 「기본 방식 따름」(`null`, 키를 지운다)과 셋. */
export const PROFILE_SPEECH_MODES: { value: SpeechMode | null; label: string }[] = [
  { value: null, label: "기본 방식 따름" },
  ...SPEECH_MODES,
];

export function speechModeLabel(mode: SpeechMode): string {
  return SPEECH_MODES.find((m) => m.value === mode)?.label ?? mode;
}

export const usesRemote = (mode: SpeechMode) => mode !== "local";

/** 방식이 원격을 쓰지 않으면 원격 칸은 흐리게 두고 값은 남긴다(D-48 과 같다). */
export function remoteFieldsDimmed(mode: SpeechMode): boolean {
  return !usesRemote(mode);
}

/**
 * 전송 표시: 방식이 원격을 쓰고 원격 서버가 있으면, 루프백이 아닐 때 「말한 오디오와 사전 용어·앞 문장이 <호스트>로
 * 전송돼요」(용어를 싣지 않는 제공자면 사전 용어를 뺀다. `vocabulary` 생략·`false`), 루프백이면 「이 기기의 서버로 보내요」.
 */
export function speechTransmissionText(
  mode: SpeechMode,
  remote: Pick<RemoteSttView, "loopback" | "host" | "vocabulary"> | null,
): string | null {
  if (!usesRemote(mode) || !remote) return null;
  if (remote.loopback) return "이 기기의 서버로 보내요. 오디오가 기기 밖으로 나가지 않아요.";
  const what = remote.vocabulary ? "말한 오디오와 사전 용어·앞 문장" : "말한 오디오와 앞 문장";
  return `${what}이 ${remote.host ?? "원격 서버"}로 전송돼요.`;
}

export const REMOTE_FIRST_NO_MODEL_TEXT = "이 기기 모델을 받지 않아 원격이 실패하면 받아쓰지 못해요.";
export const REMOTE_ONLY_MODEL_TEXT = "원격만 쓰는 동안은 이 모델을 쓰지 않아요.";

/** 「원격 먼저」인데 이 기기 모델(`stt.default`)을 받지 않았다: 안내와 받기 단추. 판정하지 못했으면(`null`) 보이지 않는다. */
export function remoteFirstWithoutModel(mode: SpeechMode, defaultModelReady: boolean | null): boolean {
  return mode === "remote_first" && defaultModelReady === false;
}

/** 기본 방식 칸 아래 자기 방식 프로필 한 줄. */
export function profileSpeechText(profile: ProfileSpeechView): string {
  return `${profile.name}: ${speechModeLabel(profile.mode)}`;
}

/** 연결 확인 결과 문구(config.md 「설정 화면: 음성 인식(STT) 방식」의 분류). */
export function remoteCheckText(check: RemoteCheck): { tone: Tone; text: string } {
  switch (check.kind) {
    case "connected":
      return { tone: "ok", text: `연결됐어요 (${(check.elapsed_ms / 1000).toFixed(1)}초)` };
    case "auth_failed":
      return { tone: "error", text: `인증에 실패했어요 (${check.status}). 키 사용과 API 키를 확인해 주세요.` };
    case "not_found":
      return { tone: "error", text: "경로가 없어요 (404). 주소에 /v1 까지 적었는지 확인해 주세요." };
    case "server_error":
      return { tone: "error", text: `서버 오류예요 (${check.status}).` };
    case "connect_failed":
      return { tone: "error", text: "연결하지 못했어요. 주소와 서버가 켜져 있는지 확인해 주세요." };
    case "timed_out":
      return { tone: "error", text: "시간 안에 답이 없어요 (20초)." };
    case "malformed_response":
      return { tone: "error", text: "응답 모양이 달라요. OpenAI 전사 API 형식의 서버인지 확인해 주세요." };
    case "missing_key":
      return { tone: "error", text: "키가 없어요. 「API 키」에서 remote-stt 키를 넣어 주세요." };
    case "invalid_address":
      return { tone: "error", text: "주소가 http:// 나 https:// 로 시작하는 주소가 아니에요." };
    case "not_configured":
      return { tone: "warn", text: "원격 서버 주소와 모델을 먼저 저장해 주세요." };
  }
}

export const REMOTE_FALLBACK_MODEL_TEXT = "원격이 실패하면 이 모델로 받아써요.";

/**
 * 프로필 STT 모델 칸 아래 안내(D-55): 원격 먼저면 폴백 모델이라는 것, 원격만이면 쓰지 않는다는 것, 이 기기만이고 녹음할 때
 * 모델을 올리면 첫 조각이 늦다는 것.
 */
export function profileModelNote(stt: ProfileView["stt"]): string | null {
  switch (stt.effective_mode) {
    case "remote_first":
      return REMOTE_FALLBACK_MODEL_TEXT;
    case "remote_only":
      return REMOTE_ONLY_MODEL_TEXT;
    case "local":
      return stt.loads_another_model ? LOADS_ANOTHER_MODEL_TEXT : null;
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
