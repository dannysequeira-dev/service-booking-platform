# Continuous integration

Owner decision (2026-12-16): GitHub Actions is authorized for verification. This replaces the earlier
"no GitHub Actions" rule in the original blueprint.

`.github/workflows/ci.yml` runs on pull requests and on pushes to `main`:

1. `node scripts/ci-setup.mjs` (locked dependencies, Playwright Chromium)
2. `node scripts/quality.mjs`, the same gate as `pnpm quality` locally

Rules:
- Standard GitHub-hosted Linux runners only.
- `permissions: contents: read`; no repository secrets (the gate generates throwaway values).
- Third-party actions are pinned to full commit SHAs. Update a pin only after reviewing the release.
- The only artifact is `.artifacts/quality.json`, kept 3 days. No logs, traces or screenshots.
- CI never publishes images or deploys. Running the application needs only Docker Compose.
