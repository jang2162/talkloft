import { useEffect, useState } from "react";
import { commands, type PackNoticeView, type ScreenEdit, type ScreenView } from "../bindings";
import { t } from "../i18n/index.ts";
import { importedLines, languageName, noticeLines, packOptions, primaryPack, toggleMixed } from "./languageLogic";
import { Badge } from "./shared";
import { Group, Row, RowNoteView, Switch } from "./ui";
import type { RowResults, SaveResult } from "./useScreen";

type Store = (field: string, edit: ScreenEdit) => Promise<SaveResult>;

/**
 * 기본 설정 「입력」의 받아쓰기 언어 묶음(D-76 작업 C, config.md 「1단계 설정 화면」의 언어 칸): 주 언어 팩(「받아쓰기 언어」),
 * 섞어 쓰는 언어, 언어 자동 감지(STT). 가져온 팩은 늘 「가져온 팩」으로 보이고 지울 수 있다. 앱을 올려 팩 판이 바뀌었으면 이
 * 실행 동안 알림을 위에 둔다.
 */
export function DictationLanguage({ view, store, results }: { view: ScreenView; store: Store; results: RowResults }) {
  const run = (field: string, edit: ScreenEdit) => void store(field, edit);
  const text = t().prefs;
  const d = text.dictation;
  const language = view.dictation;
  const pack = primaryPack(language);
  const [tooMany, setTooMany] = useState(false);
  return (
    <Group title={text.input.language}>
      <PackNotices />
      <Row
        label={text.input.dictationLanguage}
        hint={text.input.dictationLanguageHint}
        saved={results.saved("dictation_language")}
        note={results.note("dictation_language")}
        changed={{
          origin: language.origin,
          onReset: () => run("dictation_language", { kind: "reset", field: "dictation_language" }),
          field: text.input.dictationLanguage,
        }}
        below={
          pack && pack.origin === "imported" ? (
            <div className="row-below">
              {importedLines(pack).map((line) => (
                <small key={line} className="hint">
                  {line}
                </small>
              ))}
              <button
                type="button"
               
                onClick={() => run("dictation_language", { kind: "remove_language_pack", id: pack.id })}
              >
                {d.removeImported}
              </button>
              <small className="hint">{d.removedHint}</small>
            </div>
          ) : undefined
        }
      >
        {pack?.experimental && <Badge tone="warn">{d.experimental}</Badge>}
        {pack?.origin === "imported" && <Badge tone="info">{d.imported}</Badge>}
        <select
          aria-label={text.input.dictationLanguage}
          value={language.primary}
          onChange={(e) => run("dictation_language", { kind: "set_primary_pack", id: e.target.value })}
        >
          {packOptions(language).map((o) => (
            <option key={o.value} value={o.value}>
              {o.label}
            </option>
          ))}
        </select>
      </Row>
      <Row
        label={d.mixed}
        hint={pack && pack.mixed.length > 0 ? d.mixedHint(language.max_mixed) : d.mixedNone}
        saved={results.saved("mixed_languages")}
        note={
          tooMany
            ? { text: d.mixedTooMany(language.max_mixed), tone: "error", details: [] }
            : results.note("mixed_languages")
        }
      >
        <div className="check-list" role="group" aria-label={d.mixed}>
          {(pack?.mixed ?? []).map((code) => {
            const on = language.mixed.includes(code);
            const name = languageName(code, language.packs);
            return (
              <Switch
                key={code}
                label={name}
                checked={on}
                onChange={(next) => {
                  const codes = toggleMixed(language.mixed, code, next, language.max_mixed);
                  setTooMany(codes == null);
                  if (codes) run("mixed_languages", { kind: "set_mixed_languages", codes });
                }}
              />
            );
          })}
        </div>
      </Row>
      <Row
        label={d.autoDetect}
        hint={d.autoDetectHint}
        saved={results.saved("auto_detect")}
        note={
          results.note("auto_detect") ??
          (language.stt_fixed != null ? { text: d.sttFixed(language.stt_fixed), tone: "info", details: [] } : null)
        }
        changed={{
          origin: language.stt_origin,
          onReset: () => run("auto_detect", { kind: "reset", field: "language" }),
          field: d.autoDetect,
        }}
      >
        <Switch
          label={d.autoDetect}
          checked={language.auto_detect}
          onChange={(on) => run("auto_detect", { kind: "set_auto_detect", on })}
        />
      </Row>
    </Group>
  );
}

/** 이 실행에서 보일 팩 판 알림. 「확인」을 누르면 이 실행에서는 다시 보이지 않는다(다음 실행에도 보이지 않는다). */
function PackNotices() {
  const [notices, setNotices] = useState<PackNoticeView[]>([]);
  useEffect(() => {
    void commands.languagePackNotices().then((r) => {
      if (r.status === "ok") setNotices(r.data);
    });
  }, []);
  if (notices.length === 0) return null;
  const d = t().prefs.dictation;
  return (
    <div className="pack-notices" role="status" aria-label={d.noticeLabel}>
      {notices.map((notice) => {
        const { title, lines } = noticeLines(notice);
        return (
          <div key={notice.pack_id} className="row">
            <RowNoteView note={{ text: title, tone: "info", details: lines }} />
            <button
              type="button"
             
              onClick={() =>
                void commands
                  .dismissLanguagePackNotice(notice.pack_id)
                  .then(() => setNotices((all) => all.filter((n) => n.pack_id !== notice.pack_id)))
              }
            >
              {d.noticeDismiss}
            </button>
          </div>
        );
      })}
    </div>
  );
}
