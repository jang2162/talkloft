import { commands, type PreviewDiagMoment } from "../bindings";

/**
 * 실제 앱 확인 3회차 진단: 패널 화면이 포커스를 갖는지, 키가 `window`·패널 루트까지 오는지를 앱 로그
 * (`preview page diag`)로 보낸다. 받아쓴 내용·키 글자는 싣지 않는다 — 키는 물리 키 이름(`event.code`)만, 편집 칸
 * 밖에서만 싣는다(규칙 3). 키 줄은 한 번 열 때 `KEY_LIMIT` 개까지만 보낸다. 원인이 정해지면 이 파일과
 * `preview_diag` 명령을 함께 걷어 낸다.
 */
const KEY_LIMIT = 10;

let windowKeydowns = 0;
let rootKeydowns = 0;
let handledKeydowns = 0;
let lastCode: string | null = null;

/** 패널을 새로 열 때 센 값을 비운다. */
export function resetDiag() {
  windowKeydowns = 0;
  rootKeydowns = 0;
  handledKeydowns = 0;
  lastCode = null;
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
  lastCode = isEditable(e.target) ? null : e.code;
  if (windowKeydowns <= KEY_LIMIT) {
    // 처리 여부(버블 단계의 패널 리스너)가 세어진 뒤 보내도록 이번 이벤트 처리가 끝난 다음에 보낸다.
    setTimeout(() => reportDiag("key", root), 0);
  }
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
  }).catch(() => {});
}
