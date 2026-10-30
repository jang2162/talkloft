import type {
  ApiKeyView,
  CommandError,
  ContentDebugStatus,
  ExportPlan,
  FieldError,
  HotkeyField,
  HotkeyName,
  InputDevice,
  PartView,
  Saved,
} from "../bindings.ts";
import { commandErrorText, keyLabel, type Tone } from "../format.ts";

// 1단계 설정 화면(config.md 「1단계 설정 화면」)의 상태 → 문구와 단축키 기록. `screen.test.ts` 가 시험한다.

// --- 칸 문구 ---------------------------------------------------------------------------------

/** hotkeys-profiles.md 「전역 단축키 목록」의 설명을 줄인 이름. */
export const HOTKEY_TITLES: Record<HotkeyName, string> = {
  record: "녹음",
  cancel: "녹음·처리 취소",
  paste_last: "마지막 결과 다시 붙여넣기",
  retry_last: "마지막 발화 다시 처리",
  fix_last: "마지막 결과 고치기",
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
