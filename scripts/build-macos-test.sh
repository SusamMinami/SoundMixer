#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
APP="$ROOT/src-tauri/target/debug/bundle/macos/调音专家.app"
LOCAL_UPDATER_KEY="$ROOT/.tooling/updater/soundmixer.key"

export PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.2}"
export TUNING_EXPERT_DEV_AUTH="${TUNING_EXPERT_DEV_AUTH:-pro}"
export APPLE_SIGNING_IDENTITY="${APPLE_SIGNING_IDENTITY:--}"

if [ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ] && [ -f "$LOCAL_UPDATER_KEY" ]; then
  export TAURI_SIGNING_PRIVATE_KEY
  TAURI_SIGNING_PRIVATE_KEY=$(cat "$LOCAL_UPDATER_KEY")
  export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}"
fi

if [ -z "${TUNING_EXPERT_MOBILE_URL:-}" ]; then
  printf '%s\n' \
    "warning: TUNING_EXPERT_MOBILE_URL is unset; phone pairing will use the production placeholder."
fi

cd "$ROOT"
npm run tauri -- build --debug --bundles app
codesign --verify --deep --strict --verbose=2 "$APP"

printf 'macOS test app: %s\n' "$APP"
