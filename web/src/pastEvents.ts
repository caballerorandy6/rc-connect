import type { Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { momentOf } from "./time";

type Text = (typeof messages)["es"];

/** Lo que hizo una persona, o el sistema, con una llamada por devolver. */
export function tellTask(change: Schemas["TaskChange"], who: string, t: Text, day: (at: string) => string) {
  switch (change.action) {
    case "claim":
      return t.past.claim(who);
    case "release":
      return t.past.release(who);
    case "attempt":
      return t.past.attempt[change.result](who);
    case "follow_up":
      return t.past.follow_up(who, day(change.at));
    case "book":
      return t.past.book(who, day(change.at));
    case "dismiss":
      return t.past.dismiss(who, change.reason);
    case "opened":
      return t.past.called(t.outcomes[change.outcome]);
    case "reopened":
      return t.past.reopened(t.outcomes[change.outcome]);
    case "answered":
      return t.past.answered;
  }
}

type Detail = Pick<Schemas["TaskDetail"], "history" | "other_calls" | "outbound_calls">;

/** Lo que pasó con la persona, contado en frases y con lo último arriba. */
export function pastEvents({ history, other_calls, outbound_calls }: Detail, locale: Locale) {
  const t = messages[locale];
  const time = { format: (at: Date) => momentOf(at, locale, "short") };
  const day = (at: string) => time.format(new Date(at));

  return [
    // Las que hizo el equipo desde el teléfono de la aplicación: las anota la centralita, no la persona.
    // Van delante: en el mismo instante, devolver la llamada es lo último que pasó.
    ...outbound_calls.map(({ at, person, seconds }) => {
      const who = person ?? t.past.someone;
      return { at, text: seconds == null ? t.past.dialedNoAnswer(who) : t.past.dialed(who, seconds) };
    }),
    // En el mismo minuto, lo último que se anotó va arriba.
    ...history.map((event) => ({ at: event.at, text: tellTask(event.change, event.person ?? "", t, day) })).reverse(),
    ...other_calls.map((call) => ({ at: call.started_at, text: t.past.called(t.outcomes[call.outcome]) })),
  ]
    .sort((a, b) => Date.parse(b.at) - Date.parse(a.at))
    .map(({ at, text }) => ({ at, when: day(at), text }));
}
