import { expect } from "@playwright/test";
import { env } from "./env.ts";

export interface Mail {
  Subject: string;
  Text: string;
}

async function json<T>(path: string): Promise<T> {
  return (await (await fetch(`${env.mailpitUrl}${path}`)).json()) as T;
}

async function search(to: string): Promise<Mail[]> {
  const found = await json<{ messages?: { ID: string }[] }>(`/api/v1/search?query=${encodeURIComponent(`to:"${to}"`)}`);
  return Promise.all((found.messages ?? []).map((m) => json<Mail>(`/api/v1/message/${m.ID}`)));
}

/** Waits for the worker to deliver a message to `to` that matches `pattern`. */
export async function mail(to: string, pattern: RegExp): Promise<Mail> {
  let hit: Mail | undefined;
  await expect
    .poll(async () => {
      hit = (await search(to)).find((m) => pattern.test(`${m.Subject}\n${m.Text}`));
      return Boolean(hit);
    }, { message: `mail matching ${pattern} for the synthetic recipient`, timeout: 60_000, intervals: [500, 1000, 2000] })
    .toBe(true);
  return hit!;
}

export async function mailLink(to: string, page: "verify-email" | "accept-invite" | "reset-password"): Promise<string> {
  const pattern = new RegExp(`https://\\S+/${page}#token=\\S+`);
  return (await mail(to, pattern)).Text.match(pattern)![0];
}
