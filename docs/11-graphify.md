# 11. Graphify: local repository navigation

Match EBENYRA's conservative local workflow. Graphify is an optional developer tool, never a runtime dependency or proof of correctness. The official package is `graphifyy` (double y), CLI `graphify` (Graphify-Labs/graphify). Use version 0.9.119 as initial pinned compatibility target because that is the version previously tested in EBENYRA; revalidate on this repo/OS before declaring live compatibility. See https://github.com/Graphify-Labs/graphify and docs/engineering/knowledge-graph.md in EBENYRA for origin of conservative policy; no dependency on that other repo.

## Install (owner, optional)

After reviewing package, on the owner's dev machine: `uv tool install graphifyy==0.9.119` (if uv available), then `graphify --version`. Owner may install from an isolated environment with pipx instead. Do NOT run generic `graphify install`, `graphify claude install`, `graphify hook install`, hosted Graphify MCP, global graph merge, watch, auto label, semantic extraction or live PostgreSQL extraction. Those can write settings/hooks or send data to a provider. The repository already has the local skill .claude/skills/graphify-local/SKILL.md. Graphify does not need a model provider for code-only parsing.

## Commands — same in PowerShell, Git Bash and Linux

```text
node scripts/graphify.mjs status
node scripts/graphify.mjs refresh
node scripts/graphify.mjs query "What connects booking to notifications?"
node scripts/graphify.mjs explain "AppointmentService"
node scripts/graphify.mjs path "BookingService" "NotificationWorker"
node scripts/graphify.mjs affected "AppointmentService"
```

Initialize Git and implement source before first refresh; blueprint alone contains mostly Markdown, which is intentionally not indexed. `refresh` does a full local code-only rebuild, no incremental-semantic reuse, with isolated generated output graphify-out/appointment-code-graph/ and per-run staging. It sets GRAPHIFY_BACKEND=none and disables query logging and labels, runs `extract . --code-only --force` and `cluster-only . --no-label --no-viz`. No automatically installed hooks. Scope .graphifyignore + .gitignore, allowed code paths only, no env/key/backups/logs/PII. Scope rules not a secret scanner; never place secrets in source. Source state fingerprint (Git tracked+unignored untracked file contents, config, graph digest, tool version) must match before queries; fail closed if absent/stale. Never run on production data. Query output bounded. Read graph findings as map not evidence; verify every edge in source. SQL, migrations, HTTP/REST cross-module events, docs, legal and dynamic runtime paths may be missing: read directly. No claiming graph confirms security or database invariants.

Wrapper supplied as repo tooling only, tested with isolated stub if real Graphify unavailable. Claude must verify actual commands against installed version when initialized, and never treat absence as app gate failure. If CLI unavailable or graph stale/unknown, use normal file search and report. Local graph artifacts ignored by Git and must be excluded from all Docker build contexts. Do not use graph data from other projects or send repository to hosted Graphify. If semantic/cloud use is ever desired, get explicit authorization of provider, scope and data handling.
