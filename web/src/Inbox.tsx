import { type FormEvent, useContext, useEffect, useId, useState } from "react";
import type { Draft } from "./Appointments";
import { ATTEMPTS } from "./attempts";
import { CallBack } from "./callBack";
import { CallerFile } from "./CallerFile";
import { hasFile, onTheLine, taskOf } from "./callNow";
import { clinicsOf, findTasks, isFiltered, NO_FILTER, tally, type TaskFilter } from "./findTasks";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { History } from "./History";
import { Icon } from "./Icon";
import { openTask } from "./openTask";
import { outsideNumber } from "./outsideNumber";
import type { Recipient } from "./Messages";
import { phoneText } from "./phoneText";
import { Tabs } from "./Tabs";
import { fromClinicTime, momentOf, toClinicTime } from "./time";
import type { Tasks } from "./useTasks";
import { Field, Form } from "./Form";
import { TimeField } from "./TimeField";
import { DateField } from "./DateField";
import { Empty } from "./Empty";

type Task = Schemas["Task"];
type Action = Schemas["Action"];


interface InboxProps {
  locale: Locale;
  tasks: Tasks;
  onWrite: (to: Recipient) => void;
  /** Agendar desde la ficha de quien llama. */
  onBook?: (draft: Draft) => void;
  /** Cuántas llamadas ha terminado esta persona en su teléfono. */
  callsEnded?: number;
}

export function Inbox({ locale, tasks, onWrite, onBook, callsEnded = 0 }: InboxProps) {
  const { list, offline, load } = tasks;
  const [open, setOpen] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState("");
  const [error, setError] = useState("");
  const t = messages[locale];
  const problem = error || (offline && t.inboxOffline);
  // Quien ve varias sedes elige cuál mira y qué le urge; con una sola no hay nada que elegir.
  const [filter, setFilter] = useState<TaskFilter>(NO_FILTER);
  const all = list?.tasks ?? [];
  const clinics = clinicsOf(all);
  const several = clinics.length > 1;
  const shown = several ? findTasks(all, filter) : all;
  const counts = tally(all, filter.location);
  const current = list ? openTask(shown, open)?.call_id : undefined;
  // Las que ya se han llamado y falta anotar cómo fue.
  const [called, setCalled] = useState<string[]>([]);
  const line = useContext(CallBack);
  // Al contestar a alguien conocido, su ficha ocupa el sitio de la ficha abierta; la otra espera debajo, sin perder lo escrito.
  const callFile = line?.fileOpen && hasFile(line.call) ? line.call : null;
  const callerTask = callFile && list ? taskOf(list.tasks, callFile) : undefined;
  // La llamada por devolver de la persona con la que se está hablando por este teléfono.
  const talkingTask = onTheLine(line?.call) && list ? taskOf(list.tasks, line.call)?.call_id : undefined;

  // La ficha que se ve se queda fija: una llamada nueva no la cambia a mitad de trabajo.
  useEffect(() => {
    if (current) setOpen(current);
  }, [current]);

  async function send(request: () => Promise<{ response: Response }>, success: string) {
    setBusy(true);
    setDone("");
    setError("");
    try {
      const { response } = await request();
      if (response.ok) setDone(success);
      else setError(response.status === 409 ? t.taskChanged : response.status === 422 ? t.taskInvalid : t.actionError);
      await load();
      return response.ok;
    } catch {
      setError(t.actionError);
      return false;
    } finally {
      setBusy(false);
    }
  }

  const act = async (task: Task, action: Action, success: string) => {
    const ok = await send(
      () => api.POST("/api/tasks/{id}/actions", { params: { path: { id: task.call_id } }, body: action }),
      success,
    );
    // Anotado el intento, lo siguiente vuelve a ser llamar.
    if (ok && action.action === "attempt") setCalled((now) => now.filter((id) => id !== task.call_id));
    return ok;
  };

  const markCalled = (id: string) => setCalled((now) => (now.includes(id) ? now : [...now, id]));

  /** De la ficha de quien llama a su llamada por devolver, se vea o no con el filtro puesto. */
  function seeCallerTask(noted: boolean) {
    if (callerTask) {
      if (!noted) markCalled(callerTask.call_id);
      if (!shown.includes(callerTask)) setFilter(NO_FILTER);
      setOpen(callerTask.call_id);
    }
    line?.forget?.();
  }

  /** Deja a la vista la ficha de una llamada por devolver, en vez de la de quien llama. */
  function pick(id: string) {
    setOpen(id);
    if (!callFile) return;
    line?.showFile?.(false);
    if (callFile.stage === "ended") line?.forget?.();
  }

  const correct = (task: Task, body: Schemas["Correction"]) =>
    send(
      () => api.POST("/api/calls/{id}/corrections", { params: { path: { id: task.call_id } }, body }),
      t.corrected,
    );

  return (
    <>
      <h1>{t.inbox}</h1>
      {/* Los avisos ocupan el sitio de la ayuda: la lista no se mueve. */}
      <div className="notice-line">
        {!done && !problem && <p className="help">{t.inboxHelp}</p>}
        <p role="status" className="message">
          {!problem && done}
        </p>
        <p role="alert" className="message error">
          {problem}
        </p>
      </div>
      {several && (
        <div className="task-filters" role="search" aria-label={t.taskFilters}>
          <div className="tallies" role="group" aria-label={t.taskTallies}>
            <button type="button" className="action quiet" aria-pressed={filter.overdue} onClick={() => setFilter({ ...filter, overdue: !filter.overdue })}>
              {t.overdueCount(counts.overdue)}
            </button>
            <button type="button" className="action quiet" aria-pressed={filter.unowned} onClick={() => setFilter({ ...filter, unowned: !filter.unowned })}>
              {t.unownedCount(counts.unowned)}
            </button>
          </div>
          <label>
            {t.location}
            <select value={clinics.includes(filter.location) ? filter.location : ""} onChange={(event) => setFilter({ ...filter, location: event.target.value })}>
              <option value="">{t.allClinics}</option>
              {clinics.map((clinic) => (
                <option key={clinic} value={clinic}>
                  {clinic}
                </option>
              ))}
            </select>
          </label>
          <p role="status" className="help">
            {t.shown(shown.length, all.length)}
          </p>
          {isFiltered(filter) && (
            <button type="button" className="link" onClick={() => setFilter(NO_FILTER)}>
              {t.clearFilters}
            </button>
          )}
        </div>
      )}
      <div className={callFile ? "desk with-call" : "desk"}>
      {callFile && (
        <CallerFile
          call={callFile}
          locale={locale}
          task={callerTask}
          busy={busy}
          onAttempt={(result) =>
            callerTask ? act(callerTask, { action: "attempt", result }, t.attemptDone(callerTask.contact ?? t.unknownCaller)) : Promise.resolve(false)
          }
          onSeeTask={seeCallerTask}
          onClose={() => line?.forget?.()}
          onWrite={onWrite}
          onBook={onBook}
          booking={line?.booking && line.booking.call_id === callFile.callId ? line.booking : null}
          booked={line?.booked && line.booked.callId === callFile.callId ? line.booked : null}
          onBookEnd={line?.bookEnd}
        />
      )}
      {!list && !offline && <p>{t.loadingAccess}</p>}
      {list?.tasks.length === 0 && (
        <Empty title={t.inboxEmpty} help={t.inboxEmptyHelp} />
      )}
      {all.length > 0 && shown.length === 0 && (
        <Empty title={t.noTaskMatch} help={t.noTaskMatchHelp}>
          <button type="button" className="action quiet" onClick={() => setFilter(NO_FILTER)}>
            {t.clearFilters}
          </button>
        </Empty>
      )}
      <ol
        className="tasks"
        aria-label={t.inbox}
        // La última fila se queda con la altura que le sobra a la ficha.
        style={{ gridTemplateRows: `repeat(${shown.length || 1}, auto) 1fr` }}
      >
        {list && shown.map((task) => (
          <TaskItem
            key={task.call_id}
            task={task}
            open={callFile ? task.call_id === callerTask?.call_id : task.call_id === current}
            shown={task.call_id === current}
            covered={Boolean(callFile)}
            clinic={several}
            inCall={task.call_id === talkingTask || task.in_call_mine ? "me" : (task.in_call_with ?? null)}
            onOpen={() => setOpen(task.call_id)}
            onPick={() => pick(task.call_id)}
            called={called.includes(task.call_id)}
            onCalled={() => markCalled(task.call_id)}
            now={new Date(list.now)}
            locale={locale}
            busy={busy}
            act={act}
            correct={correct}
            onWrite={onWrite}
            callsEnded={callsEnded}
          />
        ))}
      </ol>
      </div>
    </>
  );
}

interface TaskItemProps {
  task: Task;
  /** Su fila va marcada. */
  open: boolean;
  /** Su ficha está montada. */
  shown: boolean;
  /** La tapa la ficha de quien llama. */
  covered: boolean;
  /** La persona ve varias sedes: la fila dice de cuál es. */
  clinic: boolean;
  /** Quién está hablando ahora con esa persona: quien mira, alguien del equipo o nadie. */
  inCall: "me" | string | null;
  /** La deja abierta sin quitar la ficha de quien llama. */
  onOpen: () => void;
  /** La persona la elige para verla. */
  onPick: () => void;
  /** Ya se le ha llamado y falta anotar cómo fue. */
  called: boolean;
  onCalled: () => void;
  now: Date;
  locale: Locale;
  busy: boolean;
  act: (task: Task, action: Action, success: string) => Promise<boolean>;
  correct: (task: Task, body: Schemas["Correction"]) => Promise<boolean>;
  onWrite: (to: Recipient) => void;
  callsEnded: number;
}

const minutes = (seconds: number) => Math.floor(seconds / 60);

function TaskItem({ task, open, shown, covered, clinic, inCall, onOpen, onPick, called, onCalled, now, locale, busy, act, correct, onWrite, callsEnded }: TaskItemProps) {
  const t = messages[locale];
  const name = task.contact ?? t.unknownCaller;
  const overdue = task.reasons.includes("overdue");
  const detail = [
    task.topic && t.topics[task.topic],
    task.calls > 1 && t.calledTimes(task.calls),
    task.reasons.includes("left_message") && t.reasons.left_message,
    task.reasons.includes("after_hours") && t.reasons.after_hours,
  ].filter(Boolean);
  // Quien ve varias sedes necesita saber de cuál es antes que nada.
  const why = [clinic && task.location, ...(detail.length > 0 ? detail : [t.outcomes[task.outcome]])].filter(Boolean);
  const waiting = t.waiting(minutes((now.getTime() - Date.parse(task.opened_at)) / 1000));

  return (
    <li>
      <div className={open ? "row open" : "row"}>
        <Tabs name={task.contact} />
        <div className="who-called">
          <h2>
            <button type="button" aria-current={open || undefined} onClick={onPick}>
              {name}
            </button>
          </h2>
          <p>{why.join(" · ")}</p>
        </div>
        <p className={overdue ? "wait overdue" : "wait"}>
          {overdue && (
            <>
              <Icon name="clock" /> {t.reasons.overdue},{" "}
            </>
          )}
          {waiting}
        </p>
        <div className="owner">
          {/* Hablando con esa persona no hay nada que tomar: se dice quién habla, y de quién es si es de otro. */}
          {inCall && (
            <p className="in-call">
              <Icon name="phone" /> {inCall === "me" ? t.inCallYou : t.inCallWith(inCall)}
            </p>
          )}
          {inCall ? (
            task.assignee && !(inCall === "me" ? task.mine : inCall === task.assignee) && <p>{task.mine ? t.mine : t.takenBy(task.assignee)}</p>
          ) : task.assignee ? (
            <p>{task.mine ? t.mine : t.takenBy(task.assignee)}</p>
          ) : (
            <>
              {/* Con palabras, no solo con el botón: nadie la tiene. */}
              <p className="unowned">{t.unowned}</p>
              <button
                type="button"
                className="action"
                disabled={busy}
                aria-label={t.claimOf(name)}
                onClick={() => {
                  onOpen();
                  void act(task, { action: "claim" }, t.claimed(name));
                }}
              >
                {t.claim}
              </button>
            </>
          )}
        </div>
      </div>
      {/* Al tomarla, la ficha vuelve a salir: ya es de quien la tomó. */}
      {shown && <File key={String(task.mine)} task={task} name={name} covered={covered} called={called} onCalled={onCalled} now={now} locale={locale} busy={busy} act={act} correct={correct} onWrite={onWrite} callsEnded={callsEnded} />}
    </li>
  );
}

type FileProps = Omit<TaskItemProps, "open" | "shown" | "clinic" | "inCall" | "onOpen" | "onPick"> & { name: string };

function File({ task, name, covered, called, onCalled, now, locale, busy, act, correct, onWrite, callsEnded }: FileProps) {
  const t = messages[locale];
  const line = useContext(CallBack);
  // Quien ocultó su número, o llamó desde fuera del país, no tiene un teléfono al que marcar.
  const target = outsideNumber(task.phone ?? "");
  const time = { format: (at: Date) => momentOf(at, locale) };
  const number = "number" in target ? target.number : null;
  // La llamada con esta persona, mientras dura.
  const talking = line?.call && line.call.stage !== "ended" && number !== null && line.call.peer === number ? line.call : null;
  const inCall = Boolean(talking);
  useEffect(() => {
    // Solo al empezar la llamada: desde entonces falta anotar cómo fue.
    if (inCall) onCalled();
  }, [inCall]);
  // Sin teléfono desde el que marcar, la llamada se hizo por otro lado: se pregunta directamente cómo fue.
  const asked = !line || number === null || called;
  return (
    <section className="file" aria-label={t.fileOf(name)} hidden={covered}>
      <div className="file-head">
        <Tabs name={task.contact} size="big" />
        <p className="name">{name}</p>
        {task.phone && (
          <a className="tel" href={`tel:${task.phone}`}>
            {phoneText(task.phone)}
          </a>
        )}
      </div>
      {task.voicemails.map(({ call_id, at }) => {
        const when = task.voicemails.length > 1 && t.voicemailAt(time.format(new Date(at)));
        return (
          <div key={call_id} className="voicemail">
            {when && <p className="help">{when}</p>}
            <audio
              controls
              preload="none"
              aria-label={when ? `${t.voicemailOf(name)}. ${when}` : t.voicemailOf(name)}
              src={`/api/calls/${call_id}/voicemail`}
            />
          </div>
        );
      })}
      <dl>
        <dt>{t.location}</dt>
        <dd>{task.location}</dd>
        {/* Con varias llamadas, cómo acabó cada una está en el historial. */}
        {task.calls === 1 && (
          <>
            <dt>{t.outcome}</dt>
            <dd>{t.outcomes[task.outcome]}</dd>
          </>
        )}
        <dt>{t.campaign}</dt>
        <dd>{task.campaign ?? t.unknownSource}</dd>
        <dt>{t.due}</dt>
        <dd>{time.format(new Date(task.due_at))}</dd>
      </dl>
      {/* Antes de las opciones: primero se llama y después se anota cómo fue. */}
      {line && number !== null && talking && (
        <p className={`call-stage ${talking.stage === "held" ? "held" : "talking"}`} role="status">
          {talking.stage === "held" ? t.onHold(name) : talking.stage === "talking" ? t.talking(name) : talking.incoming ? t.incoming(name) : t.calling(name)}
        </p>
      )}
      {line && number !== null && !talking && (
        <>
          <button
            type="button"
            className={task.mine && asked ? "action quiet" : "action"}
            disabled={!line.ready}
            aria-label={task.mine && asked ? t.callAgainTo(name) : t.callTo(name)}
            onClick={() => line.dial(number)}
          >
            {task.mine && asked ? t.callAgain : t.dial}
          </button>
          {!line.ready && line.call && line.call.stage !== "ended" && <p className="help">{line.call.stage === "ringing" ? t.ringingNow : t.otherCallNow}</p>}
        </>
      )}
      {task.seconds_to_first_attempt != null && (
        <p className="help">
          {t.firstAttempt(minutes(task.seconds_to_first_attempt))}
          {task.seconds_to_contact != null && ` · ${t.contactAfter(minutes(task.seconds_to_contact))}`}
        </p>
      )}
      {task.mine ? (
        <Work task={task} name={name} now={now} locale={locale} busy={busy} act={act} correct={correct} asked={asked && !talking} canSay={!asked && !talking} onSaid={onCalled} />
      ) : (
        !task.assignee && <p className="help">{t.takeFirst}</p>
      )}
      {task.can_release && !task.mine && (
        <button
          type="button"
          className="action quiet"
          disabled={busy}
          aria-label={t.releaseOf(name)}
          onClick={() => void act(task, { action: "release" }, t.released(name))}
        >
          {t.release}
        </button>
      )}
      {task.texts && task.contact_id && task.contact && task.phone && (
        <button
          type="button"
          className="action quiet"
          aria-label={t.writeTo(name)}
          onClick={() =>
            onWrite({ contact_id: task.contact_id!, contact: task.contact!, phone: task.phone!, location: task.location })
          }
        >
          {t.write}
        </button>
      )}
      <History task={task} busy={busy} locale={locale} callsEnded={callsEnded} />
    </section>
  );
}

interface WorkProps extends Pick<TaskItemProps, "task" | "now" | "busy" | "act" | "correct"> {
  name: string;
  locale: Locale;
  /** Ya se ha llamado: toca anotar cómo fue. */
  asked: boolean;
  /** Aún no consta ninguna llamada: puede haberla hecho desde otro teléfono. */
  canSay: boolean;
  onSaid: () => void;
}

/** Al abrir un formulario, que se vea entero sin tener que buscarlo. */
const reveal = (form: HTMLFormElement | null) => form?.scrollIntoView?.({ block: "nearest" });

type Panel = "follow_up" | "book" | "dismiss" | "correct";

/** Lo que sigue a casi todas las llamadas, a la vista; lo demás, en «Más opciones». */
const NEXT: Panel[] = ["follow_up", "book"];
const RARE: Panel[] = ["dismiss", "correct"];

function Work({ task, name, now, locale, busy, act, correct, asked, canSay, onSaid }: WorkProps) {
  const t = messages[locale];
  const [panel, setPanel] = useState<Panel | null>(null);
  const [closed, setClosed] = useState<Panel | null>(null);
  const [more, setMore] = useState(false);
  const moreId = useId();
  const option = (name: Panel) => (
    <button key={name} type="button" className="action quiet" autoFocus={name === closed} onClick={() => setPanel(name)}>
      {t.panels[name]}
    </button>
  );
  // Dentro de una hora, en la hora de la clínica.
  const soon = toClinicTime(new Date(now.getTime() + 60 * 60_000));

  /** Vuelve a las opciones, con el foco en la que estaba abierta. */
  function close() {
    setClosed(panel);
    setPanel(null);
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const at = () => fromClinicTime(`${form.get("day")}T${form.get("time")}`).toISOString();
    const reason = String(form.get("reason") ?? "");
    const sent =
      panel === "follow_up"
        ? act(task, { action: "follow_up", at: at() }, t.followUpDone(name))
        : panel === "book"
          ? act(task, { action: "book", at: at() }, t.bookDone(name))
          : panel === "dismiss"
            ? act(task, { action: "dismiss", reason }, t.dismissDone(name))
            : correct(task, { outcome: String(form.get("outcome")) as Schemas["Outcome"], reason });
    if (await sent) close();
  }

  return (
    <div className="work">
      {canSay && (
        <button type="button" className="link" onClick={onSaid}>
          {t.alreadyCalled}
        </button>
      )}
      {asked && (
        <>
          <h3>{t.howWasCall}</h3>
          <div className="choices" role="group" aria-label={t.attemptResult(name)}>
            {ATTEMPTS.map((result) => (
              <button
                key={result}
                type="button"
                className="action quiet"
                disabled={busy}
                onClick={() => void act(task, { action: "attempt", result }, t.attemptDone(name))}
              >
                {t.attemptResults[result]}
              </button>
            ))}
          </div>
        </>
      )}
      <h3>{t.whatNext}</h3>
      {!panel ? (
        <>
          <div className="choices" role="group" aria-label={t.nextStep(name)}>
            {NEXT.map(option)}
          </div>
          <button type="button" className="link more" aria-expanded={more} aria-controls={moreId} onClick={() => setMore(!more)}>
            {t.moreOptions}
          </button>
          <div id={moreId} className="choices" role="group" aria-label={t.moreOptions} hidden={!more}>
            {RARE.map(option)}
            <button
              type="button"
              className="action quiet"
              disabled={busy}
              onClick={() => void act(task, { action: "release" }, t.released(name))}
            >
              {t.release}
            </button>
          </div>
        </>
      ) : (
        <Form t={t} ref={reveal} onSubmit={(event) => void submit(event)}>
          {(panel === "follow_up" || panel === "book") && (
            <fieldset className="pair when">
              <legend>{t.clinicTime}</legend>
              <Field label={t.agenda.date}>
                <DateField locale={locale} name="day" required autoFocus defaultValue={soon.slice(0, 10)} data-missing={t.fix.missingDay} />
              </Field>
              <Field label={t.agenda.time}>
                <TimeField locale={locale} name="time" required defaultValue={soon.slice(11, 16)} data-missing={t.fix.missingTime} />
              </Field>
            </fieldset>
          )}
          {panel === "correct" && (
            <label>
              {t.realOutcome}
              <select name="outcome" defaultValue="answered">
                {(["answered", "missed", "voicemail"] as const).map((outcome) => (
                  <option key={outcome} value={outcome}>
                    {t.outcomes[outcome]}
                  </option>
                ))}
              </select>
            </label>
          )}
          {(panel === "dismiss" || panel === "correct") && (
            <Field label={t.reason}>
              <input name="reason" required maxLength={500} autoFocus data-missing={t.fix.missingReason} />
            </Field>
          )}
          <div className="choices">
            <button type="submit" className="action" disabled={busy}>
              {t.panels[panel]}
            </button>
            <button type="button" className="action quiet" onClick={close}>
              {t.back}
            </button>
          </div>
        </Form>
      )}
    </div>
  );
}
