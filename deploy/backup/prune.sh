#!/usr/bin/env bash
# Weekly retention on the home Docker LXC (INFRA §5, D52): keep 7 daily, 4 weekly and 6 monthly
# snapshots, then prune. Runs where the REST server's data lives, with direct access to the
# repository directory: the VPS can't do this, because the REST server is append-only.
#
#   REPO_DIR=/srv/restic/idlecrafter RESTIC_PASSWORD_FILE=/root/.idlecrafter-restic ./prune.sh
set -euo pipefail

: "${REPO_DIR:?path to the idlecrafter repository inside the REST server data directory}"
: "${RESTIC_PASSWORD_FILE:?file holding the repository password}"
readonly RESTIC_IMAGE=restic/restic:0.20.0

docker run --rm \
  -v "$REPO_DIR":/repo \
  -v "$RESTIC_PASSWORD_FILE":/run/restic-password:ro \
  -e RESTIC_REPOSITORY=/repo -e RESTIC_PASSWORD_FILE=/run/restic-password \
  "$RESTIC_IMAGE" forget --tag idlecrafter --keep-daily 7 --keep-weekly 4 --keep-monthly 6 --prune
