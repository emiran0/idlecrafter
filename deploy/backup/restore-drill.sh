#!/usr/bin/env bash
# Monthly restore drill (INFRA §5, D52), run on the staging host from the staging stack
# directory's backup/ folder. Takes the latest prod snapshot, restores it into a scratch
# database `restore_drill` on staging Postgres (staging's own data is never touched), checks
# that it is complete and current, drops it, and appends the result to RESTORE_LOG.md here.
# Copy that line into deploy/backup/RESTORE_LOG.md in the repo.
#
# Uses the same restic.env as backup.sh (read access is enough).
set -euo pipefail
umask 077

here=$(dirname "$(readlink -f "$0")")
stack=$(dirname "$here")
readonly RESTIC_IMAGE=restic/restic:0.20.0 DB=restore_drill
cd "$stack"

log() { printf '%s %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" >&2; }
restic() {
  docker run --rm -i --network host --env-file "$here/restic.env" "$RESTIC_IMAGE" "$@"
}
psql_q() { docker compose exec -T postgres psql -U idlecrafter -d "$1" -v ON_ERROR_STOP=1 -tAc "$2"; }

dump=$(mktemp "${TMPDIR:-/tmp}/idlecrafter-restore.XXXXXX")
cleanup() {
  rm -f "$dump"
  psql_q postgres "DROP DATABASE IF EXISTS $DB" >/dev/null 2>&1 || true
}

result=FAILED snapshot=none snap_time=none version=none users=- players=- audit=-
record() {
  local line
  line="| $(date -u +%Y-%m-%d) | $snapshot | $snap_time | $version | $users | $players | $audit | $result |"
  [[ -f "$here/RESTORE_LOG.md" ]] ||
    printf '| Date | Snapshot | Taken | Migration | Users | Players | Audit rows | Result |\n|---|---|---|---|---|---|---|---|\n' >"$here/RESTORE_LOG.md"
  printf '%s\n' "$line" >>"$here/RESTORE_LOG.md"
  printf '%s\n' "$line"
}
trap 'record; cleanup' EXIT

log "finding the latest snapshot"
json=$(restic snapshots --tag idlecrafter --latest 1 --json)
snapshot=$(grep -o '"short_id":"[0-9a-f]*"' <<<"$json" | tail -n 1 | cut -d'"' -f4)
snap_time=$(grep -o '"time":"[^"]*"' <<<"$json" | tail -n 1 | cut -d'"' -f4 | cut -c1-19)
[[ -n "$snapshot" ]] || { log "no snapshot found"; exit 1; }
log "restoring $snapshot ($snap_time)"
restic dump --tag idlecrafter "$snapshot" /idlecrafter.dump >"$dump"

psql_q postgres "DROP DATABASE IF EXISTS $DB" >/dev/null
psql_q postgres "CREATE DATABASE $DB" >/dev/null
docker compose exec -T postgres pg_restore -U idlecrafter -d "$DB" --no-owner --exit-on-error <"$dump"

# Every migration recorded as applied, and the core tables readable.
failed=$(psql_q "$DB" "SELECT count(*) FROM _sqlx_migrations WHERE NOT success")
version=$(psql_q "$DB" "SELECT max(version) FROM _sqlx_migrations")
users=$(psql_q "$DB" "SELECT count(*) FROM users")
players=$(psql_q "$DB" "SELECT count(*) FROM players")
audit=$(psql_q "$DB" "SELECT count(*) FROM audit_log")
staging_version=$(psql_q idlecrafter "SELECT max(version) FROM _sqlx_migrations")

if [[ "$failed" == 0 && -n "$version" ]]; then
  result=OK
  [[ "$version" == "$staging_version" ]] || result="OK (staging is at migration $staging_version)"
fi
log "restore drill: $result"
[[ "$result" == OK* ]]
