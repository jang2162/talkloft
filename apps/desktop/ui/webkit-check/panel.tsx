import { EditorView } from "@codemirror/view";
import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import type { EditPurpose, PreviewChord, PreviewNote, PreviewOutcome, PreviewSync, PreviewView, VoiceStage } from "../src/bindings";
import { setLang } from "../src/i18n";
import { Preview } from "../src/preview/Preview";

// 패널 전체를 가짜 명령으로 띄운다. Rust 가 하는 일은 `run.mjs` 가 `window.fake` 로 그때그때 시킨다.

const params = new URLSearchParams(location.search);

const view: PreviewView = {
  utterance_id: "a",
  header: {
    profile: { id: "default", name: "기본", name_is_default: true, color: null, icon: null, source: "default" },
    app_id: "com.tinyspeck.slackmacgap",
    llm_provider: "anthropic-fast",
    llm_note: null,
  },
  summary: {
    stt_provider: "local",
    stt_model: "qwen3-asr-1.7b",
    replacements: [{ from: "깃헙", to: "GitHub" }],
    prompt_version: "0123456789abcdef",
    base_prompt_version: "3",
  },
  text: params.get("text") ?? "",
  result: 0,
  ops: [],
  revision: 0,
  outcome: null,
  waiting: 0,
  profiles: ["기본", "AI 코딩 도구", "메신저", "문서"].map((name, i) => ({
    number: i + 1,
    id: `p${i}`,
    name,
    name_is_default: false,
    color: null,
    current: i === 0,
  })),
  busy: null,
  note: null,
  llm_off: false,
  keys: { edit_all: "cmd+k", edit_selection: "cmd+j", respeak: "cmd+r", record: ["right_alt", "right_cmd"] },
  behind: [],
  command: null,
};

const fake = {
  view,
  calls: [] as { cmd: string; args: unknown }[],
  syncs: [] as PreviewSync[],
  /** `preview_submit` 의 답. `null` 이면 실패한다. */
  submit: { kind: "inserting" } as unknown,
  refuse: null as PreviewNote | null,
  /** 다음 `preview_chord` 의 답과, 답하기 전에 바꿀 상태. 한 번 쓰면 `none` 으로 돌아간다. */
  chord: { answer: "none" as PreviewChord, patch: {} as Partial<PreviewView>, after: 0 },
  /** 조합의 답 뒤에 상태가 바뀌었다는 알림이 닿기까지(ms). */
  lag: 30,
  /** 수정 키만 쓴 녹음 단축키를 눌러 Rust 가 녹음을 시작했다. 조합이면 누르기 전으로 되돌린다. */
  async press(after = 0) {
    fake.chord = { answer: "discarded", patch: { busy: null, note: view.note }, after };
    const stage: VoiceStage = { kind: "recording", started_at_ms: Date.now(), finish_key: "enter", held: true };
    await fake.set({ busy: { kind: "voice", purpose: "append", stage }, note: null });
  },
  /** 패널의 상태를 바꾸고 알린다. */
  async set(patch: Partial<PreviewView>) {
    Object.assign(view, patch);
    await emit("preview-panel-changed", { utterance_id: view.utterance_id });
  },
  /** 작업을 끝내고 결과를 내놓는다. 자리는 마지막으로 받은 글로 잰다. */
  async finish(outcome: Partial<PreviewOutcome>, patch: Partial<PreviewView> = {}) {
    const revision = fake.syncs.at(-1)?.revision ?? 0;
    const seq = (view.outcome?.seq ?? 0) + 1;
    const base = { seq, revision, kind: "append", from: 0, to: 0, insert: "", result: view.result, raw: false } as const;
    await fake.set({ busy: null, outcome: { ...base, ...outcome }, ...patch });
  },
  emit,
};
/** `run.mjs` 의 도우미가 에디터를 찾는 길. 패널이 닫혀 있으면 없다. */
const editor = () => ({ view: () => EditorView.findFromDOM(document.body) });
Object.assign(window, { fake, check: { editor } });

mockIPC(
  (cmd, args) => {
    if (cmd !== "preview_key_trace") fake.calls.push({ cmd, args });
    switch (cmd) {
      case "preview_panel_state":
        return { state: "open", utterance_id: view.utterance_id };
      case "preview_view":
        return structuredClone(view);
      case "preview_sync":
        fake.syncs.push((args as { sync: PreviewSync }).sync);
        return null;
      case "preview_submit":
        if (!fake.submit) throw { kind: "dictation_busy" };
        return fake.submit;
      case "preview_reclean":
        view.busy = { kind: "recleaning", profile_id: "p1", profile: "AI 코딩 도구", name_is_default: false, loading_model: false };
        return structuredClone(view);
      case "preview_chord": {
        const { answer, patch, after } = fake.chord;
        fake.chord = { answer: "none", patch: {}, after: 0 };
        return new Promise((done) => setTimeout(done, after)).then(() => {
          Object.assign(view, patch);
          // 상태가 바뀌었다는 알림은 답보다 늦게 닿을 수 있다.
          setTimeout(() => void fake.set({}), fake.lag);
          return answer;
        });
      }
      // Rust 처럼 시작하자마자 알린다. `refuse` 를 채워 두면 녹음하지 않고 그 까닭을 보인다.
      case "preview_voice_start":
      case "preview_voice_retry": {
        const { purpose } = args as { purpose: EditPurpose };
        const stage: VoiceStage =
          cmd === "preview_voice_start"
            ? { kind: "recording", started_at_ms: Date.now(), finish_key: "enter", held: false }
            : { kind: "cleaning", loading_model: false };
        void fake.set(fake.refuse ? { note: fake.refuse } : { busy: { kind: "voice", purpose, stage }, note: null });
        return null;
      }
      case "installed_apps":
        return [{ bundle_id: "com.tinyspeck.slackmacgap", name: "Slack" }];
      default:
        return null;
    }
  },
  { shouldMockEvents: true },
);

setLang(params.get("lang") === "en" ? "en" : "ko");
Object.assign(view, JSON.parse(params.get("view") ?? "{}"));

export function PanelPage() {
  return <Preview />;
}
