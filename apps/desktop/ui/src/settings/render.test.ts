// 화면 컴포넌트를 두 언어로 그려 본다(D-70). 실제 앱 대신 `react-dom/server` 로 HTML 을 만들어 글자를 본다 — 효과(`useEffect`)는
// 돌지 않으므로 처음 그림만 확인한다. `.tsx` 는 `../test/tsx-hooks.mjs` 가 바꿔 읽는다.
import assert from "node:assert/strict";
import { register } from "node:module";
import { test } from "node:test";

register("../test/tsx-hooks.mjs", import.meta.url);

const { createElement } = await import("react");
const { renderToStaticMarkup } = await import("react-dom/server");
const { setLang, t } = await import("../i18n/index.ts");
const { Sidebar } = await import("./Settings.tsx");
const { UiLanguageGroup } = await import("./Home.tsx");
const { CleanupTab } = await import("./Cleanup.tsx");
const { HotkeyGroups, HotkeyRow, MediaGroup } = await import("./Preferences.tsx");
const { KeycapRow } = await import("./HotkeyRecorder.tsx");
const { Ask } = await import("./uikit.tsx");
const { uiLabels } = await import("../i18n/uiLabels.ts");
const { reloadToast } = await import("./frame.ts");
const { Disclosure, GatewayButton, Integrated, RelayScreen } = await import("./Relay.tsx");
const { DisconnectBlocked, DisconnectConfirm, RelayOfferChoice, SharedRelayNote, SyncScreen } = await import("./Sync.tsx");
const { KeyRow } = await import("./ApiKeys.tsx");
const { commandGate } = await import("./logic.ts");
const { PipelineModeRow } = await import("./Profiles.tsx");
const { SavedBreakdown } = await import("./Stats.tsx");

/** 언어를 바꿔 그리고, 끝나면 원문(한국어)으로 되돌린다. */
function render(lang: "ko" | "en", element: unknown): string {
  setLang(lang);
  try {
    return renderToStaticMarkup(element as Parameters<typeof renderToStaticMarkup>[0]);
  } finally {
    setLang("ko");
  }
}

/** 고르는 칸(`role="radio"`)에서 고른 것의 이름. 하나가 아니면 실패한다. */
function picked(html: string): string {
  const names = [...html.matchAll(/role="radio" aria-checked="true"[^>]*><span[^>]*>([^<]*)</g)].map((m) => m[1]);
  assert.equal(names.length, 1, html);
  return names[0];
}

const notReady = { ready: false, todos: [{ item: { kind: "accessibility_missing" }, step: "permissions" }] };

test("내비: 한국어와 영어로 묶음 이름·준비 상태·녹음 단축키를 그린다", () => {
  const sidebar = createElement(Sidebar, { section: "settings", readiness: notReady, attention: 3, recordKeys: "right_option" });
  const ko = render("ko", sidebar);
  for (const text of ["기본 설정", "가져오기·내보내기", "할 일 1개", "녹음", "오른쪽", "주의 필요 3개"]) assert.ok(ko.includes(text), text);
  const en = render("en", sidebar);
  for (const text of ["General", "Import &amp; Export", "1 thing to do", "Record", "Right", "Needs attention: 3"]) {
    assert.ok(en.includes(text), text);
  }
  assert.doesNotMatch(en, /\p{Script=Hangul}/u);
});

test("내비 머리의 로고는 장식이다: 옆 글자가 앱 이름이라 두 번 읽지 않는다", () => {
  const html = render("ko", createElement(Sidebar, { section: "home", readiness: null, attention: null, recordKeys: null }));
  assert.match(html, /<span class="brand"><img class="brand-mark" src="\/favicon\.svg" alt=""\/>talkloft<\/span>/);
});

test("홈의 화면 언어 칸: 시스템·한국어·English, 언어 이름은 그 언어로 쓴다", () => {
  const group = createElement(UiLanguageGroup, { view: { ui_language: { value: "en", origin: "stored" } }, save: async () => null });
  const ko = render("ko", group);
  for (const text of ["화면 언어", "시스템 언어", "한국어", "English"]) assert.ok(ko.includes(text), text);
  const en = render("en", group);
  for (const text of ["App language", "System", "한국어", "English"]) assert.ok(en.includes(text), text);
  assert.equal(picked(en), "English", "고른 값");
});

test("녹음 중 미디어: 세 방식 가운데 저장된 값이 골라져 있고, 볼륨 낮추기는 통화 소리도 작아진다고 알린다", () => {
  const results = { saved: () => false, note: () => null, set: () => {} };
  const row = (value: string, origin: string) =>
    createElement(MediaGroup, { media: { value, origin }, store: async () => null, results } as never);
  const ko = render("ko", row("lower_volume", "stored"));
  for (const text of ["녹음 중 미디어", "그대로 두기", "일시 정지", "통화 소리도 작아집니다"]) assert.ok(ko.includes(text), text);
  assert.equal(picked(ko), "볼륨 낮추기");
  const en = render("en", row("pause", "stored"));
  assert.equal(picked(en), "Pause");
  assert.ok(en.includes("Anything already paused stays paused"));
  assert.doesNotMatch(en, /\p{Script=Hangul}/u);
  // 되돌리기 아이콘은 저장한 값이 있을 때만 있다.
  const buttons = (html: string) => html.split("<button").length - 1;
  assert.equal(buttons(render("ko", row("keep", "default"))), 3);
  assert.equal(buttons(ko), 4);
});

const hotkeyRow = (field: Record<string, unknown>, note: (...args: unknown[]) => unknown = () => null) =>
  createElement(HotkeyRow, {
    field: { origin: "default", yields_to: null, ...field },
    profiles: [{ id: "work", name: "업무", name_is_default: false }],
    store: async () => null,
    results: { saved: () => null, note, set: () => {} },
  } as never);

test("단축키 줄: 키가 있으면 제거 단추가 있고, 녹음 단축키와 키가 없는 줄에는 없다", () => {
  const ko = render("ko", hotkeyRow({ action: "finish_recording", keys: "enter" }));
  assert.match(ko, /<button[^>]* aria-label="녹음 완료 단축키 제거"/);
  const en = render("en", hotkeyRow({ action: "preview_once", keys: "tab" }));
  assert.ok(en.includes('aria-label="Remove the shortcut for Preview this one"'), en);
  assert.doesNotMatch(en, /\p{Script=Hangul}/u);
  assert.ok(!render("ko", hotkeyRow({ action: "record", keys: "right_option" })).includes("제거"));
  const removed = render("ko", hotkeyRow({ action: "finish_recording", keys: null, origin: "stored" }));
  assert.ok(!removed.includes("제거"));
  assert.ok(removed.includes(">없음</button>"), removed);
  assert.ok(removed.includes("녹음 완료 기본값으로 되돌리기"));
});

test("단축키 줄: 다른 단축키에 진 줄은 키를 보이고 까닭을 적는다", () => {
  const by = (yields_to: unknown) => hotkeyRow({ action: "preview_once", keys: "tab", yields_to });
  const ko = render("ko", by({ kind: "hotkey", name: "cancel" }));
  assert.ok(ko.includes("<kbd>Tab</kbd>"));
  assert.ok(ko.includes("녹음·처리 취소와 같은 키라서 지금은 작동하지 않습니다"));
  assert.ok(render("ko", by({ kind: "profile", id: "work" })).includes("업무 프로필과 같은 키라서"));
  assert.ok(!render("ko", by(null)).includes("지금은 작동하지 않습니다"));
});

test("단축키 탭: 미리보기 패널의 셋은 따로 묶고, 바꾸기·제거·겹침이 다른 줄과 같다", () => {
  const field = (action: string, keys: string | null, over = {}) => ({ action, keys, origin: "default", yields_to: null, ...over });
  const view = {
    hotkeys: [
      field("record", "right_option"),
      field("edit_selection", null),
      field("panel_edit_all", "cmd+k", { yields_to: { kind: "hotkey", name: "paste_last" } }),
      field("panel_edit_selection", "cmd+j"),
      field("panel_respeak", null, { origin: "stored" }),
    ],
    profiles: { profiles: [] },
    record_mode: { value: "hybrid", origin: "default" },
  };
  const results = { saved: () => null, note: () => null, set: () => {} };
  const groups = createElement(HotkeyGroups, { view, results, store: async () => null } as never);
  const [common, panel] = render("ko", groups).split(/<h2[^>]*>미리보기 패널/);
  assert.ok(common.includes("선택 텍스트 수정") && !common.includes("전체 내용 수정"));
  for (const text of ["전체 내용 수정", "선택영역 수정", "다시 녹음", "미리보기 패널에서만"]) assert.ok(panel.includes(text), text);
  assert.ok(panel.includes("마지막 결과 다시 붙여넣기와 같은 키라서 지금은 작동하지 않습니다"));
  assert.ok(panel.includes('aria-label="선택영역 수정 단축키 제거"') && !panel.includes('aria-label="다시 녹음 단축키 제거"'));
  assert.ok(panel.includes("다시 녹음 기본값으로 되돌리기"));
  assert.doesNotMatch(render("en", groups), /\p{Script=Hangul}/u);
});

test("단축키 줄: 저장 거절의 까닭이 프로필이면 이름을 찾도록 목록을 넘긴다", () => {
  const asked: unknown[][] = [];
  render("ko", hotkeyRow({ action: "preview_once", keys: "tab" }, (...args) => (asked.push(args), null)));
  assert.deepEqual(asked, [["preview_once", [{ id: "work", name: "업무", name_is_default: false }]]]);
});

test("첫 실행 안내처럼 제거를 주지 않은 키캡에는 제거 단추가 없다", () => {
  const row = { label: "단축키", shown: "F5", spoken: "F5", empty: null, note: null, onKeys: async () => {} };
  assert.ok(!render("ko", createElement(KeycapRow, row as never)).includes("icon-button"));
  const removable = { ...row, removeLabel: "업무 전용 단축키 제거", onRemove: async () => {} };
  assert.ok(render("ko", createElement(KeycapRow, removable as never)).includes('aria-label="업무 전용 단축키 제거"'));
});

test("기록 중 문구에 Delete 안내가 없다", () => {
  for (const lang of ["ko", "en"] as const) {
    setLang(lang);
    const texts = Object.values(t().common.hotkey).filter((v) => typeof v === "string");
    setLang("ko");
    assert.ok(texts.every((text) => !text.includes("Delete")), lang);
  }
});

const cleanupLlm = {
  method: "api_then_local",
  chain: ["anthropic-fast", "local"],
  profiles: [{ id: "messenger", name: "메신저", cleanup: false, chain: null }],
  api_model: "claude-haiku-5-5",
  api_key: null,
  api_key_env: false,
  local_base_url: null,
  local_loopback: true,
  local_host: null,
  local_model: null,
};
const cleanupTab = (over: Record<string, unknown>) =>
  createElement(CleanupTab, { llm: { ...cleanupLlm, ...over }, store: async () => null, results: { saved: () => null, note: () => null } });

test("기본 설정 「정리」 탭을 두 언어로 그린다", () => {
  const tab = cleanupTab({});
  const ko = render("ko", tab);
  for (const text of ["정리 방식", "API 우선, 실패하면 로컬", "받아쓴 텍스트가 Anthropic으로 전송됩니다.", "메신저: 정리 안 함"]) {
    assert.ok(ko.includes(text), text);
  }
  const en = render("en", tab);
  for (const text of ["Cleanup method", "API first, local on failure", "sent to Anthropic", "메신저: no cleanup"]) {
    assert.ok(en.includes(text), text);
  }
  // 사용자가 쓴 값(프로필 이름)만 한글로 남는다.
  assert.doesNotMatch(en.replaceAll("메신저", ""), /\p{Script=Hangul}/u);
});

test("기본 설정 「정리」: 「LLM 없이」를 고르면 사전 치환만 한다는 힌트가 나온다", () => {
  const ko = render("ko", cleanupTab({ method: "no_llm" }));
  assert.ok(ko.includes("사전 치환만 적용합니다."), ko);
  const en = render("en", cleanupTab({ method: "no_llm" }));
  assert.ok(en.includes("Only dictionary replacements are applied."), en);
  assert.ok(!render("ko", cleanupTab({})).includes("사전 치환만 적용합니다."), "다른 방식에는 없다");
  assert.ok(!render("en", cleanupTab({})).includes("Only dictionary replacements are applied."), "다른 방식에는 없다");
});

test("창 밖 변경 토스트를 두 언어로", () => {
  const toast = (lang: "ko" | "en") => {
    setLang(lang);
    const value = reloadToast({ applied: true, messages: [], source: "outside" });
    setLang("ko");
    return value?.text ?? "";
  };
  assert.ok(toast("ko").includes("변경된 설정을 적용했습니다."));
  assert.ok(toast("en").includes("Applied the changed settings."));
  // 닫기 버튼의 이름은 부품의 글이다. 영어를 빠뜨리면 한국어로 나온다.
  assert.equal(uiLabels("en")?.close, "Close");
});

// D-74 작업 E: 데스크톱 받아쓰기가 통합 처리를 쓴다(음성 트랙 작업, 2026-12-01). 「아직 단계별」 경고는 걷었고 전송 표시는
// 현재형이다 — 그려서 경고가 다시 생기지 않는지와 무엇이 릴레이로 가는지를 본다.
const relayView = {
  relay: { id: "home", base_url: "https://relay.home.ts.net", host: "relay.home.ts.net", in_use: true },
  integrated: true,
  integrated_profiles: [],
  disclosure: {
    relay: "home",
    relay_host: "relay.home.ts.net",
    audio: true,
    dictionary: true,
    style_and_instructions: true,
    selected_text: false,
    upstreams: null,
    cloud_vendors: [],
  },
  gateway_users: [],
  sync_connected: false,
};
const noop = () => undefined;

test("릴레이 화면: 경고 없이 통합 처리 카드와 현재형 전송 표시를 두 언어로", () => {
  const parts = createElement("div", null, [
    createElement(Integrated, { key: "i", view: relayView, onView: noop }),
    createElement(Disclosure, { key: "d", view: relayView, check: null }),
  ]);
  const ko = render("ko", parts);
  assert.ok(ko.includes("선택 텍스트 수정은 항상 이 기기에서 단계별로 처리합니다."));
  assert.ok(ko.includes(">음성, 사전과 말투·지시문이 릴레이(relay.home.ts.net)로 전송됩니다.</p>"), ko);
  assert.doesNotMatch(ko, /아직 단계별|통합 처리를 쓰는|통합 처리를 쓰면/u);
  const en = render("en", parts);
  assert.ok(en.includes(">Your spoken audio, the dictionary and style and instructions are sent to the relay (relay.home.ts.net).</p>"), en);
  assert.doesNotMatch(en, /still processes step by step|nothing goes to the relay|With integrated processing,|devices that use/u);
  assert.doesNotMatch(en, /\p{Script=Hangul}/u);
});

test("프로필 「처리 방식」 칸: 경고 없이 이 기기의 릴레이가 처리한다는 힌트", () => {
  const row = createElement(PipelineModeRow, {
    profile: { id: "chat", pipeline: "integrated", pipeline_steps_here: false },
    save: async () => null,
    results: { saved: () => null, note: () => null },
  });
  const ko = render("ko", row);
  assert.ok(ko.includes("통합 처리는 연결한 릴레이가 음성 인식부터 정리까지 한 번에 처리합니다."));
  assert.doesNotMatch(ko, /아직 단계별|Android/u);
  assert.doesNotMatch(render("en", row), /still processes step by step|Android/u);
});

test("릴레이 주소 쓰기: 처음 그림은 단추이고 덮을 주소가 있어도 누르기 전에는 묻지 않는다", () => {
  const button = createElement(GatewayButton, {
    label: "릴레이 주소 사용",
    current: "http://100.64.0.9:8080/v1",
    gateway: "https://relay.home.ts.net/v1",
    write: noop,
  });
  const ko = render("ko", button);
  assert.ok(ko.includes("릴레이 주소 사용"));
  assert.ok(!ko.includes("앞 주소는 되돌릴 수 없어요"));
});

test("절약한 시간 설명: 받은 기록이 있으면 뺀 수를 한 줄로, 없으면 숨긴다(D-82)", () => {
  const saved = {
    saved_ms: 60_000,
    typing_ms: 120_000,
    spoken_ms: 50_000,
    wait_ms: 10_000,
    preview_ms: 0,
    typing_cpm: 300,
    formula: "f",
    unmeasured: 2,
  };
  assert.ok(render("ko", createElement(SavedBreakdown, { saved })).includes("다른 기기에서 받은 기록 2건 제외"));
  assert.ok(render("en", createElement(SavedBreakdown, { saved })).includes("2 dictations received from other devices aren&#x27;t counted here"));
  const none = render("ko", createElement(SavedBreakdown, { saved: { ...saved, unmeasured: 0 } }));
  assert.ok(none.includes("절약한 시간 = f"), "식은 그대로");
  assert.doesNotMatch(none, /다른 기기/);
});

// 결함 7(UI 비교 조사 「먼저 고칠 결함」): 결과를 낸 카드가 화면에서 사라지는 결과 문구는 화면 몸(`SyncScreen`·`RelayScreen`)의
// `notice` 에 있어야 다음 화면에도 남는다. 이 시험은 그 자리에 그려지는지를 본다(상태 변화 자체는 `react-dom/server` 로 돌릴 수
// 없다 — 위 머리 주석).
const syncView = {
  connection: { server_url: "https://sync.example.ts.net", device_id: "01J" },
  last_synced_at: null,
  pending: 0,
  scopes: [{ scope: "profiles", enabled: true, held: null }],
  last_error: null,
  overwritten: [],
  running: false,
  needs_attention: false,
  key_version: 1,
  needs_key: false,
  rotating: false,
};
const syncScreen = (over: Record<string, unknown>) =>
  createElement(SyncScreen, {
    view: syncView,
    flow: null,
    origin: "invite",
    notice: null,
    relayNotice: null,
    onView: noop,
    onFlow: noop,
    onNotice: noop,
    onRelayNotice: noop,
    ...over,
  });

test("동기화: ③을 건너뛰고 ④로 가도 D-71 경고가 화면에 남는다", () => {
  const skipped = (lang: "ko" | "en") => {
    setLang(lang);
    const text = t().sync.steps.recoverySkipped;
    setLang("ko");
    return render(lang, syncScreen({ flow: "first", notice: { tone: "warn", text } }));
  };
  const ko = skipped("ko");
  assert.ok(ko.includes("복구 암호문구를 설정하지 않았습니다. 모든 기기를 잃으면 서버의 데이터를 열 수 없습니다."), ko);
  assert.ok(!ko.includes("암호문구 설정"), "③ 카드는 이미 없다");
  assert.ok(skipped("en").includes("Skipped. If you lose every device, the data on the server cannot be opened."));
});

test("동기화: 「복구 암호문구 없이 바꾸기」의 경고가 체크 전에도 보이고 체크 칸의 설명으로 이어진다(D-79)", () => {
  const cases = [
    ["ko", "서버의 이전 복구본이 삭제됩니다. 모든 기기를 잃으면 서버의 데이터를 열 수 없습니다."],
    ["en", "The old recovery copy on the server is removed. If you lose every device, the data on the server cannot be opened."],
  ] as const;
  for (const [lang, warning] of cases) {
    const html = render(lang, syncScreen({}));
    // 스위치도 `type="checkbox"` 라 `role="switch"` 인 것은 뺀다.
    const box = [...html.matchAll(/<input[^>]*type="checkbox"[^>]*>/g)].map((m) => m[0]).filter((tag) => !tag.includes('role="switch"'));
    assert.equal(box.length, 1, `${lang}: 체크 칸은 하나다`);
    const ids = box[0].match(/aria-describedby="([^"]+)"/)?.[1].split(" ");
    assert.ok(ids, `${lang}: 체크 칸에 aria-describedby 가 있다`);
    assert.ok(ids.some((id) => html.includes(`id="${id}">${warning}</p>`)), `${lang}: 그 id 의 힌트가 경고다`);
  }
});

test("동기화: 복구 초대의 암호문구 오류가 「동기화 키 되찾기」 화면에 남는다", () => {
  const html = render(
    "ko",
    syncScreen({ view: { ...syncView, key_version: null, needs_key: true }, notice: { tone: "error", text: "복구 암호문구가 맞지 않아요" } }),
  );
  assert.ok(html.includes("동기화 키 복구"));
  assert.match(html, /role="alert"(?:(?!role=)[\s\S])*복구 암호문구가 맞지 않아요</);
});

test("동기화: 연결을 끊은 뒤 「서버에 연결」 화면에 결과가 남는다", () => {
  const html = render(
    "ko",
    syncScreen({ view: { ...syncView, connection: null }, notice: { tone: "ok", text: "연결을 해제했습니다." } }),
  );
  assert.ok(html.includes("서버에 연결"));
  assert.ok(html.includes("연결을 해제했습니다."));
});

test("릴레이: 처음 연결한 뒤 연결 뒤 화면에 결과가 남는다", () => {
  const html = render(
    "ko",
    createElement(RelayScreen, {
      view: relayView,
      check: null,
      shared: [],
      notice: { tone: "ok", text: "연결했습니다. ‘연결 확인’으로 응답을 확인하세요." },
      onView: noop,
      onCheck: noop,
      onNotice: noop,
    }),
  );
  assert.ok(html.includes("연결 확인"));
  assert.ok(html.includes("연결했습니다. ‘연결 확인’으로 응답을 확인하세요."));
});

// 결함 14: 되돌릴 수 없는 동작의 확인 창(`Ask`). 창은 서버에서 그려지지 않아 넘기는 값을 본다.
test("확인 창: 묻는 말은 제목, 나머지는 설명이고 빨간 버튼과 「취소」가 있다", () => {
  const ask = (message: string) => Ask({ isOpen: true, message, confirm: "연결 해제", onConfirm: noop, onClose: noop }).props as Record<string, unknown>;
  const ko = ask("릴레이 연결을 해제할까요? 다시 연결해야 합니다.");
  assert.equal(ko.title, "릴레이 연결을 해제할까요?");
  assert.equal(ko.description, "다시 연결해야 합니다.");
  assert.equal(ko.tone, "danger");
  assert.equal(ko.confirmLabel, "연결 해제");
  assert.equal(ko.cancelLabel, "취소");
  assert.equal(ask("해제할까요?").description, undefined);
  setLang("en");
  assert.equal(ask("Disconnect?").cancelLabel, "Cancel");
  setLang("ko");
});

// 위 시험은 `notice` 를 그리는 자리만 본다. 아래는 각 흐름이 `notice` 를 올리는 연결을 본다. `SyncScreen`·`RelayScreen` 은 훅이
// 없어 함수로 부르면 요소 트리가 나온다 — 자식 카드는 펼치지 않으므로 그 요소의 콜백을 직접 불러 `onNotice` 가 받은 값을 본다.
// 카드 안에서 결과 문구를 만드는 쪽(훅이 있음)은 이 방법으로 못 보고 사람 확인에 남는다.
type Node = { type: unknown; props: Record<string, unknown> & { children?: unknown } };
function findElement(node: unknown, name: string): Node {
  const stack = [node];
  while (stack.length) {
    const next = stack.pop();
    if (Array.isArray(next)) stack.push(...next);
    else if (next && typeof next === "object" && "props" in next) {
      const element = next as Node;
      if (typeof element.type === "function" && element.type.name === name) return element;
      stack.push(element.props.children);
    }
  }
  throw new Error(`${name} 요소가 없다`);
}
type Call = (...args: unknown[]) => void;
const prop = (element: Node, name: string) => element.props[name] as Call;

function syncCalls(over: Record<string, unknown>) {
  const notices: unknown[] = [];
  const flows: unknown[][] = [];
  const tree = SyncScreen({
    view: syncView,
    flow: null,
    origin: "invite",
    notice: { tone: "warn", text: "앞 알림" },
    onView: noop,
    onFlow: (...args: unknown[]) => flows.push(args),
    onNotice: (notice: unknown) => notices.push(notice),
    relayNotice: null,
    onRelayNotice: noop,
    ...over,
  });
  return { tree, notices, flows };
}

test("동기화 연결: ③ 결과(건너뜀 경고)를 ④로 넘기며 화면 알림으로 올린다", () => {
  const { tree, notices, flows } = syncCalls({ flow: "recovery" });
  const warning = { tone: "warn", text: "건너뛰었어요" };
  prop(findElement(tree, "ConnectFlow"), "onStep")("first", warning);
  assert.deepEqual(notices, [warning]);
  assert.deepEqual(flows, [["first"]]);
});

test("동기화 연결: 연결 끊기 결과를 화면 알림으로 올린다(연결된 화면·키 없는 화면 둘 다)", () => {
  const connected = syncCalls({});
  prop(findElement(connected.tree, "Connected"), "onDisconnected")(syncView, "끊었어요");
  assert.deepEqual(connected.notices, [{ tone: "ok", text: "끊었어요" }]);
  const missing = syncCalls({ view: { ...syncView, key_version: null, needs_key: true } });
  prop(findElement(missing.tree, "Disconnect"), "onDone")(syncView, "끊었어요");
  assert.deepEqual(missing.notices, [{ tone: "ok", text: "끊었어요" }]);
});

test("동기화 연결: 복구 초대의 틀린 암호문구를 오류 알림으로 올린다", () => {
  const { tree, notices } = syncCalls({ view: { ...syncView, connection: null } });
  prop(findElement(tree, "RecoverCard"), "onWrongPassphrase")(syncView, "맞지 않아요");
  assert.deepEqual(notices, [{ tone: "error", text: "맞지 않아요" }]);
});

test("동기화 연결: 새로 연결하거나 복구 초대로 붙으면 앞 알림(끊었어요 등)을 비운다", () => {
  const card = syncCalls({ view: { ...syncView, connection: null } });
  prop(findElement(card.tree, "ConnectCard"), "onConnected")(syncView, "invite");
  assert.deepEqual(card.notices, [null]);
  assert.deepEqual(card.flows, [["scopes", "invite"]]);
  const recover = syncCalls({ view: { ...syncView, connection: null } });
  prop(findElement(recover.tree, "RecoverCard"), "onRecovered")(syncView);
  assert.deepEqual(recover.notices, [null]);
});

test("동기화 연결: 연결된 화면에서 복구 암호문구를 정하면 남은 건너뜀 경고를 지운다", () => {
  const { tree, notices } = syncCalls({});
  prop(findElement(tree, "Connected"), "onRecoverySaved")();
  assert.deepEqual(notices, [null]);
});

test("동기화 연결: 키를 되찾으면 알림을 올리고, 키가 없던 기기는 ②로 간다", () => {
  setLang("ko");
  const { tree, notices, flows } = syncCalls({ view: { ...syncView, key_version: null, needs_key: true } });
  prop(findElement(tree, "UnlockCard"), "onUnlocked")(syncView, true);
  assert.deepEqual(notices, [{ tone: "ok", text: "동기화 키를 복구했습니다. 서버와 이 기기의 값을 병합합니다." }]);
  assert.deepEqual(flows, [["scopes", "link"]]);
});

function relayCalls(view: unknown) {
  const notices: unknown[] = [];
  const tree = RelayScreen({
    view,
    check: null,
    shared: [],
    notice: { tone: "ok", text: "앞 알림" },
    onView: noop,
    onCheck: noop,
    onNotice: (notice: unknown) => notices.push(notice),
  });
  return { tree, notices };
}

test("릴레이 연결: 처음 연결 결과는 화면 알림으로, 다시 연결·끊기는 앞 알림을 비운다", () => {
  const first = relayCalls({ ...relayView, relay: null });
  prop(findElement(first.tree, "ConnectCard"), "onConnected")(relayView, "연결했어요");
  assert.deepEqual(first.notices, [{ tone: "ok", text: "연결했어요" }]);
  const again = relayCalls(relayView);
  prop(findElement(again.tree, "ConnectCard"), "onConnected")(relayView, "다시 연결했어요");
  prop(findElement(again.tree, "Disconnect"), "onDone")({ ...relayView, relay: null });
  assert.deepEqual(again.notices, [null, null]);
});

test("API 키 「지우기」: 바로 지우지 않고 확인 단계를 여는 단추다(aria-haspopup)", () => {
  const apiKey = { name: "anthropic", source: "keychain", providers: ["Anthropic"], state: { kind: "present" } };
  const html = render("ko", createElement(KeyRow, { apiKey, gate: commandGate(), onChanged: noop }));
  assert.match(html, /<button[^>]* aria-haspopup="dialog"[^>]*><span[^>]*>삭제<\/span><\/button>/);
});

const offerView = {
  status: "offer",
  host: "home.ts.net",
  disclosure: { ...relayView.disclosure, relay_host: "home.ts.net" },
  preselected: true,
  already_used: false,
};

test("연결 흐름: 제안이 있을 때만 「이 서버의 릴레이도 쓰기」와 전송 표시를 보이고 처음 값을 따른다", () => {
  const choice = (offer: unknown, checked: boolean) => createElement(RelayOfferChoice, { offer, checked, onChange: noop });
  const ko = render("ko", choice(offerView, true));
  assert.ok(ko.includes("이 서버의 릴레이도 사용"));
  assert.ok(ko.includes("릴레이(home.ts.net)로 전송됩니다"), ko);
  assert.match(ko, /<input[^>]*type="checkbox"[^>]* checked=""/);
  assert.match(ko, /통합 처리를 선택한 것은 연결하면 바로/);
  assert.doesNotMatch(render("ko", choice({ ...offerView, preselected: false }, false)), /checked=""/);
  for (const offer of [{ status: "none", code: "no_relay" }, { ...offerView, already_used: true }]) {
    assert.equal(render("ko", choice(offer, false)), "");
  }
  assert.ok(render("ko", choice(null, false)).includes("확인 중"));
  assert.ok(render("ko", choice({ status: "none", code: "connect" }, false)).includes("‘릴레이’에서 다시"));
  assert.doesNotMatch(render("en", choice(offerView, true)), /\p{Script=Hangul}/u);
});

test("동기화 끊기: 함께 끊기는 릴레이와, 끊지 못했을 때의 「그래도 끊기」", () => {
  const shared = render("ko", createElement(SharedRelayNote, { shared: { relays: ["home"], keyless_providers: ["gw"] }, error: null }));
  assert.match(shared, /릴레이\(home\)도 함께 해제됩니다/);
  assert.match(shared, /제공자\(gw\)의 키가 삭제됩니다/);
  assert.equal(render("ko", createElement(SharedRelayNote, { shared: { relays: [], keyless_providers: [] }, error: null })), "");
  const blocked = createElement(DisconnectBlocked, { reason: "키체인 오류", busy: false, onForce: noop, onCancel: noop });
  const ko = render("ko", blocked);
  for (const text of ["키체인 오류", "동기화만 연결 해제", "릴레이 토큰이 이 기기에 남을 수 있습니다"]) assert.ok(ko.includes(text), text);
  assert.ok(render("en", blocked).includes("Disconnect anyway"));
});

test("릴레이: 동기화에 연결했고 그 릴레이를 안 쓸 때만 「동기화 서버의 릴레이 쓰기」 카드가 있다", () => {
  const screen = (view: unknown, inUse: boolean | null) =>
    createElement(RelayScreen, { view, check: null, notice: null, shared: ["home"], inUse, onView: noop, onCheck: noop, onNotice: noop });
  const synced = { ...relayView, sync_connected: true };
  assert.ok(render("ko", screen(synced, false)).includes("동기화 서버의 릴레이 사용"));
  assert.ok(!render("ko", screen(synced, true)).includes("동기화 서버의 릴레이 사용"));
  assert.ok(!render("ko", screen(relayView, false)).includes("동기화 서버의 릴레이 사용"));
});

test("동기화 끊기 확인: 함께 끊기는 릴레이를 읽기 전에는 「끊기」만 잠근다", () => {
  const confirm = (shared: { relays: string[]; keyless_providers: string[] } | null, error: string | null) =>
    DisconnectConfirm({ shared, error, busy: false, onConfirm: noop, onCancel: noop }).props as Record<string, unknown>;
  assert.equal(confirm(null, null).waiting, true);
  assert.equal(confirm(null, null).busy, false, "취소는 눌린다");
  for (const props of [confirm({ relays: [], keyless_providers: [] }, null), confirm(null, "오류")]) {
    assert.equal(props.waiting, false);
    assert.equal(props.confirm, "연결 해제");
  }
});
