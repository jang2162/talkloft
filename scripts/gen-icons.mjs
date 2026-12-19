#!/usr/bin/env node
// 로고 SVG 에서 데스크톱 앱 아이콘, macOS 메뉴 막대 아이콘, README 로고를 만든다. 원본 SVG 를 바꾸면 돌려 함께 커밋한다.
//
//   mise exec -- node scripts/gen-icons.mjs
//
// `iconutil` 을 쓰므로 macOS 에서만 돈다. Android 런처 아이콘은 벡터 자원이라 여기서 만들지 않는다
// (apps/android/app/src/main/res/drawable/ic_launcher_foreground.xml).

import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const UI = join(ROOT, "apps/desktop/ui");
const ICONS = join(ROOT, "apps/desktop/src-tauri/icons");
const README_LOGO = join(ROOT, "docs/manual/images/logo.png");

const APP_ICON = join(ICONS, "source/app-icon.svg");
const APP_ICON_MACOS = join(ICONS, "source/app-icon-macos.svg");
const TRAY_TEMPLATE = join(ICONS, "source/tray-template.svg");
/** 작은 크기 전용 마크. 설정 창이 그대로 쓰는 파일이라 UI 쪽에 한 벌만 둔다. */
const FAVICON = join(UI, "public/favicon.svg");

/** 이 크기까지는 작은 크기 전용 마크로 그린다. */
const SMALL_MAX = 32;
const ICO_SIZES = [16, 24, 32, 48, 64, 256];
/**
 * macOS .iconset 의 칸과 픽셀 크기. 1x 16·32pt 칸은 일부러 뺀다: 그 칸이 있으면 macOS 27 이 여백과 상관없이 모양이
 * 다른 아이콘으로 보고 회색 판 위에 얹는다. 없으면 큰 칸을 줄여 판 없이 그린다. 다시 보려면 이 .icns 를 넣은 번들을
 * `NSWorkspace.icon(forFile:)` 로 16·32pt, 1x·2x 로 그린다.
 */
const ICNS_CELLS = {
  "16x16@2x": 32,
  "32x32@2x": 64,
  "128x128": 128,
  "128x128@2x": 256,
  "256x256": 256,
  "256x256@2x": 512,
  "512x512": 512,
  "512x512@2x": 1024,
};

/** PNG 들을 담은 .ico. `tauri icon` 은 원본을 하나만 받아 작은 칸에 다른 그림을 넣지 못한다. */
function ico(images) {
  const header = Buffer.alloc(6 + 16 * images.length);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(images.length, 4);
  let offset = header.length;
  images.forEach(({ size, png }, i) => {
    const at = 6 + 16 * i;
    // 한 바이트 칸이라 256 은 0 으로 적는다.
    header.writeUInt8(size % 256, at);
    header.writeUInt8(size % 256, at + 1);
    header.writeUInt16LE(1, at + 4);
    header.writeUInt16LE(32, at + 6);
    header.writeUInt32LE(png.length, at + 8);
    header.writeUInt32LE(offset, at + 12);
    offset += png.length;
  });
  return Buffer.concat([header, ...images.map(({ png }) => png)]);
}

/** 작은 크기 전용 마크를 app-icon-macos.svg 와 같은 여백(1024 안의 824 판)에 넣는다. 꽉 채우면 위의 회색 판이 생긴다. */
function macFrame(svg) {
  const inner = /^<svg[^>]*viewBox="0 0 96 96"[^>]*>(.*)<\/svg>\s*$/s.exec(svg)?.[1];
  if (inner === undefined) throw new Error("favicon.svg is not a single 96x96 <svg>");
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><g transform="translate(100 100) scale(${824 / 96})">${inner}</g></svg>`;
}

const temp = mkdtempSync(join(tmpdir(), "talkloft-icons-"));
try {
  /** `svg` 를 크기마다 그리고, 크기를 주면 그 PNG 의 경로를 돌려주는 함수를 낸다. */
  const draw = (svg, sizes) => {
    const out = mkdtempSync(join(temp, "png-"));
    const sizeArgs = sizes.flatMap((size) => ["-p", String(size)]);
    execFileSync("pnpm", ["exec", "tauri", "icon", svg, "-o", out, ...sizeArgs], {
      cwd: UI,
      stdio: ["ignore", "ignore", "inherit"],
    });
    return (size) => join(out, `${size}x${size}.png`);
  };

  const small = draw(FAVICON, [16, 24, 32]);
  const full = draw(APP_ICON, [48, 64, 128, 256]);
  const pick = (size) => (size <= SMALL_MAX ? small(size) : full(size));
  copyFileSync(pick(32), join(ICONS, "32x32.png"));
  copyFileSync(pick(128), join(ICONS, "128x128.png"));
  copyFileSync(pick(256), join(ICONS, "128x128@2x.png"));
  writeFileSync(join(ICONS, "icon.ico"), ico(ICO_SIZES.map((size) => ({ size, png: readFileSync(pick(size)) }))));

  // 메뉴 막대 아이콘은 18pt 로 그려진다(tray-icon 크레이트). 레티나용으로 두 배다.
  copyFileSync(draw(TRAY_TEMPLATE, [36])(36), join(ICONS, "tray-template.png"));

  mkdirSync(dirname(README_LOGO), { recursive: true });
  copyFileSync(full(256), README_LOGO);

  const framed = join(temp, "favicon-macos.svg");
  writeFileSync(framed, macFrame(readFileSync(FAVICON, "utf8")));
  const macSmall = draw(framed, [32]);
  const mac = draw(APP_ICON_MACOS, [64, 128, 256, 512, 1024]);
  const iconset = join(temp, "icon.iconset");
  mkdirSync(iconset);
  for (const [cell, size] of Object.entries(ICNS_CELLS)) {
    copyFileSync(size <= SMALL_MAX ? macSmall(size) : mac(size), join(iconset, `icon_${cell}.png`));
  }
  execFileSync("iconutil", ["-c", "icns", iconset, "-o", join(ICONS, "icon.icns")]);
} finally {
  rmSync(temp, { recursive: true, force: true });
}
