#!/bin/sh
# Rebuild Trundle from this checkout and start it. Uses your real settings,
# maps and rides; set TRUNDLE_DATA to a folder to keep a trial apart.
# To update the desktop icon's copy instead, use install-desktop.sh.
set -eu
cd "$(dirname "$0")/.."

# Only when the packages have changed since last time.
if ! cmp -s ui/package-lock.json ui/node_modules/.run-lock; then
    (cd ui && npm ci --no-audit --no-fund)
    cp ui/package-lock.json ui/node_modules/.run-lock
fi
cargo tauri build --no-bundle
# WebKitGTK probes the session's accessibility bus; when it is not running
# (common in minimal sessions) it prints dbind/a11y warnings. Trundle has no
# accessibility hooks, so turn the ATK bridge off.
export NO_AT_BRIDGE=1
exec target/release/trundle "$@"
