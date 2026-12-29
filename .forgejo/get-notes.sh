#!/usr/bin/env bash
# Puts the Notes program where the app's packages take it from.
#
# Usage: get-notes.sh <the built server, packed>
set -euo pipefail

to=src-tauri/resources/notes
rm -rf "$to"
mkdir -p "$to"
tar --zstd -xf "$1" -C "$to"

# The Node that the fork is made for comes with it.
version=$(cat "$to/NODE_VERSION")
name="node-v$version-linux-x64"
site="https://nodejs.org/dist/v$version"
curl -fsSLO "$site/$name.tar.xz"
curl -fsSL "$site/SHASUMS256.txt" | grep " $name.tar.xz\$" | sha256sum --check --quiet
mkdir -p "$to/node/bin"
tar -xf "$name.tar.xz" --strip-components=1 -C "$to/node" "$name/bin/node" "$name/LICENSE"
rm "$name.tar.xz"
