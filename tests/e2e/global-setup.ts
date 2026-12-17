import { mkdirSync, readFileSync, rmSync } from "node:fs";
import https from "node:https";
import { artifacts, env, SLUG } from "./lib/env.ts";
import { booking } from "./lib/stack.ts";

/** Strict TLS (chain and hostname) against E2E_CA_FILE only. */
function get(path: string): Promise<{ status: number; body: string }> {
  return new Promise((done, reject) => {
    https
      .get(`${env.baseUrl}${path}`, { ca: readFileSync(env.caFile), agent: false }, (res) => {
        let body = "";
        res.on("data", (chunk) => (body += chunk));
        res.on("end", () => done({ status: res.statusCode ?? 0, body }));
      })
      .on("error", reject);
  });
}

export default async function globalSetup() {
  rmSync(artifacts, { recursive: true, force: true });
  mkdirSync(artifacts, { recursive: true });
  const ready = await get("/api/v1/health/ready");
  if (ready.status !== 200) throw new Error(`stack not ready: ${ready.status}`);
  // Registration needs published legal documents. A fresh stack gets the DEMO fixtures.
  const terms = await get(`/api/v1/b/${SLUG}/legal/documents?kind=terms&locale=es-CR`);
  if (terms.status !== 200 || (JSON.parse(terms.body) as unknown[]).length === 0) {
    const seeded = booking("seed-demo");
    if (seeded.status !== 0) throw new Error(`seed-demo failed: ${seeded.output}`);
  }
}
