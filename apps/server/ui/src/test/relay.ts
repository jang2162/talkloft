// 릴레이 화면 시험이 함께 쓰는 값.
import type { RelayEntry, RelayView } from "../types.ts";

export function entry(
  id: string,
  settings: Record<string, unknown>,
  more: Partial<RelayEntry> = {},
): RelayEntry {
  return {
    id,
    settings,
    allow_cloud: false,
    key: "none",
    place: { host: "h", cloud: false, vendor: null, by_name: false },
    status: "up",
    ...more,
  };
}

export function view(more: Partial<RelayView> = {}): RelayView {
  return {
    revision: "r1",
    state: "ready",
    problems: [],
    editable: true,
    previous: { stt: ["old-stt"], llm: ["old-llm", "old-claude"] },
    stt: [
      entry("whisper-home", {
        type: "openai_compatible",
        base_url: "http://192.168.0.10:8080/v1",
        model: "whisper",
      }),
    ],
    llm: [
      entry(
        "ollama-home",
        { type: "openai_compatible", base_url: "http://192.168.0.10:11434/v1", model: "gemma" },
        { key: "saved" },
      ),
      entry(
        "claude",
        { type: "anthropic", model: "haiku" },
        {
          allow_cloud: true,
          key: "server",
          status: "unchecked",
          place: { host: "api.anthropic.com", cloud: true, vendor: "anthropic", by_name: true },
        },
      ),
    ],
    ...more,
  };
}
