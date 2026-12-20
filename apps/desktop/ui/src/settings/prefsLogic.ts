import type { CatalogChoice, CommandError, HotkeyName, KeysChanged, MediaMode, PillState, Saved, SpeechMode } from "../bindings.ts";
import { bytes, type Tone } from "../format.ts";
import { t } from "../i18n/index.ts";
import type { NamedProfile } from "../i18n/profileName.ts";
import { languages, savedMessage } from "./screen.ts";

// 「기본 설정」 3탭(config.md 「1단계 설정 화면」, D-68 「기본 설정」)의 상태 → 칸 표시. `prefsLogic.test.ts` 가 시험한다.

/** 칸 아래에 고정하는 줄. 체크 표시(1.5초)로 끝나지 않고 사람이 읽어야 하는 것만(오류·경고). */
export type RowNote = { text: string; tone: Tone; details: string[] };

/**
 * 칸 하나의 저장 결과를 칸에 보일 것으로. 저장했으면 체크 표시(`saved`), 경고가 붙었으면 그것도 고정한다. 저장하지 않았으면
 * (거부·오류) 체크 없이 오류만 고정한다(config.md 「설정 창의 틀」 「저장은 한 가지다」).
 */
export function rowFeedback(
  result: Saved | { status: "error"; error: CommandError } | null,
  profiles: readonly NamedProfile[] = [],
): {
  saved: boolean;
  note: RowNote | null;
} {
  if (result == null) return { saved: false, note: null };
  const message = savedMessage(result, profiles);
  if (result.status === "saved") return { saved: true, note: message.tone === "ok" ? null : message };
  return { saved: false, note: message };
}

/** 글칸을 떠나거나 `Enter` 를 눌렀을 때 쓸 값. 비었거나 저장된 값과 같으면 `null`(쓰지 않는다 — 손대지 않고 떠나면 쓰지 않음). */
export function commitText(draft: string, stored: string | null): string | null {
  const value = draft.trim();
  if (!value || value === stored) return null;
  return value;
}

/**
 * 그 단축키 칸에 제거 단추를 두는가. 녹음 단축키에는 없다 — 받아쓰기를 못 하게 된다(필요하면 가져오기로 「없음」을 넣는다,
 * config.md 「1단계 설정 화면」).
 */
export function hotkeyRemovable(action: HotkeyName): boolean {
  return action !== "record";
}

/** 미리보기 패널 안에서만 듣는 단축키인가(D-92). 기본 설정에서 따로 묶는다. */
export function inPreviewPanel(action: HotkeyName): boolean {
  return action === "panel_edit_all" || action === "panel_edit_selection" || action === "panel_respeak";
}

/**
 * 녹음 방식 넷(D-16, hotkeys-profiles.md 「녹음 단축키 동작 방식」). 꼴은 config.md 「1단계 설정 화면」 녹음 방식 문단을 따른다.
 * hybrid 는 「누르고 있기」와 「켜고 끄기」를 함께 하는 방식이라 「둘 다」라 부른다(작성자 판단).
 */
export function recordModeSplit(): { value: string; label: string }[] {
  const text = t().prefs.modeSplit;
  return [
    { value: "hybrid", label: text.hybrid },
    { value: "push_to_talk", label: text.push_to_talk },
    { value: "toggle", label: text.toggle },
    { value: "double_tap", label: text.double_tap },
  ];
}

/** 「녹음 중 미디어」 세 방식(D-89). 기본인 「그대로 두기」가 첫 칸이다. */
export function mediaModeSplit(): { value: MediaMode; label: string }[] {
  const text = t().prefs.input.mediaModes;
  return [
    { value: "keep", label: text.keep },
    { value: "pause", label: text.pause },
    { value: "lower_volume", label: text.lower_volume },
  ];
}

/** 음성 인식 기본 방식 셋의 분할 버튼 이름. 긴 이름(`speechModes`)은 고른 방식의 설명으로 라벨 아래에 보인다. */
export function speechModeSplit(): { value: SpeechMode; label: string }[] {
  const text = t().prefs.speech.modeSplit;
  return [
    { value: "local", label: text.local },
    { value: "remote_first", label: text.remote_first },
    { value: "remote_only", label: text.remote_only },
  ];
}

/** 분할 버튼은 문자열 값만 다룬다. 「자동 감지」(`null`)를 이 값으로 오간다. */
export const LANGUAGE_AUTO = "auto";

/** 언어 분할 버튼: 한국어·영어·자동 감지. 가져온 다른 값(`ja` 등)은 그대로 보이고 끝에 남는다(config.md 「1단계 설정 화면」). */
export function languageSplit(value: string | null): { value: string; options: { value: string; label: string }[] } {
  const list = languages();
  const options = list.map((l) => ({ value: l.value ?? LANGUAGE_AUTO, label: l.label }));
  if (value != null && !list.some((l) => l.value === value)) options.push({ value, label: value });
  return { value: value ?? LANGUAGE_AUTO, options };
}

export function languageFromSplit(value: string): string | null {
  return value === LANGUAGE_AUTO ? null : value;
}

/**
 * 모델 카드의 한 줄: 크기 · 한 줄 설명. 설명은 카탈로그 `recommended` 로 고른다(기본 → 「가장 정확해요」, 저사양 → 「저사양
 * 기기용」, 없으면 두지 않음, D-68). 「실험」은 D-68 이 문구를 정하지 않아 두지 않는다(작성자 판단, 지금 카탈로그에 없다).
 */
export function modelCardLine(choice: CatalogChoice): string {
  const text = t().prefs.model;
  const line = choice.recommended === "default" ? text.mostAccurate : choice.recommended === "low_spec" ? text.lowSpec : null;
  return [bytes(choice.size_bytes), line].filter(Boolean).join(" · ");
}

/**
 * 모델 카드의 오른쪽 자리: 언어 칩과, 「쓰는 중」 또는 단추 하나. 「쓰기」(받아 둔 모델로 바꾸기)와 「받기」(그 모델로 바꾼 뒤
 * 받기, D-68)는 같은 자리다. 쓰는 중이어도 받지 않았으면 「받기」를 함께 낸다 — 받아야 받아쓴다. 받았는지 모르면(`null`) 받기를
 * 낸다: 받아 둔 파일이면 받기가 검증만 하고 끝난다. GGUF 파일을 고른 동안에는 카탈로그 모델이 「쓰는 중」이 아니다.
 */
export function modelCard(
  choice: CatalogChoice,
  fileChosen: boolean,
): { inUse: boolean; action: "use" | "download" | null; language: { label: string; tone: Tone } } {
  const inUse = choice.current && !fileChosen;
  const action = choice.downloaded !== true ? "download" : inUse ? null : "use";
  return {
    inUse,
    action,
    language: choice.korean_and_english
      ? { label: t().prefs.model.koreanAndEnglish, tone: "info" }
      : { label: t().prefs.model.englishOnly, tone: "warn" },
  };
}

/**
 * 키를 넣거나 지운 뒤 키를 다시 읽어 구성을 다시 만든 결과(`reload_keys`). 창 안에서 한 일이라 토스트로 알리지 않으므로 키 줄
 * 옆에 보인다: 깨끗하면 체크 표시만, 경고는 고정, 적용하지 못했으면(이전 구성을 계속 쓴다) 오류로 고정한다. 키는 어느 경우든
 * 보안 저장소에 들어갔다(명령이 실패하면 이 값이 오지 않는다).
 */
export function keysChangedNote(changed: KeysChanged): { saved: boolean; note: RowNote | null } {
  if (!changed.applied) {
    return {
      saved: true,
      note: { text: t().prefs.keysNotApplied, tone: "error", details: changed.messages },
    };
  }
  if (changed.messages.length) {
    return { saved: true, note: { text: t().prefs.keysWithWarnings, tone: "warn", details: changed.messages } };
  }
  return { saved: true, note: null };
}

/**
 * 「입력」 탭의 음량 막대가 마이크를 열어 둘 때. 탭이 보이고 설정 창에 포커스가 있고 받아쓰기 녹음 중이 아닐 때만이다(D-68) —
 * 설정 창을 띄워 둔 채 다른 앱에서 일하는 동안 마이크 표시가 켜져 있으면 안 된다.
 */
export function micPreviewWanted(state: { visible: boolean; focused: boolean; recording: boolean }): boolean {
  return state.visible && state.focused && !state.recording;
}

/** 받아쓰기가 마이크를 쥐고 있는가. 처리 중·알림은 마이크를 이미 닫았다. */
export function dictationRecording(state: PillState): boolean {
  return state.state === "recording";
}

/**
 * 음량 확인(`start_level_preview`·`stop_level_preview`) 여닫기. 원하는 상태가 바뀔 때만 명령을 부르고, 명령은 앞 것이 끝난 뒤
 * 차례로 부른다 — 열기가 끝나기 전에 닫기가 먼저 돌면 닫은 뒤 열려 마이크가 켜진 채 남는다. `dispose` 뒤에는 닫고 다시 열지
 * 않는다(화면을 떠난 뒤 늦게 온 포커스·녹음 끝 이벤트). 녹음이 시작되면 백엔드가 먼저 닫으므로(`SystemRecorder`) 그때의 닫기는
 * 아무 일도 하지 않는다. 줄(`queue`)은 같은 마이크를 여닫는 조정기끼리 함께 쓴다(`serialQueue`). `idle` 은 줄 선 명령이 모두
 * 끝나기를 기다린다(시험용).
 */
export function levelPreviewController(
  steps: { open: () => Promise<unknown>; close: () => Promise<unknown>; onBusy?: () => void },
  queue: SerialQueue = serialQueue(),
) {
  let open = false;
  let disposed = false;
  const enqueue = queue.add;
  // 열기가 `"busy"`(받아쓰기 녹음 중이라 백엔드가 거절)를 돌려주면 닫힌 것으로 되돌린다. 열어 달라고 한 것만 적어 두면
  // 녹음이 끝나도 「이미 열었다」로 보고 다시 열지 않는다. 녹음 중이라는 것은 `onBusy` 로 화면에 알린다 — 알약 상태는
  // 다음 바뀜부터 오므로, 녹음 중에 탭을 열면 화면이 그것을 모른다.
  const openStep = () =>
    steps.open().then((result) => {
      if (result !== "busy" || disposed) return;
      open = false;
      steps.onBusy?.();
    });
  return {
    update(wanted: boolean) {
      if (disposed || wanted === open) return;
      open = wanted;
      enqueue(wanted ? openStep : steps.close);
    },
    /** 고른 장치를 바꿨다. 음량 확인은 연 장치를 계속 쓰므로, 열려 있으면 닫고 새 장치로 다시 연다. */
    restart() {
      if (disposed || !open) return;
      enqueue(steps.close);
      enqueue(openStep);
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      if (open) {
        open = false;
        enqueue(steps.close);
      }
    },
    idle: queue.idle,
  };
}

/**
 * 명령을 차례로 부르는 줄. 음량 확인 조정기 여럿이 한 줄을 함께 쓴다 — 화면이 다시 그려지면(StrictMode, 탭을 떠났다 돌아옴) 앞
 * 조정기의 닫기와 새 조정기의 열기가 겹치는데, 줄이 따로면 닫기가 늦게 돌아 새 조정기가 연 마이크를 닫는다.
 */
export function serialQueue() {
  let tail: Promise<unknown> = Promise.resolve();
  return {
    add(step: () => Promise<unknown>) {
      tail = tail.then(step).catch(() => undefined);
    },
    idle: () => tail.then(() => undefined),
  };
}

export type SerialQueue = ReturnType<typeof serialQueue>;

/** 음량 확인(같은 마이크 하나) 여닫기의 줄. 기본 설정 「입력」 탭과 첫 실행 안내 3단계가 함께 쓴다. */
export const LEVEL_PREVIEW_QUEUE = serialQueue();
