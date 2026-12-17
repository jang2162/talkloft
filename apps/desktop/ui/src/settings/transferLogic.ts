import type { ImportPreview } from "../bindings";

/**
 * 「가져오기」 칸의 상태(config.md 「YAML 가져오기·내보내기」 6: 쓰기 전에 미리보기를 보이고 확인하면 쓴다). 미리보기의 토큰은
 * 셸이 고를 때의 방식(바꾸기·합치기)으로 만든 쓰기 하나에 묶여 있어 적용은 토큰만 보낸다. 그래서 방식을 바꾸면 미리보기를
 * 토큰째 버린다 — 남겨 두면 화면은 「합치기」인데 「바꾸기」로 만든 토큰이 적용된다. 다시 만들려면 파일을 다시 골라야
 * 한다(셸이 고른 경로를 기억하지 않는다). `repick` 은 그때 다시 열 고르기(파일·폴더)다.
 */
export type ImportState = {
  merge: boolean;
  preview: { data: ImportPreview; merge: boolean; folder: boolean } | null;
  repick: { folder: boolean } | null;
};

export const importStart: ImportState = { merge: false, preview: null, repick: null };

/** 방식 단추. 같은 방식이면 그대로, 다르면 미리보기를 버리고 다시 고르게 한다. */
export function importModeChanged(state: ImportState, merge: boolean): ImportState {
  if (state.merge === merge) return state;
  return { merge, preview: null, repick: state.preview ? { folder: state.preview.folder } : state.repick };
}

/** 셸이 미리보기를 돌려줌. 그 사이 방식이 바뀌었으면(고르는 동안 단추를 누름) 버리고 다시 고르게 한다. */
export function importPrepared(state: ImportState, data: ImportPreview, merge: boolean, folder: boolean): ImportState {
  if (state.merge !== merge) return { ...state, preview: null, repick: { folder } };
  return { ...state, preview: { data, merge, folder }, repick: null };
}

/** 미리보기를 닫음(고르기 시작, 취소, 적용 뒤). */
export function importCleared(state: ImportState): ImportState {
  return { ...state, preview: null, repick: null };
}

/** 적용에 보낼 토큰. 보이는 방식과 미리보기를 만든 방식이 같을 때만 있다. */
export function importToken(state: ImportState): number | null {
  return state.preview && state.preview.merge === state.merge ? state.preview.data.token : null;
}
