#!/usr/bin/env bash
# Runs every iOS test: the app's test plan, then each Swift package's tests (xcodebuild only runs
# a local package's tests from the package itself). Usage: scripts/test.sh [simulator name]
set -euo pipefail
cd "$(dirname "$0")/.."

SIM="${1:-${IOS_SIMULATOR:-iPhone 17}}"
# CI passes IOS_DESTINATION (a simulator id); locally a name is enough.
DEST="${IOS_DESTINATION:-platform=iOS Simulator,name=${SIM}}"
DERIVED="${DERIVED_DATA:-$PWD/.build/DerivedData}"
FLAGS=(-destination "$DEST" -derivedDataPath "$DERIVED" -skipPackagePluginValidation -quiet)

echo "▸ app (IdleCrafter (Local))"
xcodebuild -project IdleCrafter.xcodeproj -scheme "IdleCrafter (Local)" "${FLAGS[@]}" test

for pkg in Packages/Core Packages/APIClient Packages/AssetCache Packages/GameContent \
           Packages/Realtime Packages/Features/AuthFeature; do
    name="$(basename "$pkg")"
    echo "▸ $name"
    (cd "$pkg" && xcodebuild -scheme "$name" "${FLAGS[@]}" test)
done
echo "✔ all iOS tests passed"
