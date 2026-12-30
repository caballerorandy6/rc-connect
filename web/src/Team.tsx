import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { Table } from "./Table";
import { Field, Form } from "./Form";
import { Ask, useAsk } from "./Ask";

type TeamData = Schemas["Team"];
type Person = Schemas["Person"];
type Grant = Schemas["Access"];
type Text = (typeof messages)["es"];
/** Los que se dan desde aquí. Dirección no se asigna en esta pantalla. */
type GivenRole = Exclude<Grant["role"], "owner">;

const ROLES: GivenRole[] = ["reception", "supervisor", "marketing"];

/** Un permiso contado en una línea: «Recepción · Clínica Jacaranda · escucha grabaciones». */
export function tellGrant(grant: Grant, team: Pick<TeamData, "locations">, t: Text) {
  const place = team.locations.find(({ id }) => id === grant.location_id)?.name ?? t.wholeNetwork;
  return [t.roles[grant.role], place, ...(grant.can_hear_recordings ? [t.hearsRecordings] : [])].join(" · ");
}

/** Quién entra en la aplicación y qué puede hacer en cada clínica. Solo dirección. */
export function Team({ locale }: { locale: Locale }) {
  const [teams, setTeams] = useState<TeamData[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [editing, setEditing] = useState<string | null>(null);
  // De quién se pregunta si darle otra contraseña: la pregunta sale bajo su fila.
  const [resetting, setResetting] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [secret, setSecret] = useState<{ name: string; password: string } | null>(null);
  const [resetFailed, setResetFailed] = useState(false);
  const t = messages[locale];

  const load = useCallback(async () => {
    const { data } = await api.GET("/api/people").catch(() => ({ data: undefined }));
    if (data) setTeams(data);
    setFailed(!data);
  }, []);
  useEffect(() => void load(), [load]);

  async function reset(team: TeamData, person: Person) {
    setResetFailed(false);
    setBusy(true);
    const { data } = await api
      .POST("/api/people/{id}/password", { params: { path: { id: person.id } }, body: { organization_id: team.organization_id } })
      .catch(() => ({ data: undefined }));
    setBusy(false);
    setResetting(null);
    if (!data) return setResetFailed(true);
    setSecret({ name: person.name, password: data.password });
    await load();
  }

  return (
    <>
      {teams?.length !== 1 && <h1>{t.team}</h1>}
      {failed && (
        <div role="alert" className="failure">
          <p>{teams ? t.refreshFailed : t.accessError}</p>
          <button type="button" className="action" onClick={() => void load()}>
            {t.retry}
          </button>
        </div>
      )}
      {!teams && !failed && <p role="status">{t.loadingAccess}</p>}
      {secret && <Secret {...secret} t={t} onDone={() => setSecret(null)} />}
      <p role="alert" className="message error">
        {resetFailed && t.resetFailed}
      </p>
      {teams?.map((team) => {
        const open = team.people.find(({ id }) => id === editing);
        const asked = team.people.find(({ id }) => id === resetting);
        /** Al dejarlo como estaba, el foco vuelve al botón de su fila. */
        const back = (id: string, button: "grants" | "password") => requestAnimationFrame(() => document.getElementById(`${button}-${id}`)?.focus());
        const done = async () => {
          setEditing(null);
          await load();
        };
        return (
          <div key={team.organization_id} className="stack">
            <Table
              main={teams.length === 1}
              title={teams.length === 1 ? t.team : team.organization}
              help={t.teamHelp}
              empty={t.empty}
              head={[t.name, t.email, t.grants, t.changes]}
              expanded={
                open
                  ? {
                      key: open.id,
                      content: (
                        <div className="settings">
                          <PersonForm
                            key={open.id}
                            team={team}
                            person={open}
                            t={t}
                            onSaved={done}
                            onCancel={() => {
                              setEditing(null);
                              back(open.id, "grants");
                            }}
                          />
                        </div>
                      ),
                    }
                  : asked
                    ? {
                        key: asked.id,
                        content: (
                          <Ask
                            className="row-ask"
                            label={t.newPasswordFor(asked.name)}
                            question={t.newPasswordAsk(asked.name)}
                            help={t.newPasswordAskHelp}
                            yes={t.newPasswordYes}
                            no={t.newPasswordNo}
                            busy={busy}
                            onYes={() => void reset(team, asked)}
                            onNo={() => {
                              setResetting(null);
                              back(asked.id, "password");
                            }}
                          />
                        ),
                      }
                    : null
              }
              rows={team.people.map((person) => [
                person.id,
                <div className="two-lines">
                  {person.name}
                  {(person.is_you || person.pending) && <small>{person.is_you ? t.itsYou : t.pendingPassword}</small>}
                </div>,
                <div className="two-lines">
                  {person.email}
                  {person.extension && <small>{t.seat(person.extension)}</small>}
                </div>,
                <ul className="grants">
                  {person.access.map((grant) => (
                    <li key={grant.location_id ?? grant.role}>{tellGrant(grant, team, t)}</li>
                  ))}
                </ul>,
                person.is_you || person.is_owner ? (
                  // Sin botones, la celda dice por qué: vacía parecía un fallo.
                  <span className="no-figure no-changes">{person.is_you ? t.noChanges.you : t.noChanges.owner}</span>
                ) : (
                  <div className="row-actions">
                    <button
                      type="button"
                      id={`grants-${person.id}`}
                      className="action quiet"
                      aria-expanded={editing === person.id}
                      aria-label={t.changeGrantsOf(person.name)}
                      onClick={() => {
                        setResetting(null);
                        setEditing(editing === person.id ? null : person.id);
                      }}
                    >
                      {t.changeGrants}
                    </button>
                    <button
                      type="button"
                      id={`password-${person.id}`}
                      className="action quiet"
                      aria-expanded={resetting === person.id}
                      aria-label={t.newPasswordFor(person.name)}
                      onClick={() => {
                        setEditing(null);
                        setResetting(resetting === person.id ? null : person.id);
                      }}
                    >
                      {t.newPassword}
                    </button>
                  </div>
                ),
              ])}
            />
            <div className="settings">
              <PersonForm
                team={team}
                t={t}
                onSaved={async (made) => {
                  if (made) setSecret(made);
                  await load();
                }}
              />
            </div>
          </div>
        );
      })}
    </>
  );
}

interface SecretProps {
  name: string;
  password: string;
  t: Text;
  onDone: () => void;
}

/** La contraseña temporal. Solo se ve ahora: el servidor no la guarda en claro. */
function Secret({ name, password, t, onDone }: SecretProps) {
  const [copied, setCopied] = useState(false);
  const title = useRef<HTMLHeadingElement>(null);
  // Quien la pidió puede estar al final de la página: se le lleva a ella, porque no se vuelve a enseñar.
  useEffect(() => {
    title.current?.focus();
    title.current?.scrollIntoView?.({ block: "center" });
  }, [password]);
  return (
    <section className="secret" aria-labelledby="temporary">
      <h2 id="temporary" ref={title} tabIndex={-1}>
        {t.temporaryFor(name)}
      </h2>
      <p className="temporary">{password}</p>
      <p className="help">{t.temporaryHelp}</p>
      <div className="row-actions">
        <button
          type="button"
          className="action"
          onClick={() =>
            void navigator.clipboard.writeText(password).then(
              () => setCopied(true),
              () => setCopied(false),
            )
          }
        >
          {t.copy}
        </button>
        <button type="button" className="action quiet" onClick={onDone}>
          {t.noted}
        </button>
        <p role="status" className="message">
          {copied && t.copied}
        </p>
      </div>
    </section>
  );
}

interface PersonFormProps {
  team: TeamData;
  /** Sin persona: es una cuenta nueva. */
  person?: Person;
  t: Text;
  onSaved: (made?: { name: string; password: string }) => Promise<void>;
  /** Cerrar sin cambiar nada. Solo al cambiar los permisos de alguien. */
  onCancel?: () => void;
}

function PersonForm({ team, person, t, onSaved, onCancel }: PersonFormProps) {
  const removing = useAsk();
  const first = team.locations[0]?.id ?? null;
  const blank = (): Grant => ({ role: "reception", location_id: first, can_hear_recordings: false });
  const [grants, setGrants] = useState<Grant[]>(() => (person ? person.access : [blank()]));
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<"personInvalid" | "actionError" | null>(null);

  function change(index: number, next: Partial<Grant>) {
    setProblem(null);
    setGrants((now) => now.map((grant, at) => (at === index ? { ...grant, ...next } : grant)));
  }

  function setRole(index: number, role: GivenRole) {
    // Marketing ve totales de toda la red y nunca escucha.
    change(index, role === "marketing" ? { role, location_id: null, can_hear_recordings: false } : { role, location_id: grants[index]!.location_id ?? first });
  }

  async function send(access: Grant[], form?: HTMLFormElement) {
    setBusy(true);
    setProblem(null);
    const organization_id = team.organization_id;
    try {
      if (person) {
        const { response } = await api.PUT("/api/people/{id}/access", { params: { path: { id: person.id } }, body: { organization_id, access } });
        if (!response.ok) return setProblem(response.status === 422 ? "personInvalid" : "actionError");
        await onSaved();
      } else {
        const data = new FormData(form);
        const name = String(data.get("name")).trim();
        const { data: made, response } = await api.POST("/api/people", { body: { organization_id, name, email: String(data.get("email")), access } });
        if (!made) return setProblem(response.status === 422 ? "personInvalid" : "actionError");
        form?.reset();
        setGrants([blank()]);
        await onSaved({ name, password: made.password });
      }
    } catch {
      setProblem("actionError");
    } finally {
      setBusy(false);
    }
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    void send(grants, event.currentTarget);
  }

  return (
    <Form t={t} onSubmit={submit} aria-label={person ? t.changeGrantsOf(person.name) : t.addPerson}>
      <fieldset>
        <legend>{person ? t.grantsOf(person.name) : t.addPerson}</legend>
        {!person && (
          <div className="pair">
            <Field label={t.name}>
              <input name="name" required maxLength={80} autoComplete="off" data-missing={t.fix.missingName} />
            </Field>
            <Field label={t.email}>
              <input name="email" type="email" required maxLength={254} autoComplete="off" />
            </Field>
          </div>
        )}
        {grants.map((grant, index) => (
          <div key={index} className="grant">
            <label>
              {t.role}
              <select value={grant.role} onChange={(event) => setRole(index, event.target.value as GivenRole)}>
                {ROLES.map((role) => (
                  <option key={role} value={role}>
                    {t.roles[role]}
                  </option>
                ))}
              </select>
            </label>
            <label>
              {t.clinic}
              {grant.role === "marketing" ? (
                <select disabled value="">
                  <option value="">{t.wholeNetwork}</option>
                </select>
              ) : (
                <select value={grant.location_id ?? ""} onChange={(event) => change(index, { location_id: event.target.value })}>
                  {team.locations.map(({ id, name }) => (
                    <option key={id} value={id}>
                      {name}
                    </option>
                  ))}
                </select>
              )}
            </label>
            {grant.role !== "marketing" && (
              <label className="check">
                <input type="checkbox" checked={grant.can_hear_recordings} onChange={(event) => change(index, { can_hear_recordings: event.target.checked })} />
                {t.canHear}
              </label>
            )}
            {grants.length > 1 && (
              <button
                type="button"
                className="action quiet"
                aria-label={t.removeGrant(tellGrant(grant, team, t))}
                onClick={() => {
                  setProblem(null);
                  setGrants((now) => now.filter((_, at) => at !== index));
                }}
              >
                {t.remove}
              </button>
            )}
          </div>
        ))}
        <button
          type="button"
          className="link"
          onClick={() => {
            setProblem(null);
            setGrants((now) => [...now, blank()]);
          }}
        >
          {t.anotherClinic}
        </button>
        {!person && <p className="help">{t.addPersonHelp}</p>}
        <div className="save">
          <button type="submit" className="action" disabled={busy}>
            {person ? t.saveGrants : t.createAccount}
          </button>
          {onCancel && (
            <button type="button" className="action quiet" onClick={onCancel}>
              {t.cancel}
            </button>
          )}
          <p role="alert" className="message error">
            {problem && t[problem]}
          </p>
        </div>
        {/* Quitar el acceso deshace trabajo: va aparte, con su color, y pregunta antes. */}
        {person &&
          (removing.asking ? (
            <Ask
              className="apart"
              label={t.removeAccess}
              question={t.removeAccessAsk(person.name)}
              help={t.removeAccessHelp}
              yes={t.removeAccessYes}
              no={t.removeAccessNo}
              busy={busy}
              onYes={() => void send([])}
              onNo={removing.close}
            />
          ) : (
            <div className="apart">
              <button ref={removing.trigger} type="button" className="action risky" disabled={busy} onClick={removing.open}>
                {t.removeAccess}
              </button>
            </div>
          ))}
      </fieldset>
    </Form>
  );
}
