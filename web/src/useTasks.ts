import { useCallback, useEffect, useState } from "react";
import { api, type Schemas } from "./client";

/** Cada cuánto se busca trabajo nuevo. El objetivo es que aparezca en menos de 5 segundos. */
const REFRESH_MS = 3000;

/** Las llamadas por devolver de esa persona, siempre al día aunque mire otra sección. Sin persona, no pide nada. */
export function useTasks(person: string | null, onSessionLost: () => void) {
  const [list, setList] = useState<Schemas["TaskList"] | null>(null);
  const [offline, setOffline] = useState(false);

  const load = useCallback(async () => {
    const { data, response } = await api
      .GET("/api/tasks")
      .catch(() => ({ data: undefined, response: undefined }));
    // 423: otra pestaña bloqueó la pantalla.
    if (response?.status === 401 || response?.status === 423) onSessionLost();
    setOffline(!data);
    if (data) setList(data);
  }, [onSessionLost]);

  useEffect(() => {
    setList(null);
    setOffline(false);
    if (!person) return;
    void load();
    const timer = setInterval(() => void load(), REFRESH_MS);
    return () => clearInterval(timer);
  }, [person, load]);

  return { list, offline, load };
}

export type Tasks = ReturnType<typeof useTasks>;
