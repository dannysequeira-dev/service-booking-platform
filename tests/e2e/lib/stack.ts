import { spawnSync } from "node:child_process";
import { env, root } from "./env.ts";

/** Operator command in a one-off api container. Never starts, restarts or builds services. */
export function booking(...args: string[]): { status: number; output: string } {
  // The gate and stack.mjs pass configuration through the environment; a developer stack uses
  // compose's own default env file.
  const envFile = process.env.POSTGRES_PASSWORD ? ["--env-file", ".env.example"] : [];
  const result = spawnSync(
    "docker",
    ["compose", ...envFile, "-p", env.composeProject, "-f", "compose.yaml", "-f", "compose.dev.yaml",
      "run", "--rm", "--no-deps", "-T", "api", ...args],
    { cwd: root, encoding: "utf8" },
  );
  return { status: result.status ?? 1, output: `${result.stdout ?? ""}${result.stderr ?? ""}` };
}
