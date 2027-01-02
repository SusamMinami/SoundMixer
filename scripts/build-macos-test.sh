#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
APP="$ROOT/src-tauri/target/debug/bundle/macos/调音专家.app"

export PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.2}"
export TUNING_EXPERT_DEV_AUTH="${TUNING_EXPERT_DEV_AUTH:-pro}"
export APPLE_SIGNING_IDENTITY="${APPLE_SIGNING_IDENTITY:--}"

sh "$ROOT/scripts/build-macos-manual-bundle.sh"

printf 'macOS test app: %s\n' "$APP"
