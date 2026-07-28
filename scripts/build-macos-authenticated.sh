#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
APP="$ROOT/src-tauri/target/debug/bundle/macos/调音专家.app"
PUBLIC_KEY_FILE="$ROOT/.tooling/license-keys/license-public.base64url"
LOCAL_UPDATER_KEY="$ROOT/.tooling/updater/soundmixer.key"

if [ ! -f "$PUBLIC_KEY_FILE" ]; then
  printf 'Missing license public key: %s\n' "$PUBLIC_KEY_FILE" >&2
  printf 'Run: node scripts/generate-license-key.mjs\n' >&2
  exit 1
fi

export PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.2}"
export APPLE_SIGNING_IDENTITY="${APPLE_SIGNING_IDENTITY:--}"
export TUNING_EXPERT_API_URL="${TUNING_EXPERT_API_URL:-https://tuning-expert-auth.soundmixer-lab.workers.dev}"
export TUNING_EXPERT_LICENSE_PUBLIC_KEY
TUNING_EXPERT_LICENSE_PUBLIC_KEY=$(cat "$PUBLIC_KEY_FILE")
unset TUNING_EXPERT_DEV_AUTH

if [ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ] && [ -f "$LOCAL_UPDATER_KEY" ]; then
  export TAURI_SIGNING_PRIVATE_KEY
  TAURI_SIGNING_PRIVATE_KEY=$(cat "$LOCAL_UPDATER_KEY")
  export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}"
fi

cd "$ROOT"
npm run tauri -- build --debug --bundles app
codesign --verify --deep --strict --verbose=2 "$APP"

printf 'Authenticated macOS app: %s\n' "$APP"
printf 'Auth API: %s\n' "$TUNING_EXPERT_API_URL"
