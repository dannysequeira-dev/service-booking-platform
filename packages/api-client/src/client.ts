/**
 * Same-origin JSON client with CSRF. The token comes from GET /auth/config (which also sets the
 * pre-auth cookie) or /auth/me, and is sent as X-CSRF-Token on every mutation.
 */
export interface FieldIssue {
  field: string;
  code: string;
}

export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    readonly fieldErrors: FieldIssue[] = [],
    readonly requestId?: string,
    /** Bookings blocking a SCHEDULE_CONFLICT; only disclosed to authorized staff. */
    readonly appointmentIds: string[] = [],
  ) {
    super(code);
    this.name = "ApiError";
  }
}

export interface RequestOptions {
  query?: Record<string, string | number | undefined>;
  body?: unknown;
  idempotencyKey?: string;
  signal?: AbortSignal;
}

export type Method = "GET" | "POST" | "PUT" | "PATCH" | "DELETE";

export function createApiClient(options: { baseUrl?: string; fetch?: typeof fetch } = {}) {
  const baseUrl = options.baseUrl ?? "/api/v1";
  const doFetch: typeof fetch = options.fetch ?? ((input, init) => fetch(input, init));
  let csrfToken: string | null = null;
  let bootstrap: Promise<string> | null = null;

  async function send(method: Method, path: string, opts: RequestOptions, token: string | null) {
    const params = new URLSearchParams();
    for (const [key, value] of Object.entries(opts.query ?? {})) {
      if (value !== undefined && value !== "") params.set(key, String(value));
    }
    const headers: Record<string, string> = { Accept: "application/json" };
    // The browser sets the multipart boundary for FormData.
    const form = typeof FormData !== "undefined" && opts.body instanceof FormData ? opts.body : null;
    if (opts.body !== undefined && !form) headers["Content-Type"] = "application/json";
    if (token) headers["X-CSRF-Token"] = token;
    if (opts.idempotencyKey) headers["Idempotency-Key"] = opts.idempotencyKey;

    const query = params.toString();
    let response: Response;
    let text: string;
    try {
      response = await doFetch(`${baseUrl}${path}${query ? `?${query}` : ""}`, {
        method,
        headers,
        body: opts.body === undefined ? undefined : (form ?? JSON.stringify(opts.body)),
        credentials: "same-origin",
        cache: "no-store",
        signal: opts.signal,
      });
      text = await response.text();
    } catch {
      throw new ApiError(0, "NETWORK");
    }

    let data: unknown;
    try {
      data = text ? JSON.parse(text) : undefined;
    } catch {
      data = undefined;
    }
    if (!response.ok) {
      const error = (data as { error?: { code?: unknown; fieldErrors?: unknown; requestId?: string; appointmentIds?: unknown } } | undefined)?.error;
      throw new ApiError(
        response.status,
        typeof error?.code === "string" ? error.code : "INTERNAL_ERROR",
        Array.isArray(error?.fieldErrors) ? (error.fieldErrors as FieldIssue[]) : [],
        error?.requestId,
        Array.isArray(error?.appointmentIds) ? (error.appointmentIds as string[]) : [],
      );
    }
    const issued = (data as { csrfToken?: unknown } | undefined)?.csrfToken;
    if (typeof issued === "string") csrfToken = issued;
    return data;
  }

  function csrf(): Promise<string> {
    if (csrfToken) return Promise.resolve(csrfToken);
    // Shared promise: two parallel bootstraps would issue two different pre-auth cookies.
    bootstrap ??= send("GET", "/auth/config", {}, null)
      .then(() => {
        if (!csrfToken) throw new ApiError(0, "INTERNAL_ERROR");
        return csrfToken;
      })
      .finally(() => {
        bootstrap = null;
      });
    return bootstrap;
  }

  async function request<T>(method: Method, path: string, opts: RequestOptions = {}): Promise<T> {
    if (method === "GET") return (await send(method, path, opts, null)) as T;
    try {
      return (await send(method, path, opts, await csrf())) as T;
    } catch (error) {
      if (!(error instanceof ApiError && error.status === 403 && error.code === "FORBIDDEN")) throw error;
      // A rejected token means nothing was executed, so one retry with a fresh token is safe.
      csrfToken = null;
      return (await send(method, path, opts, await csrf())) as T;
    }
  }

  return {
    request,
    get: <T>(path: string, opts?: RequestOptions) => request<T>("GET", path, opts),
    post: <T>(path: string, opts?: RequestOptions) => request<T>("POST", path, opts),
    put: <T>(path: string, opts?: RequestOptions) => request<T>("PUT", path, opts),
    patch: <T>(path: string, opts?: RequestOptions) => request<T>("PATCH", path, opts),
    /** Call after login or logout: the token is bound to the session cookie. */
    resetCsrf: () => {
      csrfToken = null;
    },
  };
}
