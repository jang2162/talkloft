import { useCallback, useEffect, useState } from "react";
import { commands, events, type CommandError, type Saved, type ScreenEdit, type ScreenView } from "../bindings";
import { fromResult, type Load } from "./logic";
import { savedMessage } from "./screen";
import { Badge } from "./shared";

export type SaveResult = Saved | { status: "error"; error: CommandError };

/**
 * 칸을 저장해 화면 값이 바뀌었다는 창 안 알림. 저장은 `config-reloaded` 를 내지 않으므로, 내비 아래 녹음 단축키처럼 다른
 * 화면이 같은 값을 보이는 자리는 이것을 듣는다. `detail` 은 저장 뒤의 `ScreenView`.
 */
export const SCREEN_SAVED = "talkloft:screen-saved";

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
    if (result.status === "saved") {
      setLoad({ state: "ready", data: result.view });
      window.dispatchEvent(new CustomEvent(SCREEN_SAVED, { detail: result.view }));
    }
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

/** 앱 기본값을 쓰는 칸의 표시. 저장된 값이면 아무것도 없다. */
export function DefaultBadge({ origin }: { origin: "default" | "stored" }) {
  return origin === "default" ? <Badge tone="info">기본값</Badge> : null;
}
