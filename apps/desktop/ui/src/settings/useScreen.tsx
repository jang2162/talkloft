import { useCallback, useEffect, useState } from "react";
import { commands, events, type CommandError, type Saved, type ScreenEdit, type ScreenView } from "../bindings";
import { fromResult, type Load } from "./logic";
import { rowFeedback } from "./prefsLogic";
import { savedMessage } from "./screen";
import { t } from "../i18n/index.ts";
import type { NamedProfile } from "../i18n/profileName.ts";
import { Badge } from "./shared";

export type SaveResult = Saved | { status: "error"; error: CommandError };

/**
 * 설정 화면 값. 저장 결과의 값으로 바로 바꾸고, 다른 곳(CLI·가져오기)에서 바뀌면(`config-reloaded`) 다시 읽는다.
 * `save` 는 칸 하나를 쓰기 경로로 저장하고 그 결과를 돌려준다 — 결과 문구는 그 칸 옆에 둔다.
 */
export function useScreen() {
  const [load, setLoad] = useState<Load<ScreenView>>({ state: "loading" });
  const read = useCallback(() => {
    void commands.settingsScreen().then((r) => setLoad(fromResult(r)));
  }, []);
  useEffect(() => {
    read();
    const off = events.configReloaded.listen(() => read());
    return () => void off.then((f) => f());
  }, [read]);

  const apply = useCallback((result: SaveResult) => {
    if (result.status === "saved") setLoad({ state: "ready", data: result.view });
    return result;
  }, []);

  const save = useCallback(
    (edit: ScreenEdit): Promise<SaveResult> =>
      commands.saveSetting(edit).then((r) => apply(r.status === "ok" ? r.data : r)),
    [apply],
  );

  return { load, read, save, apply, setView: (view: ScreenView) => setLoad({ state: "ready", data: view }) };
}

/** 칸 하나의 저장 결과를 그 칸 옆에. 저장하지 않았으면 진단 줄(몫·키 경로)을 보인다. */
export function SaveNote({ result }: { result: SaveResult | null }) {
  if (!result) return null;
  const message = savedMessage(result);
  return (
    <div className={`save-note tone-text tone-${message.tone}`} role={message.tone === "error" ? "alert" : "status"}>
      <span>{message.text}</span>
      {message.details.length > 0 && <pre>{message.details.join("\n")}</pre>}
    </div>
  );
}

/** 칸마다 저장 결과를 따로 쥔다. 다른 칸을 저장하면 앞 칸의 결과는 지운다. */
export function useFieldResults() {
  const [results, setResults] = useState<{ field: string; result: SaveResult } | null>(null);
  return {
    of: (field: string) => (results?.field === field ? results.result : null),
    set: (field: string, result: SaveResult) => setResults({ field, result }),
    clear: () => setResults(null),
  };
}

/**
 * 새 틀(config.md 「설정 창의 틀」)의 칸별 결과: 저장되면 그 칸의 체크 표시(`saved` 가 새 값이 될 때마다 1.5초), 오류·경고는 그
 * 칸 아래에 고정(`note`). 결과는 마지막에 저장한 칸 하나만 쥔다 — 다른 칸을 저장하면 앞 칸의 고정 줄은 걷힌다.
 */
export function useRowResults() {
  const [last, setLast] = useState<{ field: string; result: SaveResult; n: number } | null>(null);
  const of = (field: string) => (last?.field === field ? last : null);
  return {
    set: (field: string, result: SaveResult) => setLast((prev) => ({ field, result, n: (prev?.n ?? 0) + 1 })),
    saved: (field: string) => {
      const hit = of(field);
      return hit && rowFeedback(hit.result).saved ? hit.n : null;
    },
    /** `profiles` 는 거절의 까닭이 프로필일 때 이름을 찾는 데 쓴다. */
    note: (field: string, profiles?: readonly NamedProfile[]) => {
      const hit = of(field);
      return hit ? rowFeedback(hit.result, profiles).note : null;
    },
  };
}

export type RowResults = ReturnType<typeof useRowResults>;

/** 앱 기본값을 쓰는 칸의 표시. 저장된 값이면 아무것도 없다. */
export function DefaultBadge({ origin }: { origin: "default" | "stored" }) {
  return origin === "default" ? <Badge tone="info">{t().common.defaultBadge}</Badge> : null;
}
