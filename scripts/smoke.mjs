#!/usr/bin/env node
// Black-box checks through the public gateway. TLS is always verified: in local mode the
// generated public certificate is the only trusted CA; in trusted-ca mode the system store is used.
import { existsSync, readFileSync } from "node:fs";
import http from "node:http";
import https from "node:https";
import { dirname, join, resolve } from "node:path";
import tls from "node:tls";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");

// Only these non-secret keys are taken from .env; the process environment wins.
const KEYS = ["PUBLIC_BASE_URL", "HTTP_HOST_PORT", "TLS_MODE", "TLS_CERT_DIR"];
const fileValues = {};
if (existsSync(join(root, ".env"))) {
  for (const line of readFileSync(join(root, ".env"), "utf8").split(/\r?\n/)) {
    const match = /^([A-Z_]+)=(.*)$/.exec(line);
    if (match && KEYS.includes(match[1])) fileValues[match[1]] = match[2].trim();
  }
}
const setting = (key, fallback) => process.env[key] || fileValues[key] || fallback;

const base = new URL(setting("PUBLIC_BASE_URL", "https://localhost:8443"));
const host = base.hostname;
const httpsPort = Number(base.port || 443);
const httpPort = Number(setting("HTTP_HOST_PORT", "8080"));
const local = setting("TLS_MODE", "local-self-signed") === "local-self-signed";
const connectHost = process.env.SMOKE_CONNECT_HOST || (host === "localhost" ? "127.0.0.1" : host);
const caFile = process.env.SMOKE_CA_FILE || (local ? join(setting("TLS_CERT_DIR", "./secrets/tls/local"), "fullchain.pem") : "");
const ca = caFile ? readFileSync(resolve(root, caFile)) : undefined;
if (process.env.NODE_TLS_REJECT_UNAUTHORIZED === "0") {
  console.error("smoke: refusing to run with TLS verification disabled");
  process.exit(1);
}

function request({ secure = true, path = "/", method = "GET", headers = {}, servername = host, body, headersOnly = false }) {
  return new Promise((done, reject) => {
    const client = secure ? https : http;
    let answered = false;
    const req = client.request(
      {
        host: connectHost,
        port: secure ? httpsPort : httpPort,
        path,
        method,
        headers: { host: secure ? base.host : `${host}:${httpPort}`, ...headers },
        agent: false,
        ...(secure ? { ca, servername } : {}),
      },
      (res) => {
        answered = true;
        const chunks = [];
        res.on("data", (chunk) => chunks.push(chunk));
        res.on("end", () => {
          done({ status: res.statusCode, headers: res.headers, body: Buffer.concat(chunks).toString("utf8") });
          req.destroy();
        });
      },
    );
    req.setTimeout(10_000, () => req.destroy(new Error("timeout")));
    req.on("error", (error) => answered || reject(error));
    if (headersOnly) req.flushHeaders();
    else req.end(body);
  });
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

const checks = {
  async "gateway serves the web app over verified TLS"() {
    const res = await request({});
    assert(res.status >= 200 && res.status < 400, `status ${res.status}`);
    assert(res.headers["x-content-type-options"] === "nosniff", "missing nosniff");
    const hsts = res.headers["strict-transport-security"];
    assert(local ? !hsts : Boolean(hsts), local ? "HSTS must be absent in local mode" : "HSTS missing");
  },
  async "API liveness and readiness"() {
    for (const path of ["/api/v1/health/live", "/api/v1/health/ready"]) {
      const res = await request({ path });
      assert(res.status === 200, `${path} status ${res.status}`);
    }
  },
  async "HTTP redirects to the canonical HTTPS origin, keeping path and query"() {
    const res = await request({ secure: false, path: "/a/b?x=1&y=2", headers: { "x-forwarded-host": "evil.test" } });
    assert(res.status === 308, `status ${res.status}`);
    assert(res.headers.location === `${base.origin}/a/b?x=1&y=2`, `location ${res.headers.location}`);
  },
  async "unknown Host is rejected on HTTP and HTTPS"() {
    for (const secure of [false, true]) {
      const res = await request({ secure, headers: { host: "evil.test" } });
      assert(res.status === 421, `status ${res.status} (secure=${secure})`);
      assert(!res.headers.location, "unexpected redirect");
    }
  },
  async "unknown SNI is rejected during the handshake"() {
    await new Promise((done, reject) => {
      // Verification stays on; the server must abort before presenting any certificate.
      const socket = tls.connect({ host: connectHost, port: httpsPort, servername: "evil.test", ca });
      socket.setTimeout(10_000, () => socket.destroy(new Error("timeout")));
      socket.on("secureConnect", () => reject(new Error("handshake succeeded")));
      socket.on("error", (error) =>
        /unrecognized.name|alert|SSL|TLS/i.test(`${error.code} ${error.message}`) && !/CERT|ALTNAME/.test(error.code)
          ? done()
          : reject(error),
      );
    });
  },
  async "forged forwarded headers change nothing"() {
    const res = await request({
      path: "/api/v1/health/live",
      headers: { "x-forwarded-host": "evil.test", "x-forwarded-proto": "http", forwarded: "host=evil.test;proto=http" },
    });
    assert(res.status === 200, `status ${res.status}`);
    assert(!JSON.stringify(res.headers).includes("evil.test"), "forged host reflected in headers");
  },
  async "cookies are Secure"() {
    const res = await request({ path: "/api/v1/auth/config" });
    assert(res.status === 200, `status ${res.status}`);
    for (const cookie of res.headers["set-cookie"] ?? []) assert(/;\s*secure/i.test(cookie), "cookie without Secure");
  },
  async "large bodies are limited to the photo route"() {
    const headers = (size) => ({ "content-length": size, "content-type": "application/octet-stream" });
    const photo = "/api/v1/b/smoke/admin/professionals/00000000-0000-0000-0000-000000000000/photo";
    const general = await request({ method: "POST", path: "/api/v1/smoke", headers: headers(2 << 20), headersOnly: true });
    assert(general.status === 413, `general route status ${general.status}`);
    const huge = await request({ method: "POST", path: photo, headers: headers(7 << 20), headersOnly: true });
    assert(huge.status === 413, `7 MiB photo status ${huge.status}`);
    const allowed = await request({ method: "POST", path: photo, headers: headers(2 << 20), body: Buffer.alloc(2 << 20) });
    assert(allowed.status !== 413, "2 MiB photo body was rejected by the gateway");
  },
};

let failed = 0;
for (const [name, check] of Object.entries(checks)) {
  try {
    await check();
    console.log(`PASS ${name}`);
  } catch (error) {
    failed += 1;
    console.log(`FAIL ${name}: ${error.message}`);
  }
}
console.log(`smoke: ${Object.keys(checks).length - failed} passed, ${failed} failed (${base.origin})`);
process.exit(failed ? 1 : 0);
