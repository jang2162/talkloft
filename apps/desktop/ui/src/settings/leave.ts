// 화면을 떠나기 전에 물을 자리(D-69: 플레이그라운드에 실험 값이 있으면 버릴지 묻는다). 설정 창의 라우터(`Settings.tsx`
// 「useRoute」)가 주소가 바뀔 때마다 묻는다. 한 번에 한 화면만 건다.

/** `true` 를 돌려주면 이동을 멈춘다. 사람이 버리기로 하면 그 화면이 `go()` 를 부른다. */
export type LeaveGuard = (targetHash: string, go: () => void) => boolean;

let guard: LeaveGuard | null = null;

export function setLeaveGuard(next: LeaveGuard | null) {
  guard = next;
}

/** 지금 건 화면이 이 이동을 멈추는가. `go` 는 멈춘 이동을 이어 간다(물음 없이). */
export function holdLeave(targetHash: string, go: () => void): boolean {
  return guard ? guard(targetHash, go) : false;
}

/**
 * 멈춘 이동을 되돌리는 방향. 설정 창 라우터는 기록 항목마다 순번(`history.state.idx`)을 찍는다. 순번이 없는 항목은 방금
 * 새로 쌓인 것(링크·`location.hash`)이라 뒤로(-1) 한 칸, 뒤로 가기로 온 것(순번이 지금보다 작음)은 앞으로(+1), 앞으로 가기로
 * 온 것은 뒤로 간다. 주소를 덮어쓰지 않으므로 기록에 같은 주소가 두 번 남지 않는다.
 */
export function undoStep(currentIdx: number, targetIdx: number | null): -1 | 1 {
  if (targetIdx == null) return -1;
  return targetIdx < currentIdx ? 1 : -1;
}
