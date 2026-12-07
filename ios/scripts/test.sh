#!/usr/bin/env bash
# Runs every iOS test in one xcodebuild session: the app's test plan includes the app tests,
# the UI tests and every Swift package's tests (the workspace makes package test targets
# visible to the plan). Usage: scripts/test.sh [simulator name]
set -euo pipefail
cd "$(dirname "$0")/.."

SIM="${1:-${IOS_SIMULATOR:-iPhone 17}}"
# CI passes IOS_DESTINATION (a simulator id); locally a name is enough.
DEST="${IOS_DESTINATION:-platform=iOS Simulator,name=${SIM}}"
DERIVED="${DERIVED_DATA:-$PWD/.build/DerivedData}"

xcodebuild -workspace IdleCrafter.xcworkspace -scheme "IdleCrafter (Local)" \
    -destination "$DEST" -derivedDataPath "$DERIVED" -skipPackagePluginValidation -quiet test
echo "✔ all iOS tests passed"
