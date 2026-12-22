#!/usr/bin/env bash
# Renders the app's own pixel art (ios/art/*.toml) into the DesignSystem package and the app
# icon. Game icons and scenes come from content instead (docs/DESIGN_UI.md §3).
set -euo pipefail
cd "$(dirname "$0")/../.."
art=ios/Packages/DesignSystem/Sources/DesignSystem/Resources/Art
cargo run -q -p gen-icons -- --art ios/art/glyphs.toml --size 16x16 --out "$art/glyphs"
cargo run -q -p gen-icons -- --art ios/art/sprites.toml --size 32x32 --out "$art/sprites"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cargo run -q -p gen-icons -- --art ios/art/appicon.toml --size 32x32 --scale 32 --out "$tmp"
cp "$tmp/appicon.png" ios/IdleCrafter/Assets.xcassets/AppIcon.appiconset/AppIcon.png
