import { useEffect, useState } from "react";
import { type AboutView, commands, events, type NoticeId, type UpdateView } from "../bindings";
import { commandErrorText } from "../format";
import { t } from "../i18n/index.ts";
import { savedMessage } from "./screen";
import { ErrorState, Header, Loading } from "./shared";
import { Group, Row, Switch } from "./ui";
import { checkDisabled, lastCheckedText, restartPrompt, updateStatus } from "./updateLogic";

/**
 * 「정보」(distribution.md 「라이선스 고지」): 앱 판과, 번들에 실린 라이선스 고지. 고지는 크므로(수백 KB) 「보기」를
 * 누를 때만 읽어 줄 아래에 펼친다.
 */
export function About() {
  const text = t().about;
  const [view, setView] = useState<AboutView | null>(null);
  useEffect(() => {
    void commands.aboutView().then(setView);
  }, []);
  return (
    <section>
      <Header title={text.title}>{text.intro}</Header>
      <Updates />
      {view ? <AboutBody view={view} /> : <Loading />}
    </section>
  );
}

/**
 * 업데이트 상태를 읽고, 셸이 바뀌었다고 알리거나(`updateChanged`) 받아쓰기 상태가 바뀌면(재시작을 물어도 되는지) 다시
 * 읽는다. 앱이 업데이터 없이 떴으면(설정을 읽지 못함 등) `null` 이다.
 */
export function useUpdateView(): [UpdateView | null, () => void] {
  const [view, setView] = useState<UpdateView | null>(null);
  const read = () => void commands.updateStatus().then((r) => setView(r.status === "ok" ? r.data : null));
  useEffect(() => {
    read();
    const offs = [
      events.updateChanged.listen(read),
      events.pillState.listen(read),
      events.previewPanelState.listen(read),
      events.dictationFinished.listen(read),
      events.configReloaded.listen(read),
    ];
    return () => offs.forEach((off) => void off.then((f) => f()));
  }, []);
  return [view, read];
}

/** 「업데이트」 묶음(distribution.md 「자동 업데이트」): 지금 판·마지막 확인·확인 단추·자동 확인·재시작. */
function Updates() {
  const [view, read] = useUpdateView();
  if (!view) return null;
  return <UpdatesBody view={view} onChanged={read} />;
}

export function UpdatesBody({ view, onChanged }: { view: UpdateView; onChanged: () => void }) {
  const text = t().about.update;
  const [error, setError] = useState<string | null>(null);
  const status = updateStatus(view.phase);
  const prompt = restartPrompt(view);
  const check = () => {
    setError(null);
    void commands.updateCheck().then((r) => (r.status === "ok" ? onChanged() : setError(commandErrorText(r.error))));
  };
  const toggle = (on: boolean) => {
    setError(null);
    void commands.saveSetting({ kind: "set_auto_update_check", on }).then((r) => {
      const shown = savedMessage(r.status === "ok" ? r.data : r);
      if (shown.tone === "error") setError(shown.text);
      onChanged();
    });
  };
  const restart = () => {
    setError(null);
    void commands.updateRestart().then((r) => {
      if (r.status === "error") {
        setError(commandErrorText(r.error));
        onChanged();
      }
    });
  };
  return (
    <Group title={text.title}>
      <Row label={text.current}>
        <strong>{view.current_version}</strong>
      </Row>
      <Row
        label={text.lastChecked}
        hint={lastCheckedText(view.last_checked_ms)}
        below={
          <>
            <p className={`tone-text tone-${status.tone}`} role={status.tone === "error" ? "alert" : "status"}>
              {status.text}
            </p>
            {prompt === "waiting" && <p className="hint">{text.restartWaiting}</p>}
            {error && (
              <p className="tone-text tone-error" role="alert">
                {error}
              </p>
            )}
          </>
        }
      >
        {prompt === "offer" ? (
          <button type="button" onClick={restart}>
            {text.restart}
          </button>
        ) : (
          <button type="button" className="secondary" disabled={checkDisabled(view.phase)} onClick={check}>
            {view.phase.kind === "checking" ? text.checking : text.check}
          </button>
        )}
      </Row>
      <Row label={text.auto} hint={view.auto_check ? text.autoHint : `${text.autoHint} ${text.manualHint}`}>
        <Switch label={text.auto} checked={view.auto_check} onChange={toggle} />
      </Row>
    </Group>
  );
}

/** 판 줄과 고지 목록(시험이 값을 넣어 그린다). */
export function AboutBody({ view }: { view: AboutView }) {
  const text = t().about;
  return (
    <>
      <p>
        <strong>{text.version(view.version)}</strong> · {text.appLicense}
      </p>
      <Group title={text.licensesTitle}>
        {view.notices.map((id) => (
          <NoticeRow key={id} id={id} />
        ))}
      </Group>
    </>
  );
}

type Body = { state: "closed" } | { state: "loading" } | { state: "open"; text: string } | { state: "error"; message: string };

function NoticeRow({ id }: { id: NoticeId }) {
  const text = t().about;
  const [body, setBody] = useState<Body>({ state: "closed" });
  const open = () => {
    setBody({ state: "loading" });
    void commands.licenseNotice(id).then((r) =>
      setBody(r.status === "ok" ? { state: "open", text: r.data } : { state: "error", message: commandErrorText(r.error) }),
    );
  };
  const shown = body.state !== "closed";
  return (
    <Row
      label={text.notices[id].name}
      hint={text.notices[id].detail}
      below={
        body.state === "loading" ? (
          <Loading label={text.loading} />
        ) : body.state === "error" ? (
          <ErrorState message={body.message} onRetry={open} />
        ) : body.state === "open" ? (
          <pre className="notice-text" tabIndex={0}>
            {body.text}
          </pre>
        ) : null
      }
    >
      <button type="button" className="secondary" aria-expanded={shown} onClick={() => (shown ? setBody({ state: "closed" }) : open())}>
        {shown ? text.hide : text.show}
      </button>
    </Row>
  );
}
