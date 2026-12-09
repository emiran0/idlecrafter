#!/usr/bin/env bash
# Nightly prod backup (INFRA §5, D52): pg_dump (custom format) straight into restic on the
# home Docker LXC's append-only REST server. Run from the prod stack directory's backup/ folder by
# systemd (systemd/idlecrafter-backup.timer). restic runs as a container: nothing to install.
#
# On success it pings the Uptime Kuma push monitor in KUMA_BACKUP_PUSH_URL (optional), so a
# backup that fails or never runs raises an alert.
set -euo pipefail
umask 077

here=$(dirname "$(readlink -f "$0")")
stack=$(dirname "$here")
readonly RESTIC_IMAGE=restic/restic:0.20.0
# shellcheck source=/dev/null
[[ -f "$here/backup.env" ]] && source "$here/backup.env"

cd "$stack"
log() { printf '%s %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" >&2; }

restic() {
  docker run --rm -i --network host \
    --env-file "$here/restic.env" \
    -e RESTIC_CACHE_DIR=/cache -v idlecrafter-restic-cache:/cache \
    --hostname idlecrafter-prod \
    "$RESTIC_IMAGE" "$@"
}

# First run only: create the repository (an append-only server allows this).
if ! restic cat config >/dev/null 2>&1; then
  log "initialising the restic repository"
  restic init
fi

# Dump to a file first: piping straight into restic would save a truncated dump as a valid
# snapshot if pg_dump died halfway.
dump=$(mktemp "${TMPDIR:-/tmp}/idlecrafter-dump.XXXXXX")
trap 'rm -f "$dump"' EXIT
log "dump started"
docker compose exec -T postgres pg_dump -U idlecrafter -d idlecrafter -Fc >"$dump"
log "dump finished ($(du -h "$dump" | cut -f1)), uploading"
restic backup --stdin --stdin-filename idlecrafter.dump --tag idlecrafter --tag pg_dump <"$dump"
log "backup finished"

restic snapshots --latest 1 --tag idlecrafter --compact

if [[ -n "${KUMA_BACKUP_PUSH_URL:-}" ]]; then
  curl -fsS --max-time 10 --retry 3 "$KUMA_BACKUP_PUSH_URL?status=up&msg=OK" >/dev/null ||
    log "could not reach the Uptime Kuma push URL"
fi
