#!/bin/sh
# Shared manual-only debug bundler. Do not use or produce updater signatures.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
APP="$ROOT/src-tauri/target/debug/bundle/macos/调音专家.app"
ARCHIVE="$APP.tar.gz"
SIGNATURE="$ARCHIVE.sig"

# Local manual tests need only the platform code signature. Ignore any updater
# signing variables inherited from a release shell; never load legacy keys.
unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD
unset CARGO_TARGET_DIR

# Keep prior generated updater artifacts for inspection, but take them out of
# the manual app's output directory so they cannot be mistaken for this build.
if [ -e "$ARCHIVE" ] || [ -L "$ARCHIVE" ] || [ -e "$SIGNATURE" ] || [ -L "$SIGNATURE" ]; then
  for old in "$ARCHIVE" "$SIGNATURE"; do
    if [ -L "$old" ] || { [ -e "$old" ] && [ ! -f "$old" ]; }; then
      printf 'Refusing unexpected old updater output: %s\n' "$old" >&2
      exit 1
    fi
  done
  saved=$(mktemp -d "$ROOT/src-tauri/target/debug/legacy-updater.XXXXXX")
  for old in "$ARCHIVE" "$SIGNATURE"; do
    if [ -f "$old" ]; then mv "$old" "$saved/"; fi
  done
  printf 'Previous updater outputs preserved outside bundle directory: %s\n' "$saved"
fi

cd "$ROOT"
npm run tauri -- build --debug --bundles app --config '{"bundle":{"createUpdaterArtifacts":false}}'
if [ -e "$ARCHIVE" ] || [ -L "$ARCHIVE" ] || [ -e "$SIGNATURE" ] || [ -L "$SIGNATURE" ]; then
  printf 'Manual build unexpectedly emitted updater artifacts; do not distribute as updates.\n' >&2
  exit 1
fi
codesign --verify --deep --strict --verbose=2 "$APP"
printf 'Manual-only macOS app (no updater artifact): %s\n' "$APP"
