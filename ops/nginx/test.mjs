#!/usr/bin/env node
// Builds the nginx and tls-tool images and tests them standalone against an echo upstream.
// Creates and removes only its own containers, network and .artifacts/nginx-test.
import { spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import https from "node:https";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "../..");
const work = join(root, ".artifacts", "nginx-test");
const tag = process.env.RELEASE_TAG || "dev";
const nginxImage = `service-booking-nginx:${tag}`;
const toolImage = `service-booking-tls-tool:${tag}`;
const nodeImage =
  "node:24.24.0-bookworm-slim@sha256:115c0283a4266dd3efe6c0cd3841738842d8fd66fb8b4fd2eebbaee2ff7d27b8";
const id = `sbp-ingresstest-${process.pid}`;
const HTTPS = 28443;
const HTTP = 28080;
const user = process.platform === "linux" ? `${process.getuid()}:${process.getgid()}` : "101:101";
const containers = [];
let passed = 0;
let failed = 0;

const docker = (args, options = {}) => spawnSync("docker", args, { cwd: root, encoding: "utf8", ...options });
function must(args, options) {
  const result = docker(args, options);
  if (result.status !== 0) throw new Error(`docker ${args.slice(0, 3).join(" ")} failed: ${result.stderr ?? ""}`);
  return result.stdout;
}
function check(name, ok, detail = "") {
  if (ok) passed += 1;
  else failed += 1;
  console.log(`${ok ? "PASS" : "FAIL"} ${name}${ok || !detail ? "" : `: ${detail.trim()}`}`);
}
function dir(name) {
  const path = join(work, name);
  mkdirSync(path, { recursive: true });
  chmodSync(path, 0o755);
  return path;
}
const tool = (certs, args = [], env = {}) =>
  docker([
    "run", "--rm", "--network", "none", "--user", user, "-v", `${certs}:/certs`,
    ...Object.entries(env).flatMap(([k, v]) => ["-e", `${k}=${v}`]), toolImage, ...args,
  ]);
const openssl = (certs, script) =>
  must(["run", "--rm", "--network", "none", "--user", user, "-v", `${certs}:/certs`, "-w", "/certs",
    "--entrypoint", "sh", toolImage, "-ec", `${script}\nchmod 0644 *.pem`]);

const localEnv = {
  APP_ENV: "development",
  TLS_MODE: "local-self-signed",
  PUBLIC_BASE_URL: `https://localhost:${HTTPS}`,
  NGINX_SERVER_NAME: "localhost",
  NGINX_CANONICAL_AUTHORITY: `localhost:${HTTPS}`,
  NGINX_CANONICAL_PORT: String(HTTPS),
};
const domainEnv = (name, extra = {}) => ({
  APP_ENV: "production",
  TLS_MODE: "trusted-ca",
  PUBLIC_BASE_URL: `https://${name}`,
  NGINX_SERVER_NAME: name,
  NGINX_CANONICAL_AUTHORITY: name,
  NGINX_CANONICAL_PORT: "443",
  ...extra,
});
const envArgs = (env) => Object.entries(env).flatMap(([k, v]) => ["-e", `${k}=${v}`]);
const hardened = ["--read-only", "--cap-drop", "ALL", "--security-opt", "no-new-privileges", "--tmpfs", "/tmp"];

function refuses(name, certs, env, expected) {
  const container = `${id}-neg`;
  const result = docker(["run", "--rm", "--name", container, "--network", "none", ...hardened,
    ...envArgs(env), "-v", `${certs}:/etc/nginx/tls:ro`, nginxImage], { timeout: 30_000 });
  if (result.status === null) docker(["rm", "-f", container]);
  check(`refuses ${name}`, result.status === 1 && result.stderr.includes(expected), result.stderr || "did not exit");
}

function start(suffix, args) {
  const name = `${id}-${suffix}`;
  containers.push(name);
  must(["run", "-d", "--name", name, "--network", id, ...args]);
  return name;
}

async function ready(container) {
  for (let i = 0; i < 40; i += 1) {
    if (docker(["exec", container, "wget", "-q", "-O", "/dev/null", "http://127.0.0.1:8090/"]).status === 0) return true;
    await new Promise((r) => setTimeout(r, 250));
  }
  return false;
}

function get(ca, path, headers, servername = "localhost") {
  return new Promise((done, reject) => {
    https
      .get({ host: "127.0.0.1", port: HTTPS, path, headers, ca, servername, agent: false }, (res) => {
        let body = "";
        res.on("data", (chunk) => (body += chunk));
        res.on("end", () => done({ status: res.statusCode, headers: res.headers, body }));
      })
      .on("error", reject);
  });
}

// Echoes what nginx forwarded so header overwriting can be asserted.
const echo = `
const http = require("http");
const handler = (req, res) => {
  req.resume();
  req.on("end", () => {
    res.setHeader("content-type", "application/json");
    res.end(JSON.stringify({ port: req.socket.localPort, url: req.url, headers: req.headers }));
  });
};
for (const port of [8081, 3000]) http.createServer(handler).listen(port);
`;

try {
  rmSync(work, { recursive: true, force: true });
  must(["build", "-q", "-f", "ops/nginx/Dockerfile", "-t", nginxImage, "."], { stdio: "inherit" });
  must(["build", "-q", "-f", "ops/tls-tool/Dockerfile", "-t", toolImage, "."], { stdio: "inherit" });
  for (const image of [nginxImage, toolImage]) {
    const imageUser = must(["image", "inspect", "-f", "{{.Config.User}}", image]).trim();
    check(`${image} runs as nonroot`, !["", "0", "root", "0:0"].includes(imageUser), imageUser);
  }

  const good = dir("good");
  let result = tool(good);
  check("tls-tool generates a pair", result.status === 0, result.stderr);
  check("tls-tool never prints key material", !`${result.stdout}${result.stderr}`.includes("PRIVATE KEY"));
  const first = readFileSync(join(good, "fullchain.pem"), "utf8");
  result = tool(good);
  check("tls-tool keeps a valid pair", result.status === 0 && readFileSync(join(good, "fullchain.pem"), "utf8") === first, result.stderr);
  result = tool(good, ["--force"]);
  const ca = readFileSync(join(good, "fullchain.pem"), "utf8");
  check("tls-tool rotates with --force", result.status === 0 && ca !== first, result.stderr);
  check("tls-tool refuses production", tool(dir("prod-refused"), [], { APP_ENV: "production" }).status !== 0);
  result = tool(good, [], { TLS_SERVER_NAME: "other.booking.test" });
  check("tls-tool does not silently replace a pair for another name", result.status !== 0);

  must(["network", "create", id]);
  start("echo", ["--network-alias", "api", "--network-alias", "web", "--user", "node", nodeImage, "node", "-e", echo]);
  const nginx = start("nginx", [...hardened, ...envArgs(localEnv), "-v", `${good}:/etc/nginx/tls:ro`,
    "-p", `127.0.0.1:${HTTPS}:8443`, "-p", `127.0.0.1:${HTTP}:8080`, nginxImage]);
  check("nginx starts read-only and nonroot", await ready(nginx), docker(["logs", nginx]).stderr);

  const smoke = docker(["--version"]) && spawnSync(process.execPath, [join(root, "scripts/smoke.mjs")], {
    env: { ...process.env, ...localEnv, HTTP_HOST_PORT: String(HTTP), SMOKE_CA_FILE: join(good, "fullchain.pem"), SMOKE_CONNECT_HOST: "127.0.0.1" },
    encoding: "utf8",
  });
  console.log(smoke.stdout.trim().replace(/^/gm, "  "));
  check("gateway smoke against echo upstream", smoke.status === 0, smoke.stderr);

  const forged = {
    host: `localhost:${HTTPS}`,
    "x-forwarded-host": "evil.test",
    "x-forwarded-proto": "http",
    "x-forwarded-port": "1",
    "x-forwarded-for": "203.0.113.9",
    "x-real-ip": "203.0.113.9",
    "x-request-id": "forged",
    forwarded: "for=203.0.113.9;host=evil.test",
  };
  const api = JSON.parse((await get(ca, "/api/v1/echo?token=query-secret", forged)).body);
  const h = api.headers;
  check("/api/ goes to api with path and query preserved", api.port === 8081 && api.url === "/api/v1/echo?token=query-secret");
  check("Host and X-Forwarded-* are overwritten",
    h.host === `localhost:${HTTPS}` && h["x-forwarded-host"] === `localhost:${HTTPS}` &&
    h["x-forwarded-proto"] === "https" && h["x-forwarded-port"] === String(HTTPS), JSON.stringify(h));
  check("client address and request id cannot be forged",
    !h["x-forwarded-for"].includes("203.0.113.9") && h["x-real-ip"] !== "203.0.113.9" &&
    h["x-request-id"] !== "forged" && !h.forwarded);
  check("other paths go to web", JSON.parse((await get(ca, "/reservar", { host: `localhost:${HTTPS}` })).body).port === 3000);
  const logs = docker(["logs", nginx]);
  const text = `${logs.stdout}${logs.stderr}`;
  check("logs contain no query, path or forged data", !/query-secret|\/api\/v1|evil\.test|203\.0\.113/.test(text));

  refuses("injection in server name", good, { ...localEnv, NGINX_SERVER_NAME: "localhost;return" }, "NGINX_SERVER_NAME");
  refuses("newline in origin", good, { ...localEnv, PUBLIC_BASE_URL: `${localEnv.PUBLIC_BASE_URL}\nreturn 200;` }, "PUBLIC_BASE_URL");
  refuses("origin with a path", good, { ...localEnv, PUBLIC_BASE_URL: `${localEnv.PUBLIC_BASE_URL}/x` }, "PUBLIC_BASE_URL");
  refuses("mismatched port", good, { ...localEnv, NGINX_CANONICAL_PORT: "8443" }, "NGINX_CANONICAL_AUTHORITY");
  refuses("production with local TLS mode", good, { ...localEnv, APP_ENV: "production" }, "requires TLS_MODE=trusted-ca");
  refuses("production on localhost", good, { ...localEnv, APP_ENV: "production", TLS_MODE: "trusted-ca" }, "real domain");
  refuses("placeholder domain", good, domainEnv("appointments.example.com"), "real domain");
  refuses("SAN mismatch", good, domainEnv("app.booking.test"), "SAN does not cover");
  refuses("missing certificate", dir("empty"), localEnv, "missing");

  const selfSigned = dir("self-signed");
  tool(selfSigned, [], { TLS_SERVER_NAME: "app.booking.test" });
  refuses("self-signed certificate in trusted-ca mode", selfSigned, domainEnv("app.booking.test"), "not valid under a trusted CA");

  const mismatched = dir("mismatched");
  tool(mismatched);
  openssl(mismatched, "openssl genrsa -out privkey.pem 2048 2>/dev/null");
  refuses("mismatched key", mismatched, localEnv, "does not match");

  const expired = dir("expired");
  openssl(expired, `openssl req -x509 -newkey rsa:2048 -nodes -keyout privkey.pem -out fullchain.pem -subj /CN=localhost \
    -addext subjectAltName=DNS:localhost -not_before 20200101000000Z -not_after 20200102000000Z 2>/dev/null`);
  refuses("expired certificate", expired, localEnv, "expired");

  // Positive trusted-ca path with a throwaway CA mounted as the container trust store.
  const issued = dir("issued");
  openssl(issued, `
    openssl req -x509 -newkey rsa:2048 -nodes -keyout ca-key.pem -out ca.pem -days 2 -subj /CN=test-ca 2>/dev/null
    openssl req -newkey rsa:2048 -nodes -keyout privkey.pem -out leaf.csr -subj /CN=app.booking.test 2>/dev/null
    printf 'subjectAltName=DNS:app.booking.test\\nbasicConstraints=CA:FALSE\\nextendedKeyUsage=serverAuth\\n' > ext
    openssl x509 -req -in leaf.csr -CA ca.pem -CAkey ca-key.pem -CAcreateserial -days 1 -extfile ext -out fullchain.pem 2>/dev/null`);
  const trusted = start("trusted", [...hardened, ...envArgs(domainEnv("app.booking.test")),
    "-v", `${issued}:/etc/nginx/tls:ro`, "-v", `${join(issued, "ca.pem")}:/etc/ssl/certs/ca-certificates.crt:ro`, nginxImage]);
  check("starts in trusted-ca mode with a CA-issued certificate", await ready(trusted), docker(["logs", trusted]).stderr);
  const hsts = docker(["exec", trusted, "sh", "-c", "grep -c 'max-age=31536000' /tmp/site.conf"]);
  check("HSTS configured only in trusted-ca mode",
    hsts.status === 0 && docker(["exec", nginx, "grep", "-q", "max-age", "/tmp/site.conf"]).status === 1);
  check("nginx -t works for certificate reload", docker(["exec", nginx, "nginx", "-e", "stderr", "-t"]).status === 0);
} catch (error) {
  check("ingress test run", false, error.message);
} finally {
  for (const name of containers) docker(["rm", "-f", name]);
  docker(["network", "rm", id]);
  rmSync(work, { recursive: true, force: true });
}
console.log(`ingress: ${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
