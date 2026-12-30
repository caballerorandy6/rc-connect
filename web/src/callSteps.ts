import type { Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { talkTime } from "./time";

type Detail = Pick<Schemas["CallDetail"], "events" | "answers" | "campaign">;

const since = (from: string | undefined, to: string) =>
  from === undefined ? null : talkTime(Math.max(0, Math.round((Date.parse(to) - Date.parse(from)) / 1000)));

/** El recorrido de una llamada, paso a paso y desde el principio. */
export function callSteps({ events, answers, campaign }: Detail, locale: Locale) {
  const t = messages[locale].path;
  const { outcomes, topics } = messages[locale];
  const rang = new Map<number, string>();
  const answered = new Set<number>();
  const person = (leg: number) => answers.find((answer) => answer.leg === leg)?.person;

  const tell = (event: Schemas["Event"]): string => {
    switch (event.kind) {
      case "started":
        return campaign ? t.startedFrom(campaign) : t.started;
      case "closed":
        return t.closed;
      case "forwarded":
        return t.forwarded;
      case "menu_chosen":
        return t.chose(topics[event.topic]);
      case "ringing": {
        rang.set(event.leg, event.at);
        // Si el tramo de antes se contestó, quien contestó la está pasando.
        if (!answered.has(event.leg - 1)) return event.leg === 1 ? t.rings : t.ringsNext;
        const from = person(event.leg - 1);
        return from ? t.passedBy(from) : t.passed;
      }
      case "answered": {
        answered.add(event.leg);
        const wait = since(rang.get(event.leg), event.at);
        const who = person(event.leg);
        const text = who ? t.answeredBy(who) : t.answered;
        return wait ? `${text} · ${t.after(wait)}` : text;
      }
      case "human_confirmed":
        return t.spoke;
      case "not_reached":
        return t.notReached[event.reason];
      case "voicemail_left":
        return t.leftMessage;
      case "recorded":
        return t.recorded;
      case "ended": {
        const total = since(events[0]?.at, event.at);
        return total ? `${t.ended} · ${t.total(total)}` : t.ended;
      }
      case "corrected":
        return t.corrected(outcomes[event.outcome], event.reason);
    }
  };
  return events.map((event) => ({ key: event.key, at: event.at, text: tell(event) }));
}
