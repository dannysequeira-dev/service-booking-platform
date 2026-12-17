import { expect, type APIRequestContext, type APIResponse, type PlaywrightWorkerArgs } from "@playwright/test";
import { env, SLUG } from "./env.ts";

export const admin = `/b/${SLUG}/admin`;
export const me = `/b/${SLUG}/me`;
export const pub = `/b/${SLUG}/public`;

export type Playwright = PlaywrightWorkerArgs["playwright"];

/** Cookie jar of its own; TLS verified against NODE_EXTRA_CA_CERTS. */
export const newApi = (playwright: Playwright) => playwright.request.newContext({ baseURL: env.baseUrl });

export async function csrf(api: APIRequestContext): Promise<string> {
  let response = await api.get("/api/v1/auth/me");
  if (response.status() === 401) response = await api.get("/api/v1/auth/config");
  return ((await response.json()) as { csrfToken: string }).csrfToken;
}

/** Headers of a same-origin mutation as the web app sends it. */
export async function mutationHeaders(api: APIRequestContext): Promise<Record<string, string>> {
  return { origin: new URL(env.baseUrl).origin, "x-csrf-token": await csrf(api) };
}

export async function send(api: APIRequestContext, method: "POST" | "PUT" | "PATCH" | "DELETE", path: string, data?: unknown, headers: Record<string, string> = {}): Promise<APIResponse> {
  return api.fetch(`/api/v1${path}`, { method, data: data as object, headers: { ...(await mutationHeaders(api)), ...headers } });
}

export async function ok<T = unknown>(response: APIResponse | Promise<APIResponse>): Promise<T> {
  const r = await response;
  const text = await r.text();
  expect(r.ok(), `${r.status()} ${new URL(r.url()).pathname} ${text.slice(0, 300)}`).toBe(true);
  return (text ? JSON.parse(text) : undefined) as T;
}

export const errorCode = async (response: APIResponse) => ((await response.json()) as { error: { code: string } }).error.code;

export const login = (api: APIRequestContext, email: string, password: string) =>
  send(api, "POST", "/auth/login", { email, password });
