import { commands, type PreviewDiagMoment } from "../bindings";

/**
 * 실제 앱 확인 3·4회차 진단: 패널 화면이 포커스를 갖는지, 키가 `window`·패널 루트까지 오는지를 앱 로그
 * (`preview page diag`)로 보낸다. 받아쓴 내용·키 글자는 싣지 않는다 — 키는 물리 키 이름(`event.code`)만, 편집 칸
 * 밖에서만 싣는다(규칙 3). 키 줄은 한 번 열 때 `KEY_LIMIT` 개까지만 보낸다. 원인이 정해지면 이 파일과
 * `preview_diag` 명령을 함께 걷어 낸다.
 */
const KEY_LIMIT = 10;

let windowKeydowns = 0;
let rootKeydowns = 0;
let handledKeydowns = 0;
let lastCode: string | null = null;

/**
 * 4회차(편집 칸 입력기) 수. 조합 이벤트·`beforeinput` 의 `inputType`·`keyCode 229` 로 입력기가 붙었는지, 수정 키와
 * `defaultPrevented` 로 전체 편집에서 글자가 사라지는 까닭을 가른다. 글자는 세지 않는다.
 */
const input = {
  editorKeydowns: 0,
  editorModifierKeydowns: 0,
  editorPreventedKeydowns: 0,
  composingKeydowns: 0,
  imeKeydowns: 0,
  compositionStarts: 0,
  compositionUpdates: 0,
  compositionEnds: 0,
  insertTextInputs: 0,
  compositionTextInputs: 0,
  otherInputs: 0,
  inputEvents: 0,
};

/** 패널을 새로 열 때 센 값을 비운다. */
export function resetDiag() {
  windowKeydowns = 0;
  rootKeydowns = 0;
  handledKeydowns = 0;
  lastCode = null;
  for (const name of Object.keys(input) as (keyof typeof input)[]) input[name] = 0;
}

/** 조합·입력 이벤트를 `window` 캡처 단계에서 센다. 패널이 열린 동안 달고, 돌려준 함수로 뗀다. */
export function watchInput(): () => void {
  const listeners: [string, (e: Event) => void][] = [
    ["compositionstart", () => (input.compositionStarts += 1)],
    ["compositionupdate", () => (input.compositionUpdates += 1)],
    ["compositionend", () => (input.compositionEnds += 1)],
    [
      "beforeinput",
      (e) => {
        const type = (e as InputEvent).inputType;
        if (type === "insertText") input.insertTextInputs += 1;
        else if (type === "insertCompositionText") input.compositionTextInputs += 1;
        else input.otherInputs += 1;
      },
    ],
    ["input", () => (input.inputEvents += 1)],
  ];
  for (const [name, listener] of listeners) window.addEventListener(name, listener, true);
  return () => {
    for (const [name, listener] of listeners) window.removeEventListener(name, listener, true);
  };
}

function isEditable(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable || target.tagName === "TEXTAREA" || target.tagName === "INPUT")
  );
}

/** `window` 의 `keydown`(캡처 단계)마다 부른다. 처리 여부는 [`markHandled`] 가 따로 센다. */
export function countKey(e: KeyboardEvent, root: HTMLElement | null) {
  windowKeydowns += 1;
  if (root && e.target instanceof Node && root.contains(e.target)) rootKeydowns += 1;
  const editable = isEditable(e.target);
  lastCode = editable ? null : e.code;
  if (e.isComposing) input.composingKeydowns += 1;
  if (e.keyCode === 229) input.imeKeydowns += 1;
  if (editable) {
    input.editorKeydowns += 1;
    if (e.metaKey || e.ctrlKey) input.editorModifierKeydowns += 1;
  }
  // 처리 여부(버블 단계의 패널 리스너)·`defaultPrevented` 가 정해진 뒤 보도록 이번 이벤트 처리가 끝난 다음에 본다.
  setTimeout(() => {
    if (editable && e.defaultPrevented) input.editorPreventedKeydowns += 1;
    if (windowKeydowns <= KEY_LIMIT) reportDiag("key", root);
  }, 0);
}

export function markHandled() {
  handledKeydowns += 1;
}

export function reportDiag(moment: PreviewDiagMoment, root: HTMLElement | null) {
  const active = document.activeElement;
  const role =
    active?.getAttribute("role") ??
    (active instanceof HTMLElement && active.className ? active.className.split(" ")[0] : null);
  void commands.previewDiag({
    moment,
    has_focus: document.hasFocus(),
    active_tag: active ? active.tagName.toLowerCase() : "none",
    active_role: role ?? null,
    active_in_root: Boolean(root && active && root.contains(active)),
    visibility: document.visibilityState,
    window_keydowns: windowKeydowns,
    root_keydowns: rootKeydowns,
    handled_keydowns: handledKeydowns,
    last_code: lastCode,
    editor_keydowns: input.editorKeydowns,
    editor_modifier_keydowns: input.editorModifierKeydowns,
    editor_prevented_keydowns: input.editorPreventedKeydowns,
    composing_keydowns: input.composingKeydowns,
    ime_keydowns: input.imeKeydowns,
    composition_starts: input.compositionStarts,
    composition_updates: input.compositionUpdates,
    composition_ends: input.compositionEnds,
    insert_text_inputs: input.insertTextInputs,
    composition_text_inputs: input.compositionTextInputs,
    other_inputs: input.otherInputs,
    input_events: input.inputEvents,
  }).catch(() => {});
}
