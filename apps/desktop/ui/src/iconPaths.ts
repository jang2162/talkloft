// 세 창(설정·녹음 알약·미리보기 패널)의 SVG 아이콘 한 벌(D-68 「아이콘은 SVG 한 벌로 맞춘다」). 모양은 시안
// (docs/superpowers/specs/2026-11-23-ui-redesign-mockup.html 의 `<symbol>`)의 24×24 선 그림 그대로다.
// 글자 아이콘(ⓘ ⚠ ↑ ↓ × ✓)과 이모지를 아이콘 자리에 쓰지 않으려고 둔다. 그리는 것은 `Icon.tsx` 의 `Icon`.

export type IconShape =
  | { path: string }
  | { circle: [cx: number, cy: number, r: number] }
  | { rect: [x: number, y: number, w: number, h: number, rx: number] };

export const ICONS = {
  home: [{ path: "M3 10.5 12 3l9 7.5V20a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z" }],
  sliders: [
    { path: "M4 6h9M17 6h3M4 12h3M11 12h9M4 18h11M19 18h1" },
    { circle: [15, 6, 2] },
    { circle: [9, 12, 2] },
    { circle: [17, 18, 2] },
  ],
  book: [{ path: "M5 4h11a3 3 0 0 1 3 3v13H8a3 3 0 0 1-3-3zM5 17a3 3 0 0 1 3-3h11" }],
  users: [{ circle: [9, 8, 3.2] }, { path: "M3 20a6 6 0 0 1 12 0M16 4.5a3 3 0 0 1 0 6M18 14a5 5 0 0 1 3 6" }],
  key: [{ circle: [8, 15, 4] }, { path: "m11 12 9-9M17 6l3 3M14.5 8.5l2 2" }],
  swap: [{ path: "M7 4 3 8l4 4M3 8h14M17 20l4-4-4-4M21 16H7" }],
  clock: [{ circle: [12, 12, 9] }, { path: "M12 7v5l3 2" }],
  chart: [{ path: "M5 20V11M11 20V5M17 20v-6M3 20h18" }],
  wrench: [{ path: "M14.7 6.3a4 4 0 0 0-5.4 5.4L3 18l3 3 6.3-6.3a4 4 0 0 0 5.4-5.4l-2.5 2.5-2.8-.7-.7-2.8z" }],
  mic: [{ rect: [9, 3, 6, 11, 3] }, { path: "M5 11a7 7 0 0 0 14 0M12 18v3" }],
  search: [{ circle: [11, 11, 7] }, { path: "m20 20-4-4" }],
  plus: [{ path: "M12 5v14M5 12h14" }],
  more: [{ circle: [5, 12, 1.2] }, { circle: [12, 12, 1.2] }, { circle: [19, 12, 1.2] }],
  grip: [
    { circle: [9, 6, 1] },
    { circle: [15, 6, 1] },
    { circle: [9, 12, 1] },
    { circle: [15, 12, 1] },
    { circle: [9, 18, 1] },
    { circle: [15, 18, 1] },
  ],
  check: [{ path: "m5 12 5 5 9-10" }],
  reset: [{ path: "M4 12a8 8 0 1 0 2.3-5.6M4 4v4h4" }],
  // 「릴레이」: 서버 두 칸.
  relay: [{ path: "M4 5h16v5H4zM4 14h16v5H4zM8 7.5h.01M8 16.5h.01" }],
  chev: [{ path: "m9 6 6 6-6 6" }],
  copy: [{ rect: [8, 8, 12, 12, 2] }, { path: "M16 8V5a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h3" }],
  pen: [{ path: "M4 20h4L19 9l-4-4L4 16z" }],
  alert: [{ path: "M12 4 2.5 20h19zM12 10v4M12 17v.5" }],
  spark: [{ path: "M12 3c.6 4.2 2.8 6.4 7 7-4.2.6-6.4 2.8-7 7-.6-4.2-2.8-6.4-7-7 4.2-.6 6.4-2.8 7-7z" }],
  info: [{ circle: [12, 12, 9] }, { path: "M12 11v6M12 7.5v.5" }],
  x: [{ path: "M6 6l12 12M18 6 6 18" }],
  clip: [{ rect: [6, 4, 12, 17, 2] }, { path: "M9 4V3h6v1" }],
  app: [{ rect: [4, 4, 16, 16, 4] }],
  /* 플레이그라운드(D-69): 실험 플라스크. */
  flask: [{ path: "M9 3h6M10 3v6L4.5 18.5A1.7 1.7 0 0 0 6 21h12a1.7 1.7 0 0 0 1.5-2.5L14 9V3M7 15h10" }],
  /* 플레이그라운드 「녹음해서 돌리기」(시안 2026-11-23-playground-mockup.html 「1.」): 채운 동그라미. 채우기는 부르는 쪽 CSS. */
  record: [{ circle: [12, 12, 10] }],
} satisfies Record<string, IconShape[]>;

export type IconName = keyof typeof ICONS;
