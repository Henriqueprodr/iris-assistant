#!/bin/sh
# The version lives in src-tauri/tauri.conf.json; package.json and Cargo.toml must match it.
# With a tag argument (v1.2.3) it must match that too. Run from anywhere.
set -e
cd "$(dirname "$0")/.."
V=$(plutil -extract version raw -o - src-tauri/tauri.conf.json 2>/dev/null || node -p 'require("./src-tauri/tauri.conf.json").version')
P=$(node -p 'require("./package.json").version')
C=$(sed -n 's/^version = "\(.*\)"/\1/p' src-tauri/Cargo.toml | head -1)
[ "$P" = "$V" ] || { echo "package.json is $P, tauri.conf.json is $V"; exit 1; }
[ "$C" = "$V" ] || { echo "Cargo.toml is $C, tauri.conf.json is $V"; exit 1; }
if [ -n "$1" ] && [ "${1#v}" != "$V" ]; then echo "tag $1 doesn't match version $V"; exit 1; fi
echo "$V"
