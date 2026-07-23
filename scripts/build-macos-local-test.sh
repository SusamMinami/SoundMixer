#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
LOCAL_HOST="${1:-${SOUNDMIXER_LOCAL_HOST:-}}"

if [ -z "$LOCAL_HOST" ]; then
  for interface in en0 en1 en2 en3 en4 en5; do
    LOCAL_HOST=$(ipconfig getifaddr "$interface" 2>/dev/null || true)
    [ -n "$LOCAL_HOST" ] && break
  done
fi

if [ -z "$LOCAL_HOST" ]; then
  printf '%s\n' 'No LAN IPv4 address found. Pass one as the first argument.' >&2
  exit 1
fi

export TUNING_EXPERT_MOBILE_URL="https://${LOCAL_HOST}:8443"
export TUNING_EXPERT_SIGNALING_URL='http://127.0.0.1:8765'
export TUNING_EXPERT_DEV_AUTH="${TUNING_EXPERT_DEV_AUTH:-pro}"

printf 'Building local macOS test app for %s\n' "$TUNING_EXPERT_MOBILE_URL"
exec "$ROOT/scripts/build-macos-test.sh"
