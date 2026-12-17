import { type MouseEvent, useCallback, useEffect, useRef, useState } from "react";
import { Access, roleText, type Session } from "./Access";
import { Caller } from "./Caller";
import { api, type Schemas } from "./client";
import { DemoControls } from "./DemoControls";
import { type Locale, messages } from "./i18n";
import { Icon } from "./Icon";
import { Mark } from "./Mark";
import { Phone } from "./Phone";
import { SECTIONS, sectionAt, sectionsFor } from "./sections";
import { useTasks } from "./useTasks";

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
  const [signOutFailed, setSignOutFailed] = useState(false);
  const main = useRef<HTMLElement>(null);
  const t = messages[locale];
  const person = path === "/paciente" ? null : me;
  const sections = person ? sectionsFor(person) : [];
  const section = path === "/demo" ? undefined : sectionAt(path, sections);
  const title = path === "/demo" ? t.title : path === "/paciente" ? t.callerTitle : section ? t[section] : null;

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

  const tasks = useTasks(person && sections.includes("inbox") ? person.email : null, check);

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
  function navigate(next: string) {
    window.history.pushState(null, "", next);
    setPath(next);
    window.scrollTo(0, 0);
    main.current?.focus({ preventScroll: true });
  }

  function go(event: MouseEvent<HTMLAnchorElement>) {
    if (event.metaKey || event.ctrlKey || event.shiftKey) return;
    event.preventDefault();
    navigate(event.currentTarget.pathname);
  }

  async function signOut() {
    if (inCall && !window.confirm(t.signOutInCall)) return;
    setSignOutFailed(false);
    const ok = await api.POST("/api/logout").then(
      ({ response }) => response.ok,
      () => false,
    );
    if (!ok) return setSignOutFailed(true);
    setMe(null);
    sessions.postMessage("");
  }

  return (
    <div className={person ? "app" : "app outside"}>
      <header className="head">
        <a className="brand" href="/" aria-label="RC Connect" onClick={go}>
          <Mark />
          Connect
        </a>
        {demo && <p className="made-up">{t.madeUp}</p>}
        {sections.length > 0 && (
          <nav className="sections" aria-label={t.sectionsNav}>
            {sections.map((option) => (
              <a
                key={option}
                href={SECTIONS[option]}
                aria-current={section === option ? "page" : undefined}
                onClick={go}
              >
                <Icon name={option} />
                {t[option]}
                {option === "inbox" && tasks.list && <span className="count">{tasks.list.tasks.length}</span>}
                {option === "messages" && Boolean(tasks.list?.unread) && <span className="count">{tasks.list!.unread}</span>}
              </a>
            ))}
          </nav>
        )}
      </header>
      <div className="body">
        {person && (
          <Phone
            key={person.email}
            locale={locale}
            onCallEnd={() => setCallsEnded((count) => count + 1)}
            onCallChange={setInCall}
          />
        )}
        <main ref={main} tabIndex={-1}>
          {path === "/demo" ? (
            <DemoControls locale={locale} />
          ) : path === "/paciente" ? (
            <Caller locale={locale} />
          ) : (
            <Access
              locale={locale}
              me={me}
              section={section}
              tasks={tasks}
              failed={failed}
              demo={demo}
              callsEnded={callsEnded}
              load={load}
              navigate={navigate}
              onSignedIn={async () => {
                await load();
                sessions.postMessage("");
              }}
            />
          )}
        </main>
      </div>
      <footer className="foot">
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
        {person && (
          <section className="person" aria-label={t.account}>
            <div>
              <strong>{person.name}</strong>
              {person.is_platform_admin && <p>{t.platformAdmin}</p>}
              {person.memberships.map((membership) => (
                <p key={roleText(t, membership)}>{roleText(t, membership)}</p>
              ))}
            </div>
            <button type="button" className="action quiet" onClick={() => void signOut()}>
              {t.signOut}
            </button>
            <p role="alert">{signOutFailed && t.actionError}</p>
          </section>
        )}
      </footer>
    </div>
  );
}
