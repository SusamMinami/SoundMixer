#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# Center the artwork at 824 pt on a 1024 pt macOS icon canvas.
sed 's/viewBox="0 0 1024 1024"/viewBox="0 0 1024 1024"><g transform="translate(100 100) scale(0.8046875)"/; s|</svg>|</g></svg>|' \
  assets/app-icon.svg > "$tmp/macos.svg"
node_modules/.bin/tauri icon "$tmp/macos.svg" -o "$tmp/icons"
cp "$tmp/icons/icon.icns" src-tauri/icons/icon.icns
