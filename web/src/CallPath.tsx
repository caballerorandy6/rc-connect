import { useEffect, useState } from "react";
import { callSteps } from "./callSteps";
import { api, type Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";

const LIVE_MS = 3000;

/** Qué pasó en una llamada, de principio a fin. */
export function CallPath({ id, locale }: { id: string; locale: Locale }) {
  const [detail, setDetail] = useState<Schemas["CallDetail"] | null>(null);
  const [failed, setFailed] = useState(false);
  const t = messages[locale];
  const time = new Intl.DateTimeFormat(dateLocale[locale], { timeStyle: "medium", timeZone: "America/Chicago" });

  useEffect(() => {
    let current = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const load = async () => {
      const { data } = await api.GET("/api/calls/{id}", { params: { path: { id } } }).catch(() => ({ data: undefined }));
      if (!current) return;
      if (data) setDetail(data);
      setFailed(!data);
      // Mientras dura la llamada, los pasos van apareciendo.
      if (data?.outcome === "in_progress") timer = setTimeout(() => void load(), LIVE_MS);
    };
    void load();
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [id]);

  if (!detail) return <p role={failed ? "alert" : "status"}>{failed ? t.path.error : t.loadingAccess}</p>;
  return (
    <ol className="path" aria-label={t.path.title}>
      {callSteps(detail, locale).map(({ key, at, text }) => (
        <li key={key}>
          <time dateTime={at}>{time.format(new Date(at))}</time>
          <span>{text}</span>
        </li>
      ))}
    </ol>
  );
}
