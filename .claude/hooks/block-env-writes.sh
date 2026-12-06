#!/usr/bin/env bash
# PreToolUse hook: refuse file writes to .env* (secrets). .env.example is allowed.
# Exit 2 blocks the tool call and shows stderr to Claude.
set -euo pipefail

path="$(jq -r '.tool_input.file_path // .tool_input.notebook_path // empty')"
[ -z "$path" ] && exit 0

name="$(basename "$path")"
case "$name" in
  .env.example) exit 0 ;;
  .env|.env.*)
    echo "Blocked: writing to '$name' is not allowed (golden rule 8: never commit secrets). Edit .env.example instead, or ask the user to change their .env." >&2
    exit 2
    ;;
esac
exit 0
