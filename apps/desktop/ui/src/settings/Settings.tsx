import { useEffect, useState } from "react";
import { commands, events } from "../bindings";
import { Editor } from "./Editor";
import { History } from "./History";
import { Onboarding } from "./Onboarding";
import { go, ReadinessList, useReadiness } from "./shared";
import { Troubleshoot } from "./Troubleshoot";

/** 설정 창 경로. src-tauri `events::route` 와 같은 모양이다. */
function useRoute(): string {
  const read = () => window.location.hash.replace(/^#/, "") || "/";
  const [route, setRoute] = useState(read);
  useEffect(() => {
    const onHash = () => setRoute(read());
    window.addEventListener("hashchange", onHash);
    const off = events.navigate.listen((e) => {
      window.location.hash = e.payload.route;
    });
    return () => {
      window.removeEventListener("hashchange", onHash);
      void off.then((f) => f());
    };
  }, []);
  return route;
}

export function Settings() {
  const route = useRoute();
  const [startupError, setStartupError] = useState<string | null>(null);

  useEffect(() => {
    void commands.startupError().then(setStartupError);
  }, []);

  if (startupError) {
    return (
      <main>
        <h1>Talkloft 를 시작하지 못했어요</h1>
        <pre className="error">{startupError}</pre>
        <p>설정 파일을 고친 뒤 앱을 다시 시작하세요.</p>
        <button onClick={() => void commands.restartApp()}>앱 다시 시작</button>
      </main>
    );
  }

  const [section, ...rest] = route.split("/").filter(Boolean);
  return (
    <main>
      <nav>
        <a href="#/">일반</a>
        <a href="#/history">기록</a>
        <a href="#/onboarding/intro">설정 도우미</a>
      </nav>
      {section === "onboarding" ? (
        <Onboarding step={rest[0]} />
      ) : section === "history" ? (
        <History />
      ) : section === "edit" && rest[0] ? (
        <Editor id={rest[0]} source={rest[1] === "fix_last" ? "fix_last" : "history_edit"} />
      ) : (
        <Home />
      )}
    </main>
  );
}

function Home() {
  const readiness = useReadiness();
  const [reload, setReload] = useState<{ applied: boolean; messages: string[] } | null>(null);
  return (
    <section>
      <h1>일반</h1>
      <ReadinessList readiness={readiness} />
      <h2>설정 파일</h2>
      <p>설정은 파일로 고쳐요. 저장하면 2초 안에 다시 읽어요.</p>
      <div className="row">
        <button onClick={() => void commands.openConfigFolder()}>설정 폴더 열기</button>
        <button
          onClick={() =>
            void commands.reloadConfig().then((r) => {
              if (r.status === "ok") setReload(r.data);
            })
          }
        >
          다시 읽기
        </button>
        <button
          onClick={() =>
            void commands.restartOnboarding().then(() => go("/onboarding/intro"))
          }
        >
          설정 도우미 다시 실행
        </button>
      </div>
      {reload?.applied && <p>적용했어요.</p>}
      {reload && reload.messages.length > 0 && (
        <pre className={reload.applied ? "warn" : "error"}>{reload.messages.join("\n")}</pre>
      )}
      <Troubleshoot />
    </section>
  );
}

