// D-70 작업 B 의 화면을 두 언어로 그려 본다. 실제 앱 대신 `react-dom/server` 로 HTML 을 만들어 글자를 본다 — 효과
// (`useEffect`)는 돌지 않으므로 화면 뿌리는 처음 그림(머리·불러오는 중)을, 값이 필요한 부분은 값을 넣은 안쪽 부품을 그린다.
// 영어 화면에는 사용자가 쓴 값(받아쓴 글·프로필 이름)만 한글로 남는다.
import assert from "node:assert/strict";
import { register } from "node:module";
import { test } from "node:test";

register("../test/tsx-hooks.mjs", import.meta.url);

const { createElement } = await import("react");
const { renderToStaticMarkup } = await import("react-dom/server");
const { setLang } = await import("../i18n/index.ts");
const { ApiKeys, KeyRow } = await import("./ApiKeys.tsx");
const { Troubleshoot } = await import("./Troubleshoot.tsx");
const { About, AboutBody, NoticesRowView, UpdatesBody } = await import("./About.tsx");
const { Transfer, HistoryPanel } = await import("./Transfer.tsx");
const { Dictionary, Terms, Rules } = await import("./Dictionary.tsx");
const { History, HistoryRow } = await import("./History.tsx");
const { Editor } = await import("./Editor.tsx");
const { Stats } = await import("./Stats.tsx");
const { Profiles } = await import("./Profiles.tsx");
const { Playground } = await import("./Playground.tsx");
const { Onboarding, WizardLanguage } = await import("./Onboarding.tsx");
const { commandGate } = await import("./logic.ts");

type Lang = "ko" | "en";

/** 언어를 바꿔 그리고 글자만 남긴다. 끝나면 원문(한국어)으로 되돌린다. */
function text(lang: Lang, element: unknown): string {
  setLang(lang);
  try {
    const html = renderToStaticMarkup(element as Parameters<typeof renderToStaticMarkup>[0]);
    // 속성 값(aria-label·placeholder·title)도 읽는 글자라 함께 본다.
    const attrs = [...html.matchAll(/(?:aria-label|placeholder|title)="([^"]*)"/g)].map((m) => m[1]);
    return [html.replace(/<[^>]+>/g, " "), ...attrs].join(" ").replace(/&amp;/g, "&").replace(/&#x27;/g, "'").replace(/\s+/g, " ");
  } finally {
    setLang("ko");
  }
}

/** 두 언어로 그려 각 언어의 글자가 있는지, 영어에 한글이 남지 않았는지(허용한 사용자 값을 빼고) 본다. */
function both(element: unknown, ko: string[], en: string[], userValues: string[] = []) {
  const k = text("ko", element);
  for (const s of ko) assert.ok(k.includes(s), `ko: ${s}\n${k}`);
  const e = text("en", element);
  for (const s of en) assert.ok(e.includes(s), `en: ${s}\n${e}`);
  const left = userValues.reduce((acc, v) => acc.replaceAll(v, ""), e);
  assert.doesNotMatch(left, /\p{Script=Hangul}/u, e);
}

const rowResults = { set: () => undefined, saved: () => null, note: () => null };
const save = async () => ({ status: "saved" as const, view: {} as never, warnings: [] });

test("화면 뿌리: 처음 그림의 머리·불러오는 중을 두 언어로", () => {
  both(createElement(ApiKeys), ["키 확인 중"], ["Checking keys"]);
  both(createElement(Troubleshoot), ["문제 해결", "내용 디버그 모드", "포함할 파일 보기"], ["Troubleshooting", "Content debug mode", "Show Included Files"]);
  both(createElement(Transfer), ["가져오기·내보내기", "병합", "폴더 선택 후 내보내기", "변경 기록"], ["Import & Export", "Merge", "Choose Folder and Export", "Change Log"]);
  both(createElement(Dictionary), ["사전 불러오는 중"], ["Reading the dictionary"]);
  both(createElement(History, { attention: 3 }), ["기록", "주의 필요 3", "모든 앱"], ["History", "Needs attention: 3", "All apps"]);
  both(createElement(Editor, { id: "1", source: "history_edit" }), ["기록 불러오는 중"], ["Reading history"]);
  both(createElement(Stats), ["통계", "직접 지정", "모든 프로필"], ["Stats", "Custom", "All profiles"]);
  both(createElement(Profiles), ["프로필 불러오는 중"], ["Reading profiles"]);
  both(createElement(Playground), ["플레이그라운드", "불러오는 중"], ["Playground", "Loading"]);
});

test("API 키 줄: 상태·자세히·입력 칸 이름", () => {
  const apiKey = { name: "anthropic", source: "keychain" as const, providers: ["anthropic-fast"], state: { kind: "missing" as const } };
  both(
    createElement(KeyRow, { apiKey, gate: commandGate(), onChanged: () => undefined }),
    ["설정 안 됨", "자세히", "설정의 참조:", "anthropic-fast 키", "키 붙여넣기", "저장"],
    ["Not set", "Details", "Reference in settings:", "anthropic-fast key", "Paste key", "Save"],
  );
  const env = { ...apiKey, source: "env" as const, name: "ANTHROPIC_API_KEY", state: { kind: "unreadable" as const, reason: "locked" } };
  both(
    createElement(KeyRow, { apiKey: env, gate: commandGate(), onChanged: () => undefined }),
    ["환경 변수 ANTHROPIC_API_KEY 읽기 실패", "이유: locked"],
    ["Couldn't read environment variable ANTHROPIC_API_KEY", "Reason: locked"],
  );
});

test("가져오기·내보내기의 변경 기록: 출처·몫 이름", () => {
  const history = {
    state: "ready" as const,
    data: [{ id: "c1", at_local: "2026-11-26 10:00", source: "playground", kinds: ["profiles", "prompt_rules"] }],
  };
  both(
    createElement(HistoryPanel, { history, onRetry: () => undefined, onWritten: () => undefined }),
    ["플레이그라운드", "프로필, 프롬프트 공통 지침", "되돌리기"],
    ["Playground", "Profiles, Prompt rules", "Undo"],
  );
});

test("사전: 용어와 치환 규칙", () => {
  both(
    createElement(Terms, { terms: ["React"], store: save, results: rowResults }),
    ["용어", "React 삭제", "용어를 입력하고 Enter"],
    ["Terms", "Remove React", "Type a term and press Enter"],
  );
  const rules = [{ match: "리액트", to: "React", regex: true, particles: false }];
  both(
    createElement(Rules, { rules, hits: new Map([["리액트", 0]]), store: save, results: rowResults }),
    ["치환 규칙", "규칙 검색", "정규식", "조사 유지 안 함", "30일간 0회", "추가"],
    ["Replacement Rules", "Find rules", "Regex", "Particles not kept", "0 times in 30 days", "Add"],
    ["리액트"],
  );
});

test("기록 한 줄: 상태 칩·고침·기본 프로필 이름은 화면 언어로", () => {
  const item = { id: "u1", created_at_ms: Date.now(), app_id: "com.tinyspeck.slackmacgap", profile_id: "messenger", status: "clipboard_only", text: "안녕하세요", corrected: true };
  const profiles = [{ id: "messenger", name: "메신저", name_is_default: true, color: null }];
  both(
    createElement(HistoryRow, { item, appName: "Slack", profiles, now: Date.now() }),
    ["클립보드에만 복사됨", "수정됨", "메신저", "복사"],
    ["Left on the clipboard", "Corrected", "Messenger", "Copy"],
    ["안녕하세요"],
  );
  // 사용자가 이름을 고쳤으면 화면 언어와 무관하게 저장된 이름이다.
  const renamed = [{ id: "messenger", name: "팀 메신저", name_is_default: false, color: null }];
  assert.ok(text("en", createElement(HistoryRow, { item, appName: "Slack", profiles: renamed, now: Date.now() })).includes("팀 메신저"));
});

test("설정 도우미: 단계 이름·첫 화면 언어 고르기·권한 단계", () => {
  both(
    createElement(Onboarding, { step: "intro", readiness: null }),
    ["시작하기", "데이터 처리 위치", "나중에 하기", "화면 언어", "시스템 언어", "음성", "다음"],
    ["Get Started", "Where Your Data Goes", "Later", "App language", "System", "Your voice", "Next"],
    // 언어 이름은 그 언어로 쓴다(홈의 「화면 언어」 칸과 같다).
    ["한국어"],
  );
  both(
    createElement(Onboarding, { step: "permissions", readiness: null }),
    ["권한", "접근성", "전역 단축키", "이전"],
    ["Permissions", "Accessibility", "Global shortcuts", "Back"],
    ["한국어"],
  );
});

test("설정 도우미 머리의 로고는 앱 이름으로 읽힌다: 옆 글자는 「시작하기」다", () => {
  const html = renderToStaticMarkup(createElement(Onboarding, { step: "intro", readiness: null }));
  assert.match(html, /<p class="brand"><img class="brand-mark" src="\/favicon\.svg" alt="Talkloft"\/>시작하기<\/p>/);
});

test("설정 도우미 언어 고르기는 첫 화면에만 있다", () => {
  const first = text("ko", createElement(Onboarding, { step: "intro", readiness: null }));
  assert.ok(first.includes("화면 언어"));
  const later = text("ko", createElement(Onboarding, { step: "microphone", readiness: null }));
  assert.ok(!later.includes("화면 언어"), later);
  // 저장된 값을 고른 채로 그린다.
  assert.match(renderToStaticMarkup(createElement(WizardLanguage, { initial: "en" })), /<option value="en" selected="">English<\/option>/);
});

test("통계·정리 탭 문구를 영어로: 길이·증감·품질 타일·폴백 사유, 기본 프로필 이름", async () => {
  const { deltaText, durationText, fallbackReasonText, msText, previousLabel } = await import("./statsLogic.ts");
  const { profileLlmText, profileSpeechText } = await import("./screen.ts");
  setLang("en");
  try {
    assert.equal(durationText(3_725_000), "1 h 2 min");
    assert.equal(durationText(-12_000), "-12 s");
    assert.equal(msText(2300), "2.30 s");
    assert.equal(deltaText(12, 10)?.text, "+2 (+20%) vs. previous period");
    assert.equal(deltaText(10, 10)?.text, "Same as the previous period");
    assert.equal(fallbackReasonText("fallback_timeout"), "Timed out");
    assert.equal(fallbackReasonText("fallback_new"), "fallback_new");
    assert.match(previousLabel("7d") ?? "", /7 days before/);
    const messenger = { id: "messenger", name: "메신저", name_is_default: true };
    assert.equal(profileLlmText({ ...messenger, cleanup: false, chain: null }), "Messenger: no cleanup");
    assert.match(profileSpeechText({ ...messenger, mode: "local" }), /^Messenger/);
  } finally {
    setLang("ko");
  }
  assert.equal(durationText(3_725_000), "1시간 2분");
  assert.equal(profileLlmText({ id: "messenger", name: "메신저", name_is_default: true, cleanup: false, chain: null }), "메신저: 정리 안 함");
});

test("받아쓰기 언어 묶음과 「팩에서」 묶음: 두 언어로", async () => {
  const { DictationLanguage } = await import("./DictationLanguage.tsx");
  const { PackDictionary } = await import("./PackDictionary.tsx");
  const ko = {
    id: "ko",
    revision: 1,
    name: { ko: "한국어", en: "Korean", native: "한국어" },
    experimental: false,
    origin: "imported" as const,
    mixed: ["en"],
    newer_bundled: 2,
    shadows_bundled: true,
    license: "MIT",
  };
  const dictation = {
    primary: "ko",
    mixed: ["en"],
    origin: "default" as const,
    packs: [ko],
    auto_detect: false,
    stt_fixed: "ko",
    stt_origin: "stored" as const,
    max_mixed: 2,
  };
  both(
    createElement(DictationLanguage, { view: { dictation } as never, store: save, results: rowResults }),
    ["받아쓰기 언어", "섞어 쓰는 언어", "언어 자동 감지", "가져온 팩 삭제", "앱에 새 버전(rev 2)", "영어"],
    ["Dictation language", "Mixed-in languages", "Detect language automatically", "Remove imported pack", "newer revision (rev 2)", "English"],
  );
  const group = {
    pack_id: "ko",
    revision: 1,
    name: ko.name,
    origin: "bundled" as const,
    experimental: false,
    mixed: ["en"],
    pack_dictionary: true,
    items: [
      {
        kind: "replacements" as const,
        key: "리액트",
        mixed: "en",
        replacement: { match: "리액트", to: "React", regex: false, particles: true },
        state: "overridden" as const,
        user_differs: true,
        hidden: false,
        pack_changed: true,
      },
      { kind: "vocabulary" as const, key: "talkloft", mixed: null, replacement: null, state: "hidden" as const, user_differs: false, hidden: true, pack_changed: false },
    ],
    missing: [{ kind: "replacements" as const, key: "깃헙" }],
  };
  both(
    createElement(PackDictionary, { group, packs: [ko], store: save, results: rowResults, onView: () => undefined }),
    ["한국어 팩", "팩 사전 사용", "내 사전 우선", "팩 값이 변경됨", "내 항목 유지", "내 항목 삭제", "켜기", "팩에 없음"],
    ["From the Korean pack", "Use the pack dictionary", "Overridden by my dictionary", "Pack value changed", "Keep mine", "Remove my entry", "Turn on", "Not in this device's packs"],
    ["리액트", "깃헙"],
  );
});

// 아래 둘은 훅이 없는 부품을 함수로 불러 요소 트리를 본다(그려진 HTML 에는 콜백·속성 값이 남지 않는다). `Row` 의 `below` 처럼
// `children` 밖 속성에 든 요소도 찾도록 모든 속성 값을 훑는다.
type Element = { type: unknown; props: Record<string, unknown> };
function elements(node: unknown, name: string): Element[] {
  const found: Element[] = [];
  const stack = [node];
  while (stack.length) {
    const next = stack.pop();
    if (Array.isArray(next)) stack.push(...next);
    else if (next && typeof next === "object" && "props" in next) {
      const element = next as Element;
      if (typeof element.type === "function" && element.type.name === name) found.push(element);
      stack.push(...Object.values(element.props));
    }
  }
  return found;
}

test("정보: about_view 의 고지 목록을 그대로 「오픈소스 라이선스」 줄에 넘긴다", () => {
  const notices = ["third_party", "onnx_runtime_license", "onnx_runtime_notices", "cargo_licenses", "npm_licenses"];
  const rows = elements(AboutBody({ view: { version: "0.1.1", notices } } as never), "NoticesRow");
  assert.equal(rows.length, 1);
  assert.deepEqual(rows[0].props.ids, notices);
});

test("정보: 「보기」·「닫기」와 「다시 시도」가 여닫기에 이어진다", () => {
  const onOpen = () => undefined;
  const onClose = () => undefined;
  const view = (body: unknown) => NoticesRowView({ body, onOpen, onClose } as never);
  const button = (tree: unknown) => {
    const row = elements(tree, "Row")[0];
    return row.props.children as Element;
  };
  assert.equal(button(view({ state: "closed" })).props.onClick, onOpen);
  assert.equal(button(view({ state: "open", text: "원문" })).props.onClick, onClose);
  const error = elements(view({ state: "error", message: "못 읽었어요" }), "ErrorState");
  assert.equal(error.length, 1);
  assert.equal(error[0].props.onRetry, onOpen);
  assert.equal(elements(view({ state: "loading" }), "Loading").length, 1);
});

test("정보·안내 9단계: 업데이트 설명은 한 문장이고 구현 세부(latest.json·IP·괄호 덧말)를 말하지 않는다", () => {
  const update = {
    current_version: "0.1.1",
    configured: true,
    auto_check: false,
    channel: "stable",
    last_checked_ms: null,
    phase: { kind: "idle" },
    restart_offer: false,
    restart_waiting: true,
  };
  const about = createElement(UpdatesBody, { view: update, onChanged: () => undefined });
  const step = createElement(Onboarding, { step: "updates", readiness: null });
  for (const element of [about, step]) {
    both(element, ["켜면 하루에 한 번 확인하고 새 버전을 다운로드합니다."], ["When on, checks once a day and downloads any new version."]);
    for (const lang of ["ko", "en"] as const) assert.doesNotMatch(text(lang, element), /latest\.json|IP|그 밖에는|Otherwise/);
  }
  both(about, ["녹음, 처리, 미리보기가 끝나면 다시 시작할 수 있습니다."], ["You can restart once recording, processing, and the preview are done."]);
  for (const lang of ["ko", "en"] as const) assert.doesNotMatch(text(lang, about), /다시 열 때도|next time the app opens/);
});

test("정보: 「업데이트 채널」은 「업데이트 자동 확인」 바로 아래 한 줄이고, 고르면 그 채널을 저장한다", () => {
  const update = {
    current_version: "0.6.0-preview.1",
    configured: true,
    auto_check: true,
    channel: "preview",
    last_checked_ms: null,
    phase: { kind: "idle" },
    restart_offer: false,
    restart_waiting: false,
  };
  const about = createElement(UpdatesBody, { view: update, onChanged: () => undefined });
  both(
    about,
    [
      "업데이트 채널",
      "정식",
      "시험",
      "시험을 선택하면 출시 전 버전도 받습니다. 정식으로 바꾸면 더 높은 정식 버전이 나올 때까지 지금 버전을 사용합니다.",
    ],
    ["Update channel", "Stable", "Preview", "Talkloft stays on this version until a newer stable version is released."],
  );
  const ko = text("ko", about);
  assert.ok(ko.indexOf("업데이트 자동 확인") < ko.indexOf("업데이트 채널"));
});

test("정보: 판 줄과 「오픈소스 라이선스」 줄 하나를 두 언어로, 원문은 「보기」를 누를 때만 읽는다", () => {
  both(createElement(About), ["정보"], ["About"]);
  const view = {
    version: "0.1.1",
    notices: ["third_party", "onnx_runtime_license", "onnx_runtime_notices", "cargo_licenses", "npm_licenses"],
  };
  const body = createElement(AboutBody, { view });
  both(body, ["Talkloft 0.1.1", "오픈소스 라이선스", "보기"], ["Talkloft 0.1.1", "Open Source Licenses", "View"]);
  for (const lang of ["ko", "en"] as const) {
    const shown = text(lang, body);
    // 판 줄은 판만 보이고, 고지마다 줄을 두지 않는다(고지 이름은 펼친 원문의 머리 줄에만 있다).
    assert.doesNotMatch(shown, /MIT|ONNX Runtime|Rust|npm/);
    assert.equal(shown.match(/보기|View/g)?.length, 1, shown);
  }
  // 펼친 원문(<pre>)은 처음 그림에 없다.
  setLang("ko");
  assert.doesNotMatch(renderToStaticMarkup(body as never), /notice-text/);
});
