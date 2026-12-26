import { Button, CodeBlock, Text } from "@develma/ui";
import { useEffect, useState } from "react";
import { type AboutView, commands, events, type NoticeId, type ScreenEdit, type UpdateView } from "../bindings";
import { commandErrorText } from "../format";
import { t } from "../i18n/index.ts";
import { loadNotices } from "./aboutLogic";
import { savedMessage } from "./screen";
import { ErrorState, Group, Header, Hint, Loading, Row, Split, Switch, ToneText } from "./uikit";
import { checkDisabled, lastCheckedText, restartPrompt, updateChannelOptions, updateStatus } from "./updateLogic";

/**
 * 「정보」(distribution.md 「라이선스 고지」): 앱 판과, 번들에 실린 라이선스 고지. 고지는 크므로(다섯 개 합쳐 약 740 KB) 「보기」를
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
      <Header title={text.title} />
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
  const save = (edit: ScreenEdit) => {
    setError(null);
    void commands.saveSetting(edit).then((r) => {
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
      <Row label={text.current}>{view.current_version}</Row>
      <Row
        label={text.lastChecked}
        hint={lastCheckedText(view.last_checked_ms)}
        below={
          <div className="kit-below">
            <ToneText tone={status.tone} live>
              {status.text}
            </ToneText>
            {prompt === "waiting" && <Hint>{text.restartWaiting}</Hint>}
            {error && (
              <ToneText tone="error" live>
                {error}
              </ToneText>
            )}
          </div>
        }
      >
        {prompt === "offer" ? (
          <Button onClick={restart}>{text.restart}</Button>
        ) : (
          <Button color="neutral" disabled={checkDisabled(view.phase)} onClick={check}>
            {view.phase.kind === "checking" ? text.checking : text.check}
          </Button>
        )}
      </Row>
      <Row label={text.auto} hint={text.autoHint}>
        <Switch hideLabel label={text.auto} checked={view.auto_check} onChange={(on) => save({ kind: "set_auto_update_check", on })} />
      </Row>
      <Row label={text.channel} hint={text.channelHint}>
        <Split
          label={text.channel}
          options={updateChannelOptions()}
          value={view.channel}
          onChange={(channel) => save({ kind: "set_update_channel", channel })}
        />
      </Row>
    </Group>
  );
}

/** 판 줄과 「오픈소스 라이선스」 줄(시험이 값을 넣어 그린다). */
export function AboutBody({ view }: { view: AboutView }) {
  const text = t().about;
  return (
    <>
      <Text as="p" weight="semibold" className="kit-top">
        {text.version(view.version)}
      </Text>
      <Group>
        <NoticesRow ids={view.notices} />
      </Group>
    </>
  );
}

export type NoticesBody =
  { state: "closed" } | { state: "loading" } | { state: "open"; text: string } | { state: "error"; message: string };

/** 「보기」를 누르면 고지 다섯 개를 한 번에 읽어 차례대로 한 칸에 펼친다(`loadNotices`). */
function NoticesRow({ ids }: { ids: NoticeId[] }) {
  const [body, setBody] = useState<NoticesBody>({ state: "closed" });
  const open = () => {
    setBody({ state: "loading" });
    void loadNotices(ids, commands.licenseNotice).then((r) =>
      setBody(r.status === "ok" ? { state: "open", text: r.text } : { state: "error", message: commandErrorText(r.error) }),
    );
  };
  return <NoticesRowView body={body} onOpen={open} onClose={() => setBody({ state: "closed" })} />;
}

/** `NoticesRow` 의 그리기. 훅이 없어 시험이 함수로 불러 요소 트리를 본다(「다시 시도」가 `onOpen` 에 이어지는지). */
export function NoticesRowView({ body, onOpen, onClose }: { body: NoticesBody; onOpen: () => void; onClose: () => void }) {
  const text = t().about;
  const shown = body.state !== "closed";
  return (
    <Row
      label={text.licenses}
      below={
        body.state === "loading" ? (
          <div className="kit-below">
            <Loading label={text.loading} />
          </div>
        ) : body.state === "error" ? (
          <div className="kit-below">
            <ErrorState message={body.message} onRetry={onOpen} />
          </div>
        ) : body.state === "open" ? (
          <CodeBlock className="notice-text" tabIndex={0}>
            {body.text}
          </CodeBlock>
        ) : null
      }
    >
      <Button color="neutral" aria-expanded={shown} onClick={shown ? onClose : onOpen}>
        {shown ? text.hide : text.show}
      </Button>
    </Row>
  );
}
