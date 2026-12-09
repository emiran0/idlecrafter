#!/usr/bin/env bash
# The only thing CI can run on a deploy host (INFRA §4, D52). Installed as the forced command
# of the `deploy` user's key, next to compose.yml and .env in the stack directory:
#
#   command="/opt/idlecrafter/deploy.sh",no-port-forwarding,no-agent-forwarding,no-pty,no-X11-forwarding ssh-ed25519 AAAA… ci-deploy
#
# Accepted commands (from $SSH_ORIGINAL_COMMAND, or the arguments when run by hand):
#   deploy <tag>   tag = vMAJOR.MINOR.PATCH or sha-<7–40 hex>
#   rollback       back to the tag before the last successful deploy
#   status         current tag and the API container's health
#
# A deploy pulls the image, recreates the API (migrations run at startup), waits for the
# container to be healthy and runs `api healthcheck` inside it. On any failure the previous
# tag is brought back the same way and the script exits non-zero. Everything is appended to
# deploy.log.
set -euo pipefail
umask 077

cd "$(dirname "$(readlink -f "$0")")"
readonly ENV_FILE=.env PREV_FILE=.previous-tag LOG_FILE=deploy.log
readonly TAG_RE='^(v[0-9]+\.[0-9]+\.[0-9]+|sha-[0-9a-f]{7,40})$'
readonly HEALTH_TIMEOUT_SECS=${HEALTH_TIMEOUT_SECS:-180}

log() { printf '%s %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" | tee -a "$LOG_FILE" >&2; }
die() { log "refused: $*"; exit 64; }

current_tag() { sed -n 's/^IMAGE_TAG=//p' "$ENV_FILE" | tail -n 1; }

set_tag() {
  # $1 is validated against TAG_RE before it gets here.
  if grep -q '^IMAGE_TAG=' "$ENV_FILE"; then
    sed -i "s/^IMAGE_TAG=.*/IMAGE_TAG=$1/" "$ENV_FILE"
  else
    printf 'IMAGE_TAG=%s\n' "$1" >>"$ENV_FILE"
  fi
}

# Waits until the API container reports healthy; fails if it stops or the time runs out.
wait_healthy() {
  local deadline=$((SECONDS + HEALTH_TIMEOUT_SECS)) cid state
  while ((SECONDS < deadline)); do
    cid=$(docker compose ps -q api 2>/dev/null || true)
    if [[ -n "$cid" ]]; then
      state=$(docker inspect -f '{{.State.Status}}/{{if .State.Health}}{{.State.Health.Status}}{{end}}/{{.RestartCount}}' "$cid")
      case "$state" in
        running/healthy/*) return 0 ;;
        exited/* | dead/*) log "api container ${state%/*}"; return 1 ;;
      esac
      # restart: unless-stopped keeps a crashing API "restarting": give up after a few.
      if ((${state##*/} >= 3)); then
        log "api restarted ${state##*/} times; last logs:"
        docker compose logs --no-log-prefix --tail 5 api 2>&1 | tee -a "$LOG_FILE" >&2 || true
        return 1
      fi
    fi
    sleep 3
  done
  log "api not healthy after ${HEALTH_TIMEOUT_SECS}s"
  return 1
}

# Brings the stack up on the tag in .env and checks it. Pulls only the API image (the other
# images are pinned and pulled by `up` if missing), and only when asked: a rollback uses the
# previous image, which is already on the host, so a registry outage can't block it.
up_and_check() {
  if [[ "${1:-}" == pull ]]; then
    docker compose pull --quiet api || return 1
  fi
  docker compose up -d --remove-orphans &&
    wait_healthy &&
    docker compose exec -T api /app/api healthcheck
}

# Switches to $1; on failure goes back to $2. Returns 0 only if $1 is live and healthy.
switch_to() {
  local target=$1 fallback=$2
  set_tag "$target"
  if up_and_check pull; then
    log "live: $target"
    return 0
  fi
  log "failed: $target"
  if [[ -n "$fallback" && "$fallback" != "$target" ]]; then
    set_tag "$fallback"
    if up_and_check; then
      log "rolled back to $fallback"
    else
      log "ROLLBACK FAILED: $fallback is not healthy either; check the host"
      exit 2
    fi
  fi
  return 1
}

main() {
  local cmd=${SSH_ORIGINAL_COMMAND:-$*}
  # Plain words only: anything else is not one of ours.
  [[ "$cmd" =~ ^[a-z]+( [A-Za-z0-9.-]+)?$ ]] || die "malformed command"
  local action=${cmd%% *} arg=""
  [[ "$cmd" == *" "* ]] && arg=${cmd#* }

  exec 9>.deploy.lock
  flock -n 9 || die "another deploy is running"

  local current
  current=$(current_tag)
  case "$action" in
    deploy)
      [[ "$arg" =~ $TAG_RE ]] || die "bad tag '$arg'"
      log "deploy $arg (from ${current:-none})"
      if switch_to "$arg" "$current"; then
        [[ -n "$current" && "$current" != "$arg" ]] && printf '%s\n' "$current" >"$PREV_FILE"
        exit 0
      fi
      exit 1
      ;;
    rollback)
      [[ -z "$arg" ]] || die "rollback takes no argument"
      local prev
      prev=$(cat "$PREV_FILE" 2>/dev/null || true)
      [[ "$prev" =~ $TAG_RE ]] || die "no previous release recorded"
      log "rollback to $prev (from $current)"
      if switch_to "$prev" "$current"; then
        printf '%s\n' "$current" >"$PREV_FILE"
        exit 0
      fi
      exit 1
      ;;
    status)
      [[ -z "$arg" ]] || die "status takes no argument"
      printf 'tag: %s\nprevious: %s\n' "${current:-none}" "$(cat "$PREV_FILE" 2>/dev/null || echo none)"
      docker compose ps api
      ;;
    *) die "unknown command '$action'" ;;
  esac
}

main "$@"
