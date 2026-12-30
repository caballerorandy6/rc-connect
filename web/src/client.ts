import createClient from "openapi-fetch";
import type { components, paths } from "./api";
import { sawVersion } from "./newVersion";

export const api = createClient<paths>({ baseUrl: window.location.origin });
// Cada respuesta dice qué versión de la página sirve ya el servidor.
api.use({ onResponse: ({ response }) => sawVersion(response.headers.get("x-app-version")) });
export type Schemas = components["schemas"];
