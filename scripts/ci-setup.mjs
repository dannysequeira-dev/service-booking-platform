#!/usr/bin/env node
// Host prerequisites the quality gate expects on a fresh machine: workspace dependencies and the
// Playwright Chromium build. Developers can run it too; it changes nothing in the repository.
import { execSync } from "node:child_process";

const run = (command) => execSync(command, { stdio: "inherit" });

run("pnpm install --frozen-lockfile");
run(`pnpm --filter "./tests/e2e" exec playwright install ${process.platform === "linux" ? "--with-deps " : ""}chromium`);
