import { spawnSync } from "node:child_process";
import { env, root } from "./env.ts";

const compose = (...args: string[]) => {
  // The gate and stack.mjs pass configuration through the environment; a developer stack uses
  // compose's own default env file.
  const envFile = process.env.POSTGRES_PASSWORD ? ["--env-file", ".env.example"] : [];
  const result = spawnSync(
    "docker",
    ["compose", ...envFile, "-p", env.composeProject, "-f", "compose.yaml", "-f", "compose.dev.yaml", ...args],
    { cwd: root, encoding: "utf8" },
  );
  return { status: result.status ?? 1, output: `${result.stdout ?? ""}${result.stderr ?? ""}` };
};

/** A brand new api container: only what lives in volumes survives. Disposable stacks only. */
export function recreateApi() {
  if (env.composeProject === "service-booking") throw new Error("refusing to recreate the development stack");
  return compose("up", "-d", "--no-deps", "--no-build", "--force-recreate", "--wait", "api");
}

/** Operator command in a one-off api container. Never starts, restarts or builds services. */
export function booking(...args: string[]) {
  return compose("run", "--rm", "--no-deps", "-T", "api", ...args);
}
