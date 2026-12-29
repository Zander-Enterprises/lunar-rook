#!/usr/bin/env bash
# Installs what the jobs in this folder build with, in their Debian container.
set -euo pipefail

RUST_VERSION=1.99.1
BUN_VERSION=1.4.5

apt-get update -qq
apt-get install -y -qq --no-install-recommends \
	build-essential cmake clang curl file jq pkg-config zstd \
	libwebkit2gtk-4.1-dev libsoup-3.0-dev libgtk-3-dev \
	libayatana-appindicator3-dev librsvg2-dev libssl-dev > /dev/null
npm install --global --silent "bun@$BUN_VERSION"
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain "$RUST_VERSION"
echo "$HOME/.cargo/bin" >> "$GITHUB_PATH"
