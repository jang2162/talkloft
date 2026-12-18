// `pnpm test`(node --test)가 타입을 지우고 돌린다. tsc 대상이 아니다(tsconfig 의 exclude).
import assert from "node:assert/strict";
import { afterEach, test } from "node:test";
import type { CommandError, NoticeId } from "../bindings.ts";
import { setLang } from "../i18n/index.ts";
import { loadNotices } from "./aboutLogic.ts";

const ALL: NoticeId[] = ["third_party", "onnx_runtime_license", "onnx_runtime_notices", "cargo_licenses", "npm_licenses"];

afterEach(() => setLang("ko"));

/** 고지마다 다른 시간 뒤에 답한다(뒤의 것이 먼저 오게) — 합친 차례가 도착 차례가 아니라 `ids` 차례인지 보려고. */
function reader(fail: Partial<Record<NoticeId, CommandError>> = {}) {
  const asked: NoticeId[] = [];
  const read = (id: NoticeId) => {
    asked.push(id);
    const delay = (ALL.length - ALL.indexOf(id)) * 3;
    return new Promise<{ status: "ok"; data: string } | { status: "error"; error: CommandError }>((resolve) =>
      setTimeout(() => {
        const error = fail[id];
        resolve(error ? { status: "error", error } : { status: "ok", data: `BODY:${id}\n` });
      }, delay),
    );
  };
  return { read, asked };
}

test("다섯 고지를 한 번씩 읽어 지금 차례대로, 머리 줄을 붙여 한 텍스트로 잇는다", async () => {
  const { read, asked } = reader();
  const r = await loadNotices(ALL, read);
  assert.equal(r.status, "ok");
  assert.deepEqual([...asked].sort(), [...ALL].sort());
  const text = r.status === "ok" ? r.text : "";
  const headings = [
    "===== 함께 넣은 코드와 모델 (Handy, Silero VAD, opus-rs, ONNX Runtime) =====",
    "===== ONNX Runtime 1.24.2 라이선스 =====",
    "===== ONNX Runtime 1.24.2 제3자 고지 =====",
    "===== Rust 라이브러리 =====",
    "===== 화면 라이브러리 (npm) =====",
  ];
  // 머리 줄 바로 뒤에 그 고지의 원문이 온다.
  const expected = ["Talkloft — MIT 라이선스", ...headings.map((h, i) => `${h}\n\nBODY:${ALL[i]}`)].join("\n\n");
  assert.equal(text, expected);
});

test("머리 줄은 화면 언어를 따른다", async () => {
  setLang("en");
  const r = await loadNotices(ALL, reader().read);
  const text = r.status === "ok" ? r.text : "";
  assert.ok(text.startsWith("Talkloft — MIT License\n\n===== Bundled code and models"), text);
  assert.match(text, /===== Window libraries \(npm\) =====\n\nBODY:npm_licenses$/);
});

test("하나라도 못 읽으면 일부만 보이지 않고 처음 실패한 고지의 오류를 돌려준다", async () => {
  const missing: CommandError = { kind: "notice_missing" };
  const other: CommandError = { kind: "starting" };
  const r = await loadNotices(ALL, reader({ onnx_runtime_notices: missing, npm_licenses: other }).read);
  assert.deepEqual(r, { status: "error", error: missing });
});
