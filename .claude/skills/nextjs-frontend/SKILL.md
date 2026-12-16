---
name: nextjs-frontend
description: "Implement Next.js App Router, typed Rust API integration and secure responsive screens."
---

# nextjs-frontend

Read docs/06-frontend.md, API and design. Strict TypeScript, React 19 compatible Next, pnpm pinned, server components by default, small client boundaries. Browser same-origin /api/v1, SSR internal API forwards current request cookie only; no-store for auth/PII; no secrets in NEXT_PUBLIC. Generated typed API, localized stable errors, pending states, idempotency per booking intent, refresh 409. Customer self-service and staff routes; nav conditional but server authority. No duplicate auth or direct PostgreSQL from Next. Run lint/typecheck/unit/build and Playwright.
