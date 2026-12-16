import { type FormEvent, useCallback, useEffect, useState } from "react";
import { api, type Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";
import { fromClinicTime, toClinicTime } from "./time";

type Task = Schemas["Task"];
type Action = Schemas["Action"];
type Text = (typeof messages)["es"];

/** Cada cuánto se busca trabajo nuevo. El objetivo es que aparezca en menos de 5 segundos. */
const REFRESH_MS = 3000;

const ATTEMPTS = ["contacted", "no_answer", "busy", "voicemail"] as const;

interface InboxProps {
  locale: Locale;
  onChange: () => void;
  onSessionLost: () => void;
}

export function Inbox({ locale, onChange, onSessionLost }: InboxProps) {
  const [list, setList] = useState<Schemas["TaskList"] | null>(null);
  const [offline, setOffline] = useState(false);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState("");
  const [error, setError] = useState("");
  const t = messages[locale];

  const load = useCallback(async () => {
    const { data, response } = await api
      .GET("/api/tasks")
      .catch(() => ({ data: undefined, response: undefined }));
    if (response?.status === 401) onSessionLost();
    setOffline(!data);
    if (data) setList(data);
  }, [onSessionLost]);

  useEffect(() => {
    void load();
    const timer = setInterval(() => void load(), REFRESH_MS);
    return () => clearInterval(timer);
  }, [load]);

  async function send(request: () => Promise<{ response: Response }>, success: string) {
    setBusy(true);
    setDone("");
    setError("");
    try {
      const { response } = await request();
      if (response.ok) setDone(success);
      else setError(response.status === 409 ? t.taskChanged : response.status === 422 ? t.taskInvalid : t.actionError);
      await load();
      if (response.ok) onChange();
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
    <section aria-labelledby="inbox">
      <h2 id="inbox">{t.inbox}</h2>
      <p className="help">{t.inboxHelp}</p>
      <p role="status" className="message">
        {done}
      </p>
      <p role="alert" className="message error">
        {error || (offline && t.inboxOffline)}
      </p>
      {list?.tasks.length === 0 && <p>{t.inboxEmpty}</p>}
      <ol className="tasks" aria-label={t.inbox}>
        {list?.tasks.map((task) => (
          <TaskItem
            key={task.call_id}
            task={task}
            now={new Date(list.now)}
            locale={locale}
            busy={busy}
            act={act}
            correct={correct}
          />
        ))}
      </ol>
    </section>
  );
}

interface TaskItemProps {
  task: Task;
  now: Date;
  locale: Locale;
  busy: boolean;
  act: (task: Task, action: Action, success: string) => Promise<boolean>;
  correct: (task: Task, body: Schemas["Correction"]) => Promise<boolean>;
}

const minutes = (seconds: number) => Math.floor(seconds / 60);

function TaskItem({ task, now, locale, busy, act, correct }: TaskItemProps) {
  const t = messages[locale];
  const name = task.contact ?? t.unknownCaller;
  const waiting = minutes((now.getTime() - Date.parse(task.opened_at)) / 1000);
  const time = new Intl.DateTimeFormat(dateLocale[locale], {
    dateStyle: "medium",
    timeStyle: "short",
    timeZone: "America/Chicago",
  });

  return (
    <li>
      <div className="task">
        <div>
          <h3>{name}</h3>
          <p>
            {task.phone && <a href={`tel:${task.phone}`}>{task.phone}</a>} {task.location}
          </p>
          <p className="help">
            {t.outcomes[task.outcome]} · {task.campaign ?? t.unknownSource} · {t.waiting(waiting)}
          </p>
          {task.has_voicemail && (
            <audio
              controls
              preload="none"
              aria-label={t.voicemailOf(name)}
              src={`/api/calls/${task.call_id}/voicemail`}
            />
          )}
          {task.reasons.length > 0 && (
            <p className={task.reasons.includes("overdue") ? "reasons overdue" : "reasons"}>
              {task.reasons.map((reason) => t.reasons[reason]).join(" · ")}
            </p>
          )}
        </div>
        <div className="owner">
          <p>{task.mine ? t.mine : task.assignee ? t.takenBy(task.assignee) : t.free}</p>
          <p className="help">
            {t.due} {time.format(new Date(task.due_at))}
          </p>
          {!task.assignee && (
            <button
              type="button"
              className="action"
              disabled={busy}
              aria-label={t.claimOf(name)}
              onClick={() => void act(task, { action: "claim" }, t.claimed(name))}
            >
              {t.claim}
            </button>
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
        </div>
      </div>
      {task.seconds_to_first_attempt != null && (
        <p className="help">
          {t.firstAttempt(minutes(task.seconds_to_first_attempt))}
          {task.seconds_to_contact != null && ` · ${t.contactAfter(minutes(task.seconds_to_contact))}`}
        </p>
      )}
      {task.mine && <Work task={task} name={name} now={now} t={t} busy={busy} act={act} correct={correct} />}
    </li>
  );
}

interface WorkProps extends Pick<TaskItemProps, "task" | "now" | "busy" | "act" | "correct"> {
  name: string;
  t: Text;
}

type Panel = "follow_up" | "book" | "dismiss" | "correct";

function Work({ task, name, now, t, busy, act, correct }: WorkProps) {
  const [panel, setPanel] = useState<Panel | null>(null);
  const panels: Panel[] = ["follow_up", "book", "dismiss", "correct"];
  const id = `${task.call_id}-panel`;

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
    if (await sent) setPanel(null);
  }

  return (
    <div className="work">
      <div className="actions" role="group" aria-label={t.attemptResult(name)}>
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
      <div className="actions" role="group" aria-label={t.nextStep(name)}>
        {panels.map((option) => (
          <button
            key={option}
            type="button"
            className="action quiet"
            aria-expanded={panel === option}
            aria-controls={id}
            onClick={() => setPanel(panel === option ? null : option)}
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
      <div id={id}>
        {panel && (
          <form key={panel} onSubmit={(event) => void submit(event)}>
            {(panel === "follow_up" || panel === "book") && (
              <label>
                {t.clinicTime}
                <input
                  name="at"
                  type="datetime-local"
                  required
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
                <input name="reason" required maxLength={500} />
              </label>
            )}
            <button type="submit" className="action" disabled={busy}>
              {t.panels[panel]}
            </button>
          </form>
        )}
      </div>
    </div>
  );
}
