// 릴레이 화면을 `react-dom/server` 로 그려 본다(`render.test.ts` 와 같은 방식).
import assert from "node:assert/strict";
import { register } from "node:module";
import { test } from "node:test";
import { keepSaved, newItem, setField, typeKey } from "./relayLogic.ts";
import { initial, locate, reduceRelay, type State } from "./relayState.ts";
import { entry, view } from "./test/relay.ts";
import type { RelayTestReply, RelayView, UpstreamUsage } from "./types.ts";

register("./test/tsx-hooks.mjs", import.meta.url);

const { createElement } = await import("react");
const { renderToStaticMarkup } = await import("react-dom/server");
const { setLang, t } = await import("./i18n/index.ts");
const { RelayScreen } = await import("./Relay.tsx");
const { Login } = await import("./Login.tsx");

const nothing = () => {};
const loaded = (more: Partial<RelayView> = {}) => reduceRelay(initial, { type: "loaded", view: view(more) });

function render(
  state: State,
  open: string | null = null,
  lang: "ko" | "en" = "ko",
  usage?: UpstreamUsage[] | "failed" | null,
): string {
  setLang(lang);
  try {
    return renderToStaticMarkup(
      createElement(RelayScreen, {
        state,
        usage,
        open,
        onOpen: nothing,
        onEdit: nothing,
        onTest: nothing,
        onSave: nothing,
        onRefresh: nothing,
        onRestore: nothing,
        onGoto: nothing,
      }),
    );
  } finally {
    setLang("ko");
  }
}

const count = (html: string, text: string) => html.split(text).length - 1;
const button = (html: string, label: string) => new RegExp(`<button[^>]*><span[^>]*>${label}</span></button>`).exec(html)?.[0];
const editFirst = (s: State, field: string, value: unknown) =>
  reduceRelay(s, {
    type: "edit",
    draft: { ...s.draft!, llm: s.draft!.llm.map((item, i) => (i === 0 ? setField(item, field, value) : item)) },
  });

test("항목: 순서, 키 상태, 순서의 뜻. 손대지 않으면 저장이 꺼져 있다", () => {
  const html = render(loaded());
  for (const text of ["음성 인식", "정리", "whisper-home", "ollama-home", "claude", t("relayScreen.order")])
    assert.ok(html.includes(text), text);
  // 정상인 키의 상태는 목록에 없고 수정 화면에서 보인다.
  for (const text of ["키 저장됨", "서버에서 관리하는 키", "키 없음"]) assert.equal(count(html, text), 0, text);
  assert.match(button(html, "저장")!, /aria-disabled="true"/);
  assert.ok(!html.includes(t("relayScreen.unsaved")));
});

test("편집하면 저장해야 적용된다고 보이고, 주소를 바꾸면 키를 다시 넣게 한다", () => {
  const s = editFirst(loaded(), "base_url", "http://192.168.0.99:1/v1");
  const html = render(s, s.draft!.llm[0].uid);
  assert.ok(html.includes(t("relayScreen.unsaved")));
  assert.ok(html.includes(t("relayScreen.issue.reenterKey")));
  assert.match(button(html, "저장")!, /aria-disabled="true"/);
  assert.ok(html.includes(t("relayScreen.keyDrop")));
});

test("새 키는 화면 어디에도 나오지 않는다", () => {
  let s = loaded();
  const llm = [{ ...s.draft!.llm[0], newKey: "sk-secret-value" }, s.draft!.llm[1]];
  s = reduceRelay(s, { type: "edit", draft: { ...s.draft!, llm } });
  const html = render(s, llm[0].uid);
  assert.ok(!html.includes("sk-secret-value"));
  assert.match(html, /<input[^>]*type="password"[^>]*autoComplete="new-password"/i);
  assert.ok(html.includes("새 키(저장 안 됨)"));
});

test("키를 읽지 못한 항목", () => {
  const html = render(loaded({ state: "missing_keys", problems: ["llm[0].api_key: the key cannot be read"] }));
  assert.equal(count(html, "키 읽기 실패</span>"), 2);
  assert.equal(count(html, "키 저장됨"), 0);
});

test("클라우드는 확인 전에 저장이 꺼져 있고, 이름 주소는 상태 확인이 없다고 알린다", () => {
  const s = editFirst(loaded(), "base_url", "http://nas:11434/v1");
  const html = render(s, s.draft!.llm[0].uid);
  assert.ok(html.includes("오디오와 텍스트가 이 서버로 전송되는 것을 확인했습니다"));
  assert.ok(html.includes(t("relayScreen.issue.confirmCloud")));
  assert.ok(html.includes(t("relayScreen.byName")));
  assert.match(button(html, "저장")!, /aria-disabled="true"/);
});

test("클라우드 항목의 시험에는 요금을 알린다", () => {
  assert.equal(count(render(loaded()), t("relayScreen.fee")), 1);
});

test("상태: 사설망 확인 전은 「확인 중」과 새로 고침 안내, 클라우드는 확인하지 않는다", () => {
  const html = render(loaded());
  assert.ok(!html.includes("상태 확인 안 함"));
  assert.ok(!html.includes("확인 중"));
  const waiting = view().stt[0];
  const soon = render(loaded({ stt: [{ ...waiting, status: "unchecked" }] }));
  assert.ok(soon.includes("확인 중"));
  assert.ok(soon.includes(t("relayScreen.checkingHint")));
});

test("409 stale 은 다시 읽기를 권하고 편집을 둔다", () => {
  let s = editFirst(loaded(), "model", "edited-model");
  s = reduceRelay(s, { type: "saving" });
  s = reduceRelay(s, { type: "saveFailed", failure: { code: "stale", places: [] } });
  const html = render(s);
  assert.ok(html.includes(t("error.stale")));
  assert.ok(button(html, t("relayScreen.reload")));
  assert.ok(html.includes("edited-model"));
});

test("저장 422 는 자리를 먼저 보이고 그 항목으로 가게 한다", () => {
  let s = editFirst(loaded(), "model", "m2");
  const places = locate(["llm[0].api_key: the key cannot be read"], s.draft!);
  s = reduceRelay(s, { type: "saving" });
  s = reduceRelay(s, { type: "saveFailed", failure: { code: "missing_key", places } });
  const html = render(s);
  assert.ok(html.includes("정리 1번 ‘ollama-home’ · API 키"));
  assert.ok(button(html, t("relayScreen.goto")));
  assert.equal(count(html, "llm[0].api_key: the key cannot be read"), 2);
});

test("editable 이 거짓이면 편집 단추가 없고 고치는 길과 되돌리지 못하는 까닭을 보인다", () => {
  const html = render(
    loaded({ editable: false, state: "invalid", problems: ["relay.yaml:1:1: error: x"], previous: null, stt: [], llm: [] }),
  );
  for (const label of ["저장", "추가", "수정", "삭제", "테스트"]) assert.equal(button(html, label), undefined, label);
  assert.ok(html.includes(t("relayScreen.notEditable")));
  assert.ok(html.includes(t("relayScreen.noPrevious")));
  assert.ok(html.includes("relay.yaml:1:1"));
  assert.match(button(html, "이전 설정 복원")!, /disabled=""/);
});

test("릴레이 역할이 꺼져 있으면 그렇다고만 보인다", () => {
  const off = reduceRelay(initial, { type: "loadFailed", code: "relay_off" });
  const html = render(off);
  assert.ok(html.includes(t("error.relay_off")));
  assert.equal(button(html, "저장"), undefined);
});

test("시험 결과의 문구", () => {
  for (const [code, text] of [
    ["connected", "연결되었습니다"],
    ["bad_response", "추론 서버의 응답이 아닙니다"],
    ["missing_key", "키가 없습니다"],
  ] as const) {
    let s = loaded();
    const item = s.draft!.stt[0];
    const reply: RelayTestReply = { ok: code === "connected", code, elapsed_ms: 12 };
    s = reduceRelay(s, { type: "testing", item });
    s = reduceRelay(s, { type: "tested", item, reply });
    assert.ok(render(s).includes(text), code);
  }
});

test("추가한 항목의 폼: 종류별 칸", () => {
  const v = { stt: [entry("d", { type: "deepgram" }, { allow_cloud: true, key: "saved" })], llm: [] };
  const s = loaded(v);
  const html = render(s, s.draft!.stt[0].uid);
  for (const text of ["사전 용어 전송", "언어", "시간 제한", "https://api.deepgram.com/v1"]) assert.ok(html.includes(text), text);
  assert.ok(!html.includes("reasoning_effort"));
  const llm = loaded();
  assert.ok(render(llm, llm.draft!.llm[0].uid).includes("reasoning_effort"));
  assert.ok(render(llm, llm.draft!.llm[1].uid).includes(">effort"));
});

test("영어에서도 문구가 나온다", () => {
  const html = render(loaded(), null, "en");
  for (const text of ["Speech to text", "Test", "Save"]) assert.ok(html.includes(text), text);
});

test("편집을 잃은 만료는 로그인 화면이 알린다", () => {
  setLang("ko");
  const html = renderToStaticMarkup(createElement(Login, { onLogin: nothing, lost: true }));
  assert.ok(html.includes("로그인이 만료되어 저장하지 않은 변경 사항이 사라졌습니다"));
  assert.ok(!renderToStaticMarkup(createElement(Login, { onLogin: nothing })).includes("만료"));
});

test("시험의 거절은 칸 이름을 먼저 보이고 틀린 번호가 없다", () => {
  let s = loaded();
  const item = s.draft!.llm[1];
  const places = locate(["llm[0].model: required for openai_compatible"], { stt: [item], llm: [item] });
  s = reduceRelay(s, { type: "testing", item });
  s = reduceRelay(s, { type: "tested", item, failure: { code: "invalid", places } });
  const html = render(s);
  assert.ok(!html.includes("[0]"));
  assert.ok(html.indexOf("모델: ") >= 0 && html.indexOf("모델: ") < html.indexOf("required for openai_compatible"));
});

test("서버에서 관리하는 키는 그렇게 보이고, 바꾸면 참조가 빠진다고 알린다", () => {
  const s = loaded();
  const html = render(s, s.draft!.llm[1].uid);
  assert.ok(html.includes("참조를 사용하는 키입니다"));
  assert.ok(html.includes(t("relayScreen.keyServerNote")));
  assert.ok(!html.includes(t("relayScreen.keyHidden")));
  assert.ok(render(s, s.draft!.llm[1].uid, "en").includes("env: or file: reference in relay.yaml"));
});

test("버린 새 키: 새 항목에도 「키를 쓰지 않음」이 보이고 「바꿀 때만」은 숨는다", () => {
  const added = editFirst(loaded(), "base_url", "http://10.0.0.1/v1");
  const typed = { ...added.draft!.llm[0], newKey: "sk" };
  const moved = setField(typed, "base_url", "http://10.0.0.2/v1");
  const s = reduceRelay(added, { type: "edit", draft: { ...added.draft!, llm: [moved] } });
  const html = render(s, moved.uid);
  assert.ok(html.includes(t("relayScreen.issue.reenterKey")));
  assert.ok(html.includes("키 사용 안 함</span></label>"));
  assert.ok(!html.includes(t("relayScreen.keyHidden")));
  const fresh = newItem("llm", s.draft!);
  const discarded = setField({ ...fresh, newKey: "sk" }, "base_url", "http://10.0.0.3/v1");
  const n = reduceRelay(s, { type: "edit", draft: { ...s.draft!, llm: [discarded] } });
  assert.ok(render(n, discarded.uid).includes("키 사용 안 함</span></label>"));
});

test("저장의 답을 못 받으면 저장됐을 수 있다고 알리고 다시 읽게 한다", () => {
  let s = editFirst(loaded(), "model", "x");
  s = reduceRelay(s, { type: "saving" });
  s = reduceRelay(s, { type: "saveFailed", failure: { code: "network", places: [] } });
  const html = render(s);
  assert.ok(html.includes(t("relayScreen.saveUnknown")));
  assert.ok(button(html, t("relayScreen.reload")));
});

test("읽지 못한 키의 목록도 자리와 이름으로 보인다", () => {
  const html = render(loaded({ state: "missing_keys", problems: ["llm[0].api_key: the key cannot be read"] }));
  assert.ok(html.includes("정리 1번 ‘ollama-home’ · API 키"));
});

test("저장한 주소로 돌아온 버린 항목: 고르기 단추와 버렸다는 안내가 보이고, 고르면 사라진다", () => {
  const start = loaded();
  const item = start.draft!.llm[0];
  const url = item.settings.base_url;
  const back = setField(setField(typeKey(item, "sk"), "base_url", "http://10.0.0.2/v1"), "base_url", url);
  const put = (next: typeof item) =>
    reduceRelay(start, { type: "edit", draft: { ...start.draft!, llm: [next, start.draft!.llm[1]] } });
  for (const lang of ["ko", "en"] as const) {
    const html = render(put(back), back.uid, lang);
    setLang(lang);
    assert.ok(button(html, t("relayScreen.keyKeep")), lang);
    assert.ok(html.includes(t("relayScreen.issue.keyDiscarded")), lang);
    assert.ok(!html.includes(t("relayScreen.issue.reenterKey")), lang);
    setLang("ko");
  }
  const html = render(put(keepSaved(back)), back.uid);
  assert.ok(!button(html, t("relayScreen.keyKeep")));
  assert.ok(!html.includes(t("relayScreen.issue.keyDiscarded")));
  const moved = render(put(setField(back, "base_url", "http://10.0.0.3/v1")), back.uid);
  assert.ok(!button(moved, t("relayScreen.keyKeep")));
  assert.ok(moved.includes(t("relayScreen.issue.reenterKey")));
});

test("자리만 있는 시험 거절은 빈 code 를 그리지 않는다", () => {
  for (const code of ["key_required", "missing_key"]) {
    let s = loaded();
    const item = s.draft!.llm[1];
    s = reduceRelay(s, { type: "testing", item });
    s = reduceRelay(s, { type: "tested", item, failure: { code, places: locate(["llm[0]"], { stt: [item], llm: [item] }) } });
    assert.doesNotMatch(render(s), /<code[^>]*><\/code>/, code);
  }
});

const called = (role: "stt" | "llm", upstream: string, more: Partial<UpstreamUsage> = {}): UpstreamUsage => ({
  role,
  upstream,
  calls: 1380,
  failed_calls: 0,
  unknown_token_calls: 0,
  audio_ms: 0,
  input_tokens: 0,
  output_tokens: 0,
  estimated_tokens: 0,
  ...more,
});

test("사용량: 부른 추론 서버에만 적고, 설정에 없는 것도 남긴다", () => {
  const usage = [
    called("llm", "claude", { failed_calls: 3, input_tokens: 64_100, output_tokens: 15_800, estimated_tokens: 9 }),
    called("llm", "old-claude"),
    // 역할이 다르면 같은 이름이어도 다른 서버다.
    called("stt", "ollama-home", { audio_ms: 3_600_000 }),
  ];
  const html = render(loaded(), null, "ko", usage);
  assert.ok(html.includes("이번 달 호출 1,380회 · 실패 3회 · 토큰 입력 64,100, 출력 15,800(추정 포함)"));
  assert.equal(count(html, "이번 달 호출"), 3);
  assert.equal(count(html, t("usage.gone")), 2, "음성 인식과 정리에 하나씩");
  assert.ok(html.includes("old-claude") && html.includes("음성 1시간"));
  assert.ok(render(loaded(), null, "en", usage).includes("1,380 calls · 3 failed"));
});

test("사용량: 고치는 중인 ID 로도 저장한 항목의 것을 보인다", () => {
  const html = render(editFirst(loaded(), "model", "m2"), null, "ko", [called("llm", "ollama-home")]);
  assert.equal(count(html, "이번 달 호출"), 1);
  assert.equal(count(html, t("usage.gone")), 0);
});

test("사용량: 읽지 못해도 설정은 고칠 수 있고, 릴레이가 꺼졌으면 말하지 않는다", () => {
  const failed = render(loaded(), null, "ko", "failed");
  assert.ok(failed.includes(t("usage.loadFailed")));
  assert.ok(button(failed, "추가"));
  const off = render(reduceRelay(initial, { type: "loadFailed", code: "relay_off" }), null, "ko", "failed");
  assert.ok(off.includes(t("error.relay_off")));
  assert.ok(!off.includes(t("usage.loadFailed")) && !off.includes("이번 달"));
});
