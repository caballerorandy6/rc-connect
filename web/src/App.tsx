import { type MouseEvent, useCallback, useEffect, useState } from "react";
import { Access, type Session } from "./Access";
import { Caller } from "./Caller";
import { api, type Schemas } from "./client";
import { DemoControls } from "./DemoControls";
import { type Locale, messages } from "./i18n";
import { Phone } from "./Phone";

const LOCALE_KEY = "rc-connect.locale";
/** Avisa a las demás pestañas de que alguien entró o salió. */
const sessions = new BroadcastChannel("rc-connect.session");

export function App() {
  const [locale, setLocale] = useState<Locale>(() =>
    localStorage.getItem(LOCALE_KEY) === "en" ? "en" : "es",
  );
  const [path, setPath] = useState(window.location.pathname);
  const [me, setMe] = useState<Session>();
  const [failed, setFailed] = useState(false);
  const [demo, setDemo] = useState<Schemas["DemoPeople"] | null>(null);
  const [callsEnded, setCallsEnded] = useState(0);
  const [inCall, setInCall] = useState(false);
  const t = messages[locale];
  const title = path === "/demo" ? t.title : path === "/paciente" ? t.callerTitle : null;

  useEffect(() => {
    document.documentElement.lang = locale;
    document.title = title ? `${title} · RC Connect` : "RC Connect";
    localStorage.setItem(LOCALE_KEY, locale);
  }, [locale, title]);

  const load = useCallback(async () => {
    setFailed(false);
    try {
      const { data, response } = await api.GET("/api/me");
      if (data) setMe(data);
      else if (response.status === 401) setMe(null);
      else setFailed(true);
    } catch {
      setFailed(true);
    }
  }, []);

  /** Comprueba si la sesión sigue siendo la misma, sin molestar si falla la conexión. */
  const check = useCallback(async () => {
    const { data, response } = await api.GET("/api/me").catch(() => ({ data: undefined, response: undefined }));
    if (data) setMe((now) => (now?.email === data.email ? now : data));
    else if (response?.status === 401) setMe(null);
  }, []);

  useEffect(() => {
    const look = () => document.visibilityState === "visible" && void check();
    sessions.addEventListener("message", check);
    document.addEventListener("visibilitychange", look);
    return () => {
      sessions.removeEventListener("message", check);
      document.removeEventListener("visibilitychange", look);
    };
  }, [check]);

  useEffect(() => {
    void load();
    // Fuera del modo demo esta lista no existe: ni personas de ejemplo ni controles.
    api.GET("/api/demo/people").then(
      ({ data }) => setDemo(data ?? null),
      () => setDemo(null),
    );
    const back = () => setPath(window.location.pathname);
    window.addEventListener("popstate", back);
    return () => window.removeEventListener("popstate", back);
  }, [load]);

  // Sin recargar la página: una llamada en curso se cortaría.
  function go(event: MouseEvent<HTMLAnchorElement>) {
    if (event.metaKey || event.ctrlKey || event.shiftKey) return;
    event.preventDefault();
    const next = event.currentTarget.pathname;
    window.history.pushState(null, "", next);
    setPath(next);
    window.scrollTo(0, 0);
  }

  return (
    <>
      <header className="bar">
        <a className="brand" href="/" onClick={go}>
          RC Connect
        </a>
        {demo && (
          <nav aria-label={t.demoNav}>
            <a href="/demo" aria-current={path === "/demo" ? "page" : undefined} onClick={go}>
              {t.title}
            </a>
            <a href="/paciente" target="_blank" rel="noopener">
              {t.callerTitle}
            </a>
          </nav>
        )}
        <div className="languages" role="group" aria-label={t.language}>
          {(["es", "en"] as const).map((option) => (
            <button
              key={option}
              type="button"
              lang={option}
              aria-pressed={locale === option}
              onClick={() => setLocale(option)}
            >
              {option === "es" ? "Español" : "English"}
            </button>
          ))}
        </div>
      </header>
      {me && path !== "/paciente" && (
        <Phone key={me.email} locale={locale} onCallEnd={() => setCallsEnded((count) => count + 1)} onCallChange={setInCall} />
      )}
      <main>
        {path === "/demo" ? (
          <DemoControls locale={locale} />
        ) : path === "/paciente" ? (
          <Caller locale={locale} />
        ) : (
          <Access
            locale={locale}
            me={me}
            failed={failed}
            demo={demo}
            callsEnded={callsEnded}
            inCall={inCall}
            load={load}
            onSessionLost={check}
            onSignedIn={async () => {
              await load();
              sessions.postMessage("");
            }}
            onSignedOut={() => {
              setMe(null);
              sessions.postMessage("");
            }}
          />
        )}
      </main>
    </>
  );
}
