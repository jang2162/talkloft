/** 문장 안 차이의 한 토막(D-68): 그대로 둔 말, 지운 말(취소선), 넣은 말(초록 바탕). */
export type DiffPart = { kind: "same" | "del" | "ins"; text: string };

/** 낱말 비교를 이 칸 수(원문 단위 수 × 결과 단위 수)까지만 한다. 넘으면 앞뒤 공통 부분만 남기고 가운데를 통째로 바꾼다. */
const DIFF_MAX_CELLS = 160_000;

/**
 * 원문(LLM 입력)에서 정리 결과로의 차이.
 *
 * 비교 단위는 영문·숫자 낱말 하나(「rebase」를 반으로 가르지 않게)와 그 밖의 글자 하나(한글 음절, 공백, 문장부호)다.
 * 한국어는 띄어쓰기가 낱말 경계가 아니라(「main 에」→「main에」, 「깃헙에」→「GitHub에」) 공백으로 낱말을 나누면 조사까지
 * 통째로 바뀐 것으로 보인다. 글자 단위로 맞춘 뒤, 바뀐 곳 사이에 낀 짧은 공통 조각(공백뿐이거나 한 글자)은 바뀐 곳에 합친다
 * — 그대로 두면 「부탁드~~릴게~~려요~~.~~」처럼 흩어져 읽기 어렵다.
 */
export function wordDiff(original: string, text: string): DiffPart[] {
  const a = diffUnits(original);
  const b = diffUnits(text);
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let end = 0;
  while (end < a.length - start && end < b.length - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  const midA = a.slice(start, a.length - end);
  const midB = b.slice(start, b.length - end);
  const blocks: Block[] = [];
  push(blocks, { same: a.slice(0, start).join("") });
  for (const block of (midA.length + 1) * (midB.length + 1) > DIFF_MAX_CELLS ? replaceAll(midA, midB) : lcsBlocks(midA, midB)) {
    push(blocks, block);
  }
  push(blocks, { same: a.slice(a.length - end).join("") });
  return toParts(absorbShortSames(blocks));
}

type Block = { same: string } | { del: string; ins: string };

function diffUnits(text: string): string[] {
  return text.match(/[A-Za-z0-9]+|[\s\S]/gu) ?? [];
}

function replaceAll(a: string[], b: string[]): Block[] {
  return [{ del: a.join(""), ins: b.join("") }];
}

/** 최장 공통 부분열로 맞춘다. 같은 길이면 앞에서 맞추는 쪽을 고른다(「스테이징은 ~~그 ~~오늘」). */
function lcsBlocks(a: string[], b: string[]): Block[] {
  const w = b.length + 1;
  const table = new Uint32Array((a.length + 1) * w);
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      table[i * w + j] =
        a[i] === b[j] ? table[(i + 1) * w + j + 1] + 1 : Math.max(table[(i + 1) * w + j], table[i * w + j + 1]);
    }
  }
  const blocks: Block[] = [];
  let i = 0;
  let j = 0;
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && a[i] === b[j]) {
      push(blocks, { same: a[i] });
      i++;
      j++;
    } else if (j >= b.length || (i < a.length && table[(i + 1) * w + j] >= table[i * w + j + 1])) {
      push(blocks, { del: a[i], ins: "" });
      i++;
    } else {
      push(blocks, { del: "", ins: b[j] });
      j++;
    }
  }
  return blocks;
}

/** 같은 종류의 이웃 토막은 합친다. 빈 토막은 버린다. */
function push(blocks: Block[], block: Block) {
  if ("same" in block ? block.same === "" : block.del === "" && block.ins === "") return;
  const last = blocks[blocks.length - 1];
  if (last && "same" in last && "same" in block) last.same += block.same;
  else if (last && "del" in last && "del" in block) {
    last.del += block.del;
    last.ins += block.ins;
  } else blocks.push({ ...block });
}

function absorbShortSames(blocks: Block[]): Block[] {
  const out: Block[] = [];
  for (let k = 0; k < blocks.length; k++) {
    const block = blocks[k];
    const prev = out[out.length - 1];
    const next = blocks[k + 1];
    if ("same" in block && prev && "del" in prev && next && "del" in next && isShort(block.same)) {
      prev.del += block.same + next.del;
      prev.ins += block.same + next.ins;
      k++;
      continue;
    }
    push(out, block);
  }
  return out;
}

/**
 * 바뀐 곳 사이에 끼면 합칠 공통 조각: 공백뿐이거나 글자 하나. 영문 낱말은 비교 단위로는 하나지만 합치지 않는다 — 합치면
 * 정리가 손대지 않은 「rebase」가 지우고 다시 넣은 것으로 보인다.
 */
function isShort(same: string): boolean {
  return /^\s+$/u.test(same) || [...same].length === 1;
}

function toParts(blocks: Block[]): DiffPart[] {
  const parts: DiffPart[] = [];
  for (const block of blocks) {
    if ("same" in block) parts.push({ kind: "same", text: block.same });
    else {
      if (block.del) parts.push({ kind: "del", text: block.del });
      if (block.ins) parts.push({ kind: "ins", text: block.ins });
    }
  }
  return parts;
}
