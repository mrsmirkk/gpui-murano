#!/usr/bin/env bash
# Runs the glass example in the iOS simulator: the smoke test packages `ios.rs`, so this puts the
# example in its place. Only for disposable checkouts.
set -euo pipefail

sed 's|"example_support/fonts.rs"|"../../gpui/examples/example_support/fonts.rs"|' \
    crates/gpui/examples/glass.rs > crates/gpui_platform_ios/examples/ios.rs
bash .github/scripts/ios-simulator-smoke.sh
