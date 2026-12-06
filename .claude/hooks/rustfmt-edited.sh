#!/usr/bin/env bash
# PostToolUse hook: format an edited .rs file with rustfmt (picks up rustfmt.toml).
# Never fails the tool call: formatting problems surface in `cargo fmt --check` instead.

path="$(jq -r '.tool_response.filePath // .tool_input.file_path // empty')"
case "$path" in
  *.rs) ;;
  *) exit 0 ;;
esac
[ -f "$path" ] || exit 0

rustfmt_bin="$(command -v rustfmt || echo "$HOME/.cargo/bin/rustfmt")"
[ -x "$rustfmt_bin" ] || exit 0

cd "$(dirname "$path")" && "$rustfmt_bin" --edition 2024 "$path" >/dev/null 2>&1 || true
exit 0
