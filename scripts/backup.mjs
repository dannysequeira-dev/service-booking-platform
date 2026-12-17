#!/usr/bin/env node
// Database + professional media backup, with a restore drill into throwaway containers.
//   node scripts/backup.mjs [--project service-booking]        create backups/<timestamp>/ and verify it
//   node scripts/backup.mjs --verify backups/<timestamp>       repeat the drill on an existing backup
// The source stack is only read. Output is NOT encrypted: encrypt it before it leaves this machine.
import { execFileSync, spawnSync } from "node:child_process";
import { closeSync, mkdirSync, openSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { randomBytes } from "node:crypto";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const image = "postgres:17.12-bookworm";
const args = process.argv.slice(2);
const option = (name, fallback) => (args.includes(name) ? args[args.indexOf(name) + 1] : fallback);
const project = option("--project", "service-booking");
const compose = ["compose", "-p", project, "-f", "compose.yaml", "-f", "compose.dev.yaml"];

const docker = (argv, options = {}) =>
  execFileSync("docker", argv, { cwd: root, encoding: "utf8", maxBuffer: 1 << 28, ...options });
const toFile = (file, argv) => {
  const fd = openSync(file, "wx", 0o600);
  try {
    docker(argv, { stdio: ["ignore", fd, "inherit"] });
  } finally {
    closeSync(fd);
  }
};
const fromFile = (file, argv) => docker(argv, { input: readFileSync(file) });

// Row count of every public table, plus a checksum per media file.
const COUNTS = `SELECT table_name || '=' || (xpath('/row/c/text()', query_to_xml(format('select count(*) as c from public.%I', table_name), false, true, '')))[1]::text FROM information_schema.tables WHERE table_schema = 'public' AND table_type = 'BASE TABLE' ORDER BY table_name`;
const PSQL = 'psql -At -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$POSTGRES_DB"';
const CHECKSUMS = "cd /media && find . -type f -exec sha256sum {} + | sort -k2";

function create() {
  const dir = join(root, "backups", new Date().toISOString().replace(/[:.]/g, "-"));
  mkdirSync(dir, { recursive: true });
  const volume = ["run", "--rm", "-v", `${project}_professional_media:/media:ro`, image];
  // Counts first: rows written during the dump can only make the restored copy larger.
  writeFileSync(join(dir, "counts.txt"), docker([...compose, "exec", "-T", "db", "sh", "-c", `${PSQL} -c "${COUNTS.replaceAll('"', '\\"').replaceAll("$", "\\$")}"`]));
  toFile(join(dir, "database.dump"), [...compose, "exec", "-T", "db", "sh", "-c", 'pg_dump -Fc -U "$POSTGRES_USER" "$POSTGRES_DB"']);
  writeFileSync(join(dir, "media.sha256"), docker([...volume, "sh", "-c", CHECKSUMS]));
  toFile(join(dir, "media.tar"), [...volume, "tar", "-C", "/media", "-cf", "-", "."]);
  return dir;
}

function verify(dir) {
  const id = `sbp-restore-${randomBytes(4).toString("hex")}`;
  const env = ["-e", "POSTGRES_PASSWORD=drill-only", "-e", "POSTGRES_USER=appointments", "-e", "POSTGRES_DB=appointments"];
  try {
    docker(["run", "-d", "--name", id, "--network", "none", ...env, image]);
    let ready = false;
    for (let attempt = 0; attempt < 60 && !ready; attempt += 1) {
      // TCP readiness: the init server listens on the socket only.
      ready = spawnSync("docker", ["exec", id, "pg_isready", "-h", "127.0.0.1", "-U", "appointments"]).status === 0;
      if (!ready) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 1000);
    }
    if (!ready) throw new Error("drill database did not start");
    fromFile(join(dir, "database.dump"), ["exec", "-i", id, "pg_restore", "--exit-on-error", "--no-owner", "-U", "appointments", "-d", "appointments"]);
    const parse = (text) => new Map(text.trim().split("\n").map((line) => line.split("=")));
    const restored = parse(docker(["exec", id, "psql", "-At", "-v", "ON_ERROR_STOP=1", "-U", "appointments", "-d", "appointments", "-c", COUNTS]));
    const expected = parse(readFileSync(join(dir, "counts.txt"), "utf8"));
    const short = [...expected].filter(([table, count]) => !["rate_limits", "sessions", "identity_tokens"].includes(table) && Number(restored.get(table) ?? -1) < Number(count));
    if (short.length) throw new Error(`restored tables are missing rows: ${short.map(([t]) => t).join(", ")}`);
    const media = fromFile(join(dir, "media.tar"), ["run", "--rm", "-i", image, "sh", "-c", `mkdir -p /media && tar -C /media -xf - && ${CHECKSUMS}`]);
    if (media !== readFileSync(join(dir, "media.sha256"), "utf8")) throw new Error("restored media differs from the backup");
    console.log(`restore drill passed: ${expected.size} tables, ${media.split("\n").filter(Boolean).length} media files`);
  } finally {
    spawnSync("docker", ["rm", "-f", "-v", id], { stdio: "ignore" });
  }
}

const existing = option("--verify");
const dir = existing ? resolve(root, existing) : create();
verify(dir);
console.log(`backup: ${dir}`);
