type Box = { left: number; top: number; right: number; bottom: number };

const GAP = 6;
const EDGE = 8;

/**
 * 선택한 글 옆에 띄울 것의 자리. 선택 바로 아래, 자리가 없으면 위, 둘 다 없으면(선택이 칸을 거의 채움) 칸의 아래 끝이다.
 * `area` 밖으로 나가지 않고, 선택이 그 안에 보이지 않으면 `null`. 좌표는 모두 같은 기준이다.
 */
export function placeBar(
  selection: Box,
  area: Box,
  bar: { width: number; height: number },
): { left: number; top: number; above: boolean } | null {
  if (selection.bottom <= area.top || selection.top >= area.bottom) return null;
  const center = (selection.left + selection.right) / 2 - bar.width / 2;
  const left = Math.max(area.left + EDGE, Math.min(center, area.right - EDGE - bar.width));
  const below = selection.bottom + GAP;
  if (below + bar.height <= area.bottom) return { left, top: below, above: false };
  const above = selection.top - GAP - bar.height;
  if (above >= area.top) return { left, top: above, above: true };
  return { left, top: Math.max(area.top, area.bottom - GAP - bar.height), above: false };
}
