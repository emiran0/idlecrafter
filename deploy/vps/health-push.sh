#!/usr/bin/env bash
# Prod health for Uptime Kuma while there is no public URL (D20, D52): every minute the API's
# own healthcheck runs inside its container, and a success is pushed to a Kuma push monitor.
# No push for a few minutes (API down, Docker down, VPS down) raises the alert.
# Once the domain exists, replace this with an HTTP monitor on https://<domain>/healthz.
set -euo pipefail
here=$(dirname "$(readlink -f "$0")")
# shellcheck source=/dev/null
source "$here/health-push.env" # KUMA_HEALTH_PUSH_URL=https://kuma…/api/push/<token>
cd /opt/idlecrafter
if docker compose exec -T api /app/api healthcheck; then
  curl -fsS --max-time 10 "$KUMA_HEALTH_PUSH_URL?status=up&msg=OK" >/dev/null
fi
