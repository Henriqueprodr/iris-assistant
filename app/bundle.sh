#!/bin/sh
# Builds Iris.app into app/build/:
#   1. the on-device speech helper and the screen reader helper (Swift)
#   2. the windows (Vite + React) and the core (Rust, Tauri)
#
#   sh bundle.sh             build only, ad-hoc signed       -> build/Iris.app
#   sh bundle.sh --install   also install to /Applications and start it
#
# Settings come from the environment or a gitignored app/.env.local (see .env.example):
#   CODESIGN_IDENTITY  signing identity; "-" (ad-hoc) by default. A real identity keeps
#                      macOS permissions (Accessibility, Screen Recording...) across rebuilds.
#   IRIS_INSTALL=1     same as --install
#   IRIS_NO_LAUNCH=1   install without starting it
# When installed, the new build tells any older copy still running to quit, so exactly one runs.
set -e
cd "$(dirname "$0")"
[ -f .env.local ] && . ./.env.local
[ "$1" = "--install" ] && IRIS_INSTALL=1

need() { command -v "$1" >/dev/null 2>&1 || { echo "bundle.sh: $1 not found. $2"; exit 1; }; }
need swiftc "Install Xcode or the Command Line Tools: xcode-select --install"
need cargo "Install Rust from https://rustup.rs"
need npm "Install Node.js 20 or newer (https://nodejs.org)"
NODE_MAJOR=$(node -p 'process.versions.node.split(".")[0]')
[ "$NODE_MAJOR" -ge 20 ] || { echo "bundle.sh: Node.js 20 or newer is needed (found $(node -v))"; exit 1; }

ID="${CODESIGN_IDENTITY:--}"
MIN_MACOS=13.0
ARCH=$(uname -m)
OUT=build
APP_NAME=Iris
BUNDLE_ID=io.github.henriqueprodr.iris-assistant

mkdir -p src-tauri/resources/bin
swiftc -O -target "$ARCH-apple-macos$MIN_MACOS" -o src-tauri/resources/bin/stt-helper native/stt-helper.swift \
  -Xlinker -sectcreate -Xlinker __TEXT -Xlinker __info_plist -Xlinker native/stt-helper-Info.plist
codesign -s "$ID" -f -i "$BUNDLE_ID.stt-helper" src-tauri/resources/bin/stt-helper >/dev/null 2>&1 || true
swiftc -O -target "$ARCH-apple-macos$MIN_MACOS" -o src-tauri/resources/bin/look-helper native/look-helper.swift
codesign -s "$ID" -f -i "$BUNDLE_ID.look-helper" src-tauri/resources/bin/look-helper >/dev/null 2>&1 || true

[ -d node_modules ] || npm ci
npx tauri build --bundles app
BUILT="src-tauri/target/release/bundle/macos/$APP_NAME.app"
codesign --force --deep -s "$ID" "$BUILT" >/dev/null 2>&1 || true
rm -rf "$OUT/$APP_NAME.app"
mkdir -p "$OUT"
mv "$BUILT" "$OUT/$APP_NAME.app"
echo "Built $OUT/$APP_NAME.app (signed: $ID)"

[ -n "$IRIS_INSTALL" ] || exit 0

# Install: replace the copy in /Applications and refresh Launch Services and the icon cache,
# so no stray copies show up in Spotlight, Launchpad or Open With.
LSREG=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
DEST="/Applications/$APP_NAME.app"
if [ -d "$DEST" ]; then
  OTHER=$(plutil -extract CFBundleIdentifier raw "$DEST/Contents/Info.plist" 2>/dev/null || true)
  if [ "$OTHER" != "$BUNDLE_ID" ]; then
    echo "bundle.sh: $DEST belongs to another app ($OTHER); not replacing it. Your build is in $OUT/."
    exit 1
  fi
fi
"$LSREG" -u "$OUT/$APP_NAME.app" >/dev/null 2>&1 || true
rm -rf "$DEST"
mv "$OUT/$APP_NAME.app" "$DEST"
touch "$DEST" "$DEST/Contents/Resources/icon.icns"
"$LSREG" -f "$DEST" >/dev/null 2>&1 || true
CACHE_DIR="$(getconf DARWIN_USER_CACHE_DIR 2>/dev/null || true)"
[ -n "$CACHE_DIR" ] && rm -rf "${CACHE_DIR%/}/com.apple.iconservices" 2>/dev/null || true
killall iconservicesagent 2>/dev/null || true
echo "Installed $DEST"
if [ -z "$IRIS_NO_LAUNCH" ]; then
  # -n: a new copy even while an old one runs (it takes over); -g: in the background, no focus
  open -n -g "$DEST"
  sleep 5
  N=$(ps -axo args= | grep -cxF "$DEST/Contents/MacOS/iris" || true)
  if [ "$N" = "1" ]; then echo "Running the new build (1 copy)"; else echo "Warning: $N copies running"; fi
fi
