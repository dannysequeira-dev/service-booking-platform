# Backup and restore

## Back up (includes a restore drill)
`node scripts/backup.mjs` writes `backups/<timestamp>/` with `database.dump`, `media.tar`, row counts and
media checksums, then restores both into throwaway containers and compares. The running stack is only read.
Use `--project <name>` for a non-default compose project.

The database is dumped before the media archive. A photo replaced between the two steps can leave the
dump referencing a file that is not in the archive; back up during a quiet period.

The files are **not encrypted** and contain personal data. Before they leave the machine, encrypt them
(for example with `age` or `gpg`), restrict access, and apply the retention period approved for the business.
Scheduling (nightly) and off-site copies are the operator's responsibility.

## Restore into a new, empty installation
Restoring over an existing database destroys data; only restore into a new project.

1. `docker compose -f compose.yaml -f compose.dev.yaml -p restored up -d --wait db`
2. `docker compose -f compose.yaml -f compose.dev.yaml -p restored exec -T db sh -c 'pg_restore --exit-on-error --no-owner -U "$POSTGRES_USER" -d "$POSTGRES_DB"' < database.dump`
3. `docker run --rm -i -v restored_professional_media:/media postgres:17.12-bookworm tar -C /media -xf - < media.tar`
4. Start the rest of the stack and run `node scripts/smoke.mjs`.
5. **Re-apply erasures before opening access.** A restored backup brings back people anonymized after it was
   taken. Before restoring, if the running system is still reachable, list the fulfilled deletions:
   `SELECT id, client_id, resolved_at FROM privacy_requests WHERE request_type = 'deletion' AND status = 'fulfilled';`
   Also keep that list (IDs and dates only, no names) outside the database after each erasure, in case it is not.
   For every entry newer than the backup, file a deletion request for that client again, anonymize it through the
   admin privacy queue and record that it was done.

Use bash or `cmd` for the `<` redirections; PowerShell 7 does not pass binary input this way.
