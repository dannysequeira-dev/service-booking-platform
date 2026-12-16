---
name: repo-navigation
description: "Read repository efficiently, locate source and verify graph evidence."
---

# repo-navigation

Read README, CLAUDE and relevant contracts once. Prefer exact Grep/Glob and small bounded reads; only use a fresh local graph for broad dependency/impact questions. Never ingest graph.json or the whole repo. Return paths/symbols/line ranges and uncertainty. Never open .env, credentials, backups, logs containing personal data or production exports. See docs/11-graphify.md.
