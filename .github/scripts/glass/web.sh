#!/usr/bin/env bash
# Runs the glass example in Chromium with WebGPU and WebGL2 and saves screenshots of it.
# Usage: web.sh OUTPUT_DIRECTORY
set -euo pipefail

root="$(pwd -P)"
mkdir -p "$1"
out="$(cd "$1" && pwd -P)"
script/sync-lockfile crates/gpui_platform_web/examples/hello_web
npm install --silent --no-save --prefix "$RUNNER_TEMP/playwright" playwright@1
"$RUNNER_TEMP/playwright/node_modules/.bin/playwright" install --with-deps chromium > /dev/null
cp .github/scripts/glass/web.mjs "$RUNNER_TEMP/playwright/web.mjs"

cd crates/gpui_platform_web/examples/hello_web
export CARGO_PROFILE_DEV_DEBUG=0
# Build only the glass example, as the page's main module.
awk '
    /data-trunk.*data-bin=/ && !/data-bin="glass"/ { next }
    /data-bin="glass"/ { sub(/ data-type="worker"/, "") }
    { print }
' index.html > glass-index.html
trunk serve --config Trunk.toml glass-index.html --html-output index.html --locked \
    --dist "$RUNNER_TEMP/glass-dist" --open=false --no-autoreload --skip-version-check \
    > "$out/trunk.log" 2>&1 &
trap 'kill $(jobs -p) 2>/dev/null || true; rm -f "$root/crates/gpui_platform_web/examples/hello_web/glass-index.html"' EXIT
for _ in {1..900}; do
    [[ "$(curl --silent --output /dev/null --write-out '%{http_code}' http://127.0.0.1:8080/ || true)" == 200 ]] && break
    kill -0 %1 || { cat "$out/trunk.log"; exit 1; }
    sleep 1
done
node "$RUNNER_TEMP/playwright/web.mjs" "$out"
