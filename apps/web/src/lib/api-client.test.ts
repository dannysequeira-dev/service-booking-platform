import { ApiError, createApiClient } from "@booking/api-client";
import { describe, expect, it } from "vitest";
import { errorMessage } from "./api";

type Call = { url: string; init: RequestInit };

function fakeFetch(respond: (call: Call, index: number) => { status?: number; body?: unknown }) {
  const calls: Call[] = [];
  const fetch = async (url: string | URL | Request, init: RequestInit = {}) => {
    const call = { url: String(url), init };
    calls.push(call);
    const { status = 200, body } = respond(call, calls.length - 1);
    return new Response(body === undefined ? null : JSON.stringify(body), { status });
  };
  return { calls, fetch };
}

const header = (call: Call, name: string) => (call.init.headers as Record<string, string>)[name];
const config = (call: Call) => call.url.endsWith("/auth/config");

describe("api client", () => {
  it("bootstraps CSRF once for parallel mutations and sends the idempotency key", async () => {
    const { calls, fetch } = fakeFetch((c) => (config(c) ? { body: { csrfToken: "t1" } } : { status: 204 }));
    const api = createApiClient({ fetch });
    await Promise.all([api.post("/a", { body: {} }), api.post("/b", { idempotencyKey: "k" })]);
    expect(calls.filter(config)).toHaveLength(1);
    const posts = calls.filter((c) => !config(c));
    expect(posts.map((c) => header(c, "X-CSRF-Token"))).toEqual(["t1", "t1"]);
    expect(header(posts[1]!, "Idempotency-Key")).toBe("k");
    expect(posts[0]!.init.credentials).toBe("same-origin");
  });

  it("does not send CSRF on reads and drops empty query values", async () => {
    const { calls, fetch } = fakeFetch(() => ({ body: [] }));
    await createApiClient({ fetch }).get("/x", { query: { a: "1,2", b: undefined, c: "" } });
    expect(calls).toHaveLength(1);
    expect(calls[0]!.url).toBe("/api/v1/x?a=1%2C2");
    expect(header(calls[0]!, "X-CSRF-Token")).toBeUndefined();
  });

  it("refreshes a rejected token once, keeping the idempotency key", async () => {
    let token = 0;
    const { calls, fetch } = fakeFetch((c) => {
      if (config(c)) return { body: { csrfToken: `t${++token}` } };
      return header(c, "X-CSRF-Token") === "t1" ? { status: 403, body: { error: { code: "FORBIDDEN" } } } : { body: { ok: true } };
    });
    await expect(createApiClient({ fetch }).post("/a", { idempotencyKey: "k" })).resolves.toEqual({ ok: true });
    expect(calls.filter((c) => !config(c)).map((c) => header(c, "Idempotency-Key"))).toEqual(["k", "k"]);
  });

  it("maps error envelopes and network failures to localized messages", async () => {
    const { fetch } = fakeFetch(() => ({ status: 409, body: { error: { code: "SLOT_UNAVAILABLE", message: "raw server text", fieldErrors: [] } } }));
    const error = await createApiClient({ fetch }).get("/x").catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ status: 409, code: "SLOT_UNAVAILABLE" });
    expect(errorMessage(error)).not.toContain("raw server text");
    const offline = await createApiClient({ fetch: () => Promise.reject(new Error("down")) }).get("/x").catch((e: unknown) => e);
    expect(offline).toMatchObject({ code: "NETWORK" });
  });

  it("sends multipart bodies without a JSON content type and keeps conflicting booking ids", async () => {
    const { calls, fetch } = fakeFetch((c) =>
      config(c) ? { body: { csrfToken: "t1" } } : { status: 409, body: { error: { code: "SCHEDULE_CONFLICT", appointmentIds: ["a1"] } } },
    );
    const form = new FormData();
    form.set("photoConsent", "true");
    await expect(createApiClient({ fetch }).post("/photo", { body: form })).rejects.toMatchObject({ appointmentIds: ["a1"] });
    expect(calls[1]!.init.body).toBe(form);
    expect(header(calls[1]!, "Content-Type")).toBeUndefined();
  });
});
