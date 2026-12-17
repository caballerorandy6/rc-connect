import { type FormEvent, useEffect, useState } from "react";
import { api, type Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";
import { History } from "./History";
import { Icon } from "./Icon";
import { openTask } from "./openTask";
import type { Recipient } from "./Messages";
import { phoneText } from "./phoneText";
import { Tabs } from "./Tabs";
import { fromClinicTime, toClinicTime } from "./time";
import type { Tasks } from "./useTasks";

type Task = Schemas["Task"];
type Action = Schemas["Action"];
type Text = (typeof messages)["es"];

const ATTEMPTS = ["contacted", "no_answer", "busy", "voicemail"] as const;

interface InboxProps {
  locale: Locale;
  tasks: Tasks;
  onWrite: (to: Recipient) => void;
}

export function Inbox({ locale, tasks, onWrite }: InboxProps) {
  const { list, offline, load } = tasks;
  const [open, setOpen] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState("");
  const [error, setError] = useState("");
  const t = messages[locale];
  const problem = error || (offline && t.inboxOffline);
  const current = list ? openTask(list.tasks, open)?.call_id : undefined;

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

  const act = (task: Task, action: Action, success: string) =>
    send(
      () => api.POST("/api/tasks/{id}/actions", { params: { path: { id: task.call_id } }, body: action }),
      success,
    );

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
      {!list && !offline && <p>{t.loadingAccess}</p>}
      {list?.tasks.length === 0 && (
        <div className="empty">
          <p>{t.inboxEmpty}</p>
          <p className="help">{t.inboxEmptyHelp}</p>
        </div>
      )}
      <ol
        className="tasks"
        aria-label={t.inbox}
        // La última fila se queda con la altura que le sobra a la ficha.
        style={{ gridTemplateRows: `repeat(${list?.tasks.length || 1}, auto) 1fr` }}
      >
        {list?.tasks.map((task) => (
          <TaskItem
            key={task.call_id}
            task={task}
            open={task.call_id === current}
            onOpen={() => setOpen(task.call_id)}
            now={new Date(list.now)}
            locale={locale}
            busy={busy}
            act={act}
            correct={correct}
            onWrite={onWrite}
          />
        ))}
      </ol>
    </>
  );
}

interface TaskItemProps {
  task: Task;
  open: boolean;
  onOpen: () => void;
  now: Date;
  locale: Locale;
  busy: boolean;
  act: (task: Task, action: Action, success: string) => Promise<boolean>;
  correct: (task: Task, body: Schemas["Correction"]) => Promise<boolean>;
  onWrite: (to: Recipient) => void;
}

const minutes = (seconds: number) => Math.floor(seconds / 60);

function TaskItem({ task, open, onOpen, now, locale, busy, act, correct, onWrite }: TaskItemProps) {
  const t = messages[locale];
  const name = task.contact ?? t.unknownCaller;
  const overdue = task.reasons.includes("overdue");
  const why = [
    task.topic && t.topics[task.topic],
    task.calls > 1 && t.calledTimes(task.calls),
    task.reasons.includes("left_message") && t.reasons.left_message,
    task.reasons.includes("after_hours") && t.reasons.after_hours,
  ].filter(Boolean);
  const waiting = t.waiting(minutes((now.getTime() - Date.parse(task.opened_at)) / 1000));

  return (
    <li>
      <div className={open ? "row open" : "row"}>
        <Tabs name={task.contact} />
        <div className="who-called">
          <h2>
            <button type="button" aria-current={open || undefined} onClick={onOpen}>
              {name}
            </button>
          </h2>
          <p>{why.length > 0 ? why.join(" · ") : t.outcomes[task.outcome]}</p>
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
          {task.assignee ? (
            <p>{task.mine ? t.mine : t.takenBy(task.assignee)}</p>
          ) : (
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
          )}
        </div>
      </div>
      {/* Al tomarla, la ficha vuelve a salir: ya es de quien la tomó. */}
      {open && <File key={String(task.mine)} task={task} name={name} now={now} locale={locale} busy={busy} act={act} correct={correct} onWrite={onWrite} />}
    </li>
  );
}

type FileProps = Omit<TaskItemProps, "open" | "onOpen"> & { name: string };

function File({ task, name, now, locale, busy, act, correct, onWrite }: FileProps) {
  const t = messages[locale];
  const time = new Intl.DateTimeFormat(dateLocale[locale], {
    dateStyle: "medium",
    timeStyle: "short",
    timeZone: "America/Chicago",
  });
  return (
    <section className="file" aria-label={t.fileOf(name)}>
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
      {task.seconds_to_first_attempt != null && (
        <p className="help">
          {t.firstAttempt(minutes(task.seconds_to_first_attempt))}
          {task.seconds_to_contact != null && ` · ${t.contactAfter(minutes(task.seconds_to_contact))}`}
        </p>
      )}
      {task.mine ? (
        <Work task={task} name={name} now={now} t={t} busy={busy} act={act} correct={correct} />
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
      {task.contact_id && task.contact && task.phone && (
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
      <History task={task} busy={busy} locale={locale} />
    </section>
  );
}

interface WorkProps extends Pick<TaskItemProps, "task" | "now" | "busy" | "act" | "correct"> {
  name: string;
  t: Text;
}

/** Al abrir un formulario, que se vea entero sin tener que buscarlo. */
const reveal = (form: HTMLFormElement | null) => form?.scrollIntoView?.({ block: "nearest" });

type Panel = "follow_up" | "book" | "dismiss" | "correct";

function Work({ task, name, now, t, busy, act, correct }: WorkProps) {
  const [panel, setPanel] = useState<Panel | null>(null);
  const [closed, setClosed] = useState<Panel | null>(null);
  const panels: Panel[] = ["follow_up", "book", "dismiss", "correct"];

  /** Vuelve a las opciones, con el foco en la que estaba abierta. */
  function close() {
    setClosed(panel);
    setPanel(null);
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const at = () => fromClinicTime(String(form.get("at"))).toISOString();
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
      <h3>{t.whatNext}</h3>
      {!panel ? (
        <div className="choices" role="group" aria-label={t.nextStep(name)}>
          {panels.map((option) => (
            <button
              key={option}
              type="button"
              className="action quiet"
              autoFocus={option === closed}
              onClick={() => setPanel(option)}
            >
              {t.panels[option]}
            </button>
          ))}
          <button
            type="button"
            className="action quiet"
            disabled={busy}
            onClick={() => void act(task, { action: "release" }, t.released(name))}
          >
            {t.release}
          </button>
        </div>
      ) : (
        <form ref={reveal} onSubmit={(event) => void submit(event)}>
          {(panel === "follow_up" || panel === "book") && (
            <label>
              {t.clinicTime}
              <input
                name="at"
                type="datetime-local"
                required
                autoFocus
                defaultValue={toClinicTime(new Date(now.getTime() + 60 * 60_000))}
              />
            </label>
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
            <label>
              {t.reason}
              <input name="reason" required maxLength={500} autoFocus />
            </label>
          )}
          <div className="choices">
            <button type="submit" className="action" disabled={busy}>
              {t.panels[panel]}
            </button>
            <button type="button" className="action quiet" onClick={close}>
              {t.back}
            </button>
          </div>
        </form>
      )}
    </div>
  );
}
