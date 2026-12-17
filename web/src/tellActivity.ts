import type { Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";
import { tellTask } from "./pastEvents";
import { talkTime } from "./time";

/** Una anotación contada en una frase. El paciente y la clínica van aparte. */
export function tellActivity(entry: Schemas["ActivityEntry"], locale: Locale): string {
  const t = messages[locale];
  const who = entry.person ?? "";
  const list = new Intl.ListFormat(dateLocale[locale]);
  switch (entry.kind) {
    case "call": {
      const parts = [t.past.called(t.outcomes[entry.outcome])];
      if (entry.answered_by.length > 0) parts.push(list.format(new Set(entry.answered_by)));
      if (entry.seconds != null) parts.push(talkTime(entry.seconds));
      return parts.join(" · ");
    }
    case "task": {
      const day = new Intl.DateTimeFormat(dateLocale[locale], {
        day: "numeric",
        month: "short",
        hour: "numeric",
        minute: "2-digit",
        timeZone: "America/Chicago",
      });
      return tellTask(entry.change, who, t, (at) => day.format(new Date(at)));
    }
    case "correction":
      return t.did.corrected(who, t.outcomes[entry.outcome], entry.reason);
    case "message":
      return entry.person ? t.did.wrote(who) : t.did.replied;
    case "listen":
      return t.did[entry.allowed ? "heard" : "refused"](who, entry.voicemail ? t.did.voicemail : t.did.recording);
    case "view":
      return t.did.opened(who);
    case "sign_in":
      return t.did.entered(who);
    case "rejected":
      return t.did.rejected(who);
    case "list":
      return t.did.listed(who, t.did.lists[entry.list]);
    case "cost":
      return t.did.changedCost(who);
    case "import":
      return t.did.imported(who, entry.added);
    case "settings":
      return `${who} ${list.format(entry.changed.map((change) => t.did.settings[change]))}`;
  }
}
