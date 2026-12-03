import { useEffect, useState } from "react";
import { type AboutView, commands, type NoticeId } from "../bindings";
import { commandErrorText } from "../format";
import { t } from "../i18n/index.ts";
import { ErrorState, Header, Loading } from "./shared";
import { Group, Row } from "./ui";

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
      {view ? <AboutBody view={view} /> : <Loading />}
    </section>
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
