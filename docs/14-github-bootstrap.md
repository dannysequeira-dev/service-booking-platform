# 14. Repository bootstrap (Windows PowerShell 7)

Repository: https://github.com/dannysequeira-dev/service-booking-platform
Confirmed name; business branding is independent. Public repository, not a statement of open-source licensing. No license grant is selected here; owner decides after reviewing commercialization, repository visibility, dependency licensing and counsel as appropriate. Users of public GitHub repos can view and fork under GitHub's terms. Do not commit secrets, private certificates, client information, private upstream sources or production configuration.

## 1. Before the first push

In GitHub > Settings > General:
- Description: A self-hosted service booking platform for appointment scheduling, customer management and professional availability, built with Rust, Next.js and PostgreSQL.
- Topics (via repository About): rust, nextjs, postgresql, docker, nginx, booking-system, appointment-scheduling, self-hosted, neshel-ui.
- Issues enabled; Wiki and Discussions off; Projects optional.
- Squash merge only; disable merge commits and rebase merging; automatically delete merged head branches.
- Do not add a README/license from the GitHub UI if the remote is still empty; the blueprint has its own README.
- Settings > Actions > General: allow actions from GitHub and `pnpm/action-setup` only, default workflow permissions read-only, and require approval for outside-collaborator pull requests. (Updated 2026-12-16; the original blueprint disabled Actions. See docs/ci.md.)
- Settings > Security / Advanced Security (label may vary): turn on available secret scanning, push protection, dependency graph and dependency alerts. Do not turn on automatic dependency-update PRs by default.

## 2. Load the blueprint

Prerequisites: Git, recent Claude Code, Docker Desktop running in Linux-container mode, supported Node LTS with pnpm (Claude verifies exact version), and sufficient disk/RAM for the local stack. No host PostgreSQL server, local Rust installation or host Nginx is needed to run the final packaged application; developer gates may use installed Node/Rust or containerized tooling.

Download the current Appointment_Platform_Repository_Blueprint.zip to Downloads. Run from your preferred projects parent directory. Use the SSH URL if your GitHub SSH key works; otherwise use HTTPS with normal Git credentials. These instructions assume the remote is still empty. If it is no longer empty, stop and reconcile existing files; do not overwrite an existing checkout.

```powershell
git clone git@github.com:dannysequeira-dev/service-booking-platform.git
Set-Location service-booking-platform
Expand-Archive -LiteralPath "$HOME\Downloads\Appointment_Platform_Repository_Blueprint.zip" -DestinationPath .
Get-ChildItem -Force
git status --short
```

Verify README.md, CLAUDE.md, AGENTS.md, .claude/ and docs/ are directly in the repo root, not an extra subfolder. The archive filename is historical; repository name is service-booking-platform. Review the staged files before publishing; no runtime source or live credentials are included.

```powershell
git add --all
git diff --cached --stat
git diff --cached --check
# If the review is satisfactory, create/publish the owner-authorized foundation:
git commit -m "docs: establish service booking platform blueprint"
git branch -M main
git push -u origin main
```

If the first push fails or the remote has changed, do not force-push. Inspect and reconcile. The owner performs the first push, not an automated agent.

## 3. Protect main after it exists

Settings > Rules > Rulesets > New branch ruleset (or classic branch protection where available):
- Name: protect-main; enforcement Active; target only main.
- Block force pushes and restrict deletions.
- Require a pull request before merging; set required approvals to 0 during solo development (do not add an approval rule that blocks the only owner).
- Require linear history; allow only squash merge via repository settings.
- After the `quality` job has passed on GitHub at least once, the owner may make it a required status check. Do not configure a check name that does not exist.
- Do not add restrict-updates or broad bypass rules. Do not apply this to feature branches.
- Review effective rules and the default branch main before leaving settings. If the account cannot use rulesets, use equivalent protections where available and record exceptions.

Local policy: run the actual quality and image gates, attach evidence to the PR; a PR alone does not prove validation. Owner merges manually after review. No protected branch changes, automatic merges, direct implementation push or history rewriting by Claude.

## 4. Launch local implementation

```powershell
git switch -c feat/mvp
git status --short
docker version
docker compose version
node --version
pnpm --version
claude --version
claude --model opusplan
```

Paste the prompt in docs/15-claude-kickoff.md. Approve Claude's bounded local plan via its ordinary plan approval UI. Review marketplace/plugin trust separately; no broad permission bypass. Missing optional plugins/Graphify do not prevent the core implementation. No push/merge/deploy until the owner authorizes it.

References:
- https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/enabling-features-for-your-repository/managing-github-actions-settings-for-a-repository
- https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/available-rules-for-rulesets
- https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/licensing-a-repository
