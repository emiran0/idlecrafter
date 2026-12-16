#!/usr/bin/env bash
# Prod health for Uptime Kuma without going through Caddy (D52): every minute the API's
# own healthcheck runs inside its container, and a success is pushed to a Kuma push monitor.
# No push for a few minutes (API down, Docker down, VPS down) raises the alert.
# An HTTP monitor on https://idlecrafter.rezflixtv.com/healthz (D54) can replace or complement it.
set -euo pipefail
here=$(dirname "$(readlink -f "$0")")
# shellcheck source=/dev/null
source "$here/health-push.env" # KUMA_HEALTH_PUSH_URL=https://kuma…/api/push/<token>
cd /opt/idlecrafter
if docker compose exec -T api /app/api healthcheck; then
  curl -fsS --max-time 10 "$KUMA_HEALTH_PUSH_URL?status=up&msg=OK" >/dev/null
fi
