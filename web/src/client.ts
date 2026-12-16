import createClient from "openapi-fetch";
import type { components, paths } from "./api";

export const api = createClient<paths>({ baseUrl: window.location.origin });
export type Schemas = components["schemas"];
