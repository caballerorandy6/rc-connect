import { type MouseEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Access, roleText, type Session } from "./Access";
import { Ask, useAsk } from "./Ask";
import { BookFromCall, type Draft } from "./Appointments";
import { type Booked, CallBack, type CallBackLine } from "./callBack";
import { Caller } from "./Caller";
import { type CallNow, hasFile } from "./callNow";
import { api, type Schemas } from "./client";
import { DemoControls } from "./DemoControls";
import { type Locale, messages } from "./i18n";
import { Icon } from "./Icon";
import { useIdle } from "./idle";
import { Locked } from "./Locked";
import { Mark } from "./Mark";
import { NewPassword } from "./NewPassword";
import { useNewVersion } from "./newVersion";
import { Phone } from "./Phone";
import { useMore } from "./more";
import { groupSections, SECTIONS, type Section, sectionAt, sectionsFor } from "./sections";
import { TwoStep } from "./TwoStep";
import { Update } from "./Update";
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
  const [line, setLine] = useState<CallBackLine | null>(null);
  // La llamada del teléfono: en marcha, o recién terminada hasta que se cierra su ficha.
  const [call, setCall] = useState<CallNow | null>(null);
  const [fileOpen, setFileOpen] = useState(false);
  // Una cita por agendar que viene de una llamada o de una ficha.
  const [draft, setDraft] = useState<Draft | null>(null);
  // La que se agenda desde la llamada del teléfono, sin salir de la sección en la que se esté.
  const [quick, setQuick] = useState<Draft | null>(null);
  const [booked, setBooked] = useState<Booked | null>(null);
  const [signOutFailed, setSignOutFailed] = useState(false);
  // Salir en plena llamada la corta: antes se pregunta, en el mismo sitio del botón.
  const leaving = useAsk();
  const stale = useNewVersion();
  const main = useRef<HTMLElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const foot = useRef<HTMLElement>(null);
  const t = messages[locale];
  // Con una contraseña temporal no hay secciones ni teléfono hasta poner la propia.
  const person = path === "/paciente" || me?.must_change_password ? null : me;
  // Bloqueada, queda el teléfono: ni secciones ni datos hasta poner la contraseña.
  const locked = Boolean(person?.locked);
  const ownPassword = path === "/contrasena" && Boolean(person) && !locked;
  const sections = person && !locked ? sectionsFor(person) : [];
  const section = path === "/demo" || ownPassword ? undefined : sectionAt(path, sections);
  const title = path === "/demo" ? t.title : path === "/paciente" ? t.callerTitle : ownPassword ? t.changePassword : locked ? t.lockedTitle : section ? t[section] : null;

  useMore(menu, `${section} ${sections.length}`);

  // El menú ocupa lo que deja la cuenta, mida lo que mida: así nunca quedan una encima de la otra.
  useEffect(() => {
    const box = foot.current;
    if (!box || typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(() => document.documentElement.style.setProperty("--foot", `${Math.ceil(box.getBoundingClientRect().height)}px`));
    watch.observe(box);
    return () => watch.disconnect();
  }, []);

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
    if (data) setMe((now) => (now?.email === data.email && now.locked === data.locked ? now : data));
    else if (response?.status === 401) setMe(null);
  }, []);

  const tasks = useTasks(person && sections.includes("inbox") ? person.email : null, check);

  // Al contestar a alguien conocido se abre su ficha; cada llamada, la suya.
  const fileKey = hasFile(call) ? call.key : null;
  useEffect(() => setFileOpen(fileKey !== null), [fileKey]);
  // Lo que queda de una llamada es de quien la atendió, y no se enseña con la pantalla bloqueada.
  const email = person?.email;
  useEffect(() => {
    setCall(null);
    setQuick(null);
    setBooked(null);
  }, [email]);
  useEffect(() => {
    if (locked) setCall((now) => (now?.stage === "ended" ? null : now));
  }, [locked]);
  const bookEnd = useCallback((done?: Booked) => {
    setQuick(null);
    setBooked(done ?? null);
  }, []);
  const desk = useMemo(
    () => line && { ...line, call, fileOpen, showFile: setFileOpen, forget: () => setCall(null), booking: quick, booked, bookEnd },
    [line, call, fileOpen, quick, booked, bookEnd],
  );
  const pending = tasks.list?.tasks;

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
    // Con una versión nueva esperando, cambiar de sección es el momento de cargarla.
    if (stale && !inCall) return window.location.assign(next);
    window.history.pushState(null, "", next);
    setPath(next);
    setBooked(null);
    window.scrollTo(0, 0);
    main.current?.focus({ preventScroll: true });
  }

  function book(next: Draft) {
    // Desde la llamada del teléfono se agenda aquí mismo: ni se pierde la llamada ni la ficha.
    if (next.call_id && call?.callId === next.call_id) {
      setBooked(null);
      return setQuick(next);
    }
    setDraft(next);
    if (path !== SECTIONS.appointments) navigate(SECTIONS.appointments);
  }

  // Desde cualquier sección, la ficha de quien llama está en «Por llamar».
  const seeFile =
    sections.includes("inbox") && hasFile(call) && call.stage !== "ended" && !(section === "inbox" && fileOpen)
      ? () => {
          setFileOpen(true);
          if (section !== "inbox") navigate(SECTIONS.inbox);
        }
      : null;

  /** La ficha de esa llamada está a la vista en «Por llamar». */
  const inFile = (callId?: string | null) => section === "inbox" && fileOpen && hasFile(call) && Boolean(callId) && call.callId === callId;

  function go(event: MouseEvent<HTMLAnchorElement>) {
    if (event.metaKey || event.ctrlKey || event.shiftKey) return;
    event.preventDefault();
    navigate(event.currentTarget.pathname);
  }

  /** Esconde los datos sin apagar el teléfono. */
  const lock = useCallback(async () => {
    const ok = await api.POST("/api/lock").then(
      ({ response }) => response.ok,
      () => false,
    );
    if (!ok) return;
    setMe((now) => now && { ...now, locked: true });
    sessions.postMessage("");
  }, []);
  // Hablando no se toca la pantalla: una llamada no cuenta como inactividad.
  useIdle(person && !locked && !inCall ? person.lock_after_seconds : null, () => void lock());

  async function signOut(sure = false) {
    if (inCall && !sure) return leaving.open();
    leaving.close();
    setSignOutFailed(false);
    const ok = await api.POST("/api/logout").then(
      ({ response }) => response.ok,
      () => false,
    );
    if (!ok) return setSignOutFailed(true);
    setMe(null);
    sessions.postMessage("");
  }

  const { daily, analysis } = groupSections(sections);
  const pinned = daily.filter((option) => option === "inbox");
  const rest = daily.filter((option) => option !== "inbox");
  const link = (option: Section) => (
    <li key={option}>
      <a href={SECTIONS[option]} aria-current={section === option ? "page" : undefined} onClick={go}>
        <Icon name={option} />
        {t[option]}
        {option === "inbox" && tasks.list && <span className="count">{tasks.list.tasks.length}</span>}
        {option === "messages" && Boolean(tasks.list?.unread) && <span className="count">{tasks.list!.unread}</span>}
        {option === "fax" && Boolean(tasks.list?.unread_faxes) && <span className="count">{tasks.list!.unread_faxes}</span>}
      </a>
    </li>
  );

  return (
    <div className={person ? "app" : "app outside"}>
      <a
        className="skip"
        href="#contenido"
        onClick={(event) => {
          event.preventDefault();
          main.current?.focus();
        }}
      >
        {t.skipToContent}
      </a>
      <header className="head">
        <a className="brand" href="/" aria-label="RC Connect" onClick={go}>
          <Mark />
          Connect
        </a>
        {demo && <p className="made-up">{t.madeUp}</p>}
        {sections.length > 0 && (
          <nav className="sections" aria-label={t.sectionsNav}>
            {/* «Por llamar» y su cuenta no se deslizan con el resto: lo que queda por devolver se ve siempre. */}
            {pinned.length > 0 && <ul className="pinned">{pinned.map(link)}</ul>}
            <div className="sections-scroll">
            <div className="sections-list" ref={menu}>
              {rest.length > 0 && <ul>{rest.map(link)}</ul>}
              {analysis.length > 0 && (
                <>
                  {/* Sin lo del día delante, el título no separa nada. */}
                  {daily.length > 0 && (
                    <p id="nav-analysis" className="group">
                      {t.navAnalysis}
                    </p>
                  )}
                  <ul aria-labelledby={daily.length > 0 ? "nav-analysis" : undefined}>{analysis.map(link)}</ul>
                </>
              )}
            </div>
            </div>
          </nav>
        )}
      </header>
      <div className="body">
        <Update locale={locale} inCall={inCall} />
        {person && (
          <Phone
            key={person.email}
            locale={locale}
            onCallEnd={() => setCallsEnded((count) => count + 1)}
            onCallChange={setInCall}
            onLine={setLine}
            onBook={book}
            locked={locked}
            tasks={pending}
            onCall={setCall}
            onSeeFile={seeFile}
          />
        )}
        <main ref={main} id="contenido" tabIndex={-1}>
          {path === "/demo" ? (
            <DemoControls locale={locale} />
          ) : path === "/paciente" ? (
            <Caller locale={locale} />
          ) : ownPassword && person ? (
            <div className="own-access">
              <NewPassword locale={locale} />
              <TwoStep locale={locale} enabled={person.two_step} onChanged={load} />
            </div>
          ) : person && locked ? (
            <Locked
              locale={locale}
              name={person.name}
              demoPassword={demo?.password}
              onSignOut={() => void signOut()}
              onUnlocked={async () => {
                await load();
                sessions.postMessage("");
              }}
            />
          ) : (
            <CallBack value={desk}>
            {/* En «Por llamar», con la ficha de quien llama a la vista, la cita se escribe dentro de la ficha. */}
            {quick && !inFile(quick.call_id) && (
              <section className="settings quick-book" aria-label={t.agenda.bookFromCall}>
                <BookFromCall
                  key={quick.call_id}
                  locale={locale}
                  draft={quick}
                  onDone={(message, at) => bookEnd({ callId: quick.call_id ?? "", message, at })}
                  onCancel={() => bookEnd()}
                />
              </section>
            )}
            {booked && !inFile(booked.callId) && (
              <p role="status" className="message quick-done">
                {booked.message}
              </p>
            )}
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
              draft={draft}
              onBook={book}
              onDraftDone={() => setDraft(null)}
              onSignedIn={async () => {
                await load();
                sessions.postMessage("");
              }}
            />
            </CallBack>
          )}
        </main>
      </div>
      <footer className="foot" ref={foot}>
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
            <button ref={leaving.trigger} type="button" className="action quiet" onClick={() => void signOut()}>
              {t.signOut}
            </button>
            {leaving.asking && <Ask label={t.signOut} question={t.signOutAsk} yes={t.signOutYes} no={t.signOutNo} onYes={() => void signOut(true)} onNo={leaving.close} />}
            {!locked && (
              <div className="own">
                <a href="/contrasena" aria-current={ownPassword ? "page" : undefined} onClick={go}>
                  {t.changePassword}
                </a>
                <button type="button" onClick={() => void lock()}>
                  {t.lock}
                </button>
              </div>
            )}
            <p role="alert">{signOutFailed && t.actionError}</p>
          </section>
        )}
      </footer>
    </div>
  );
}
