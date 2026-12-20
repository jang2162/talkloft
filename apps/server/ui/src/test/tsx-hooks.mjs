// `node --test` 가 화면 컴포넌트(.tsx)를 읽게 하는 모듈 훅. 시험 파일이 `module.register` 로 건다(`render.test.ts`). 데스크톱 `ui/src/test/tsx-hooks.mjs` 와 같다.
// node 의 타입 지우기는 JSX 를 모르므로 .tsx 만 vite 의 oxc 변환으로 바꾸고, 확장자 없는 상대 import(`./ui`)는 .ts·.tsx 를 찾아 준다.
// 나머지(.ts)는 node 가 그대로 읽는다.
import { existsSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";

const RELATIVE = /^\.\.?\//;
const HAS_EXTENSION = /\.[a-z]+$/i;

export async function resolve(specifier, context, next) {
  if (RELATIVE.test(specifier) && !HAS_EXTENSION.test(specifier) && context.parentURL) {
    for (const ext of [".ts", ".tsx"]) {
      const url = new URL(specifier + ext, context.parentURL);
      if (existsSync(fileURLToPath(url))) return next(url.href, context);
    }
  }
  return next(specifier, context);
}

export async function load(url, context, next) {
  if (!url.startsWith("file:") || !url.endsWith(".tsx")) return next(url, context);
  const { transformWithOxc } = await import("vite");
  const path = fileURLToPath(url);
  const out = await transformWithOxc(await readFile(path, "utf8"), path, { lang: "tsx", jsx: { runtime: "automatic" } });
  return { format: "module", source: out.code, shortCircuit: true };
}
