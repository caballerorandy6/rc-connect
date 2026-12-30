import type { Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";
import { tellTask } from "./pastEvents";
import { momentOf, talkTime } from "./time";

/** Una anotación contada en una frase. El paciente y la clínica van aparte. */
export function tellActivity(entry: Schemas["ActivityEntry"], locale: Locale): string {
  const t = messages[locale];
  const who = entry.person ?? "";
  const list = new Intl.ListFormat(dateLocale[locale]);
  const day = { format: (at: Date) => momentOf(at, locale, "short") };
  const when = (at: string) => day.format(new Date(at));
  switch (entry.kind) {
    case "call": {
      const parts = [t.past.called(t.outcomes[entry.outcome])];
      if (entry.answered_by.length > 0) parts.push(list.format(new Set(entry.answered_by)));
      if (entry.seconds != null) parts.push(talkTime(entry.seconds));
      return parts.join(" · ");
    }
    case "outbound": {
      const caller = entry.person ?? t.past.someone;
      return entry.seconds == null ? t.past.dialedNoAnswer(caller) : t.past.dialed(caller, entry.seconds);
    }
    case "task":
      return tellTask(entry.change, who, t, when);
    case "appointment": {
      const said = t.did.appointment;
      const change = entry.change;
      switch (change.change) {
        case "booked":
          return said.booked(who, when(change.starts_at), change.call_id != null);
        case "changed":
          return change.from === change.to ? said.changed(who, when(change.to)) : said.moved(who, when(change.from), when(change.to));
        case "status":
          if (change.to === "cancelled") return said.cancelled(who);
          if (change.to === "booked") return said.reopened(who);
          return said.marked(who, t.agenda.status[change.to]);
      }
      break;
    }
    case "correction":
      return t.did.corrected(who, t.outcomes[entry.outcome], entry.reason);
    case "message":
      if (entry.automatic) return t.did.automaticText;
      return entry.person ? t.did.wrote(who) : t.did.replied;
    case "listen":
      return t.did[entry.allowed ? "heard" : "refused"](who, entry.voicemail ? t.did.voicemail : t.did.recording);
    case "view":
      return t.did.opened(who);
    case "sign_in":
      return t.did.entered(who);
    case "rejected":
      return t.did.rejected(who);
    case "alert":
      return t.did.alert[entry.alert](who);
    case "list":
      return t.did.listed(who, t.did.lists[entry.list]);
    case "cost":
      return t.did.changedCost(who);
    case "import":
      return t.did.imported(who, entry.added);
    case "fax":
      return entry.incoming ? t.did.faxIn(entry.pages ?? null) : t.did.faxOut(who, entry.pages ?? null, entry.status === "failed");
    case "fax_open":
      return t.did.faxOpened(who, entry.incoming);
    case "fax_filed":
      return t.did.faxFiled(who, entry.removed);
    case "call_tag":
      return t.did.tagged(who, t.tags[entry.tag], entry.removed);
    case "account":
      return t.did.account[entry.change](who, entry.about);
    case "retention": {
      const { before, after } = entry;
      const changes = [
        ...(before.calls_years !== after.calls_years ? [t.did.keepsCalls(t.retention.years(before.calls_years ?? null), t.retention.years(after.calls_years ?? null))] : []),
        ...(before.texts_years !== after.texts_years ? [t.did.keepsTexts(t.retention.years(before.texts_years ?? null), t.retention.years(after.texts_years ?? null))] : []),
      ];
      return t.did.keeps(who, list.format(changes));
    }
    case "purge":
      return t.did.purged(list.format(t.retention.amounts(entry.calls, entry.texts)));
    case "settings":
      return `${who} ${list.format(entry.changed.map((change) => t.did.settings[change]))}`;
  }
}
