#!/bin/sh
set -eu

export GRAPHIFY_BACKEND=none GRAPHIFY_QUERY_LOG_DISABLE=1

graphify() {
	uvx --from 'graphifyy[mcp]==0.9.137' graphify "$@"
}

if [ "$#" -gt 0 ]; then
	graphify "$@"
	exit
fi

graphify extract . --code-only --cargo
graphify cluster-only . --no-viz
graphify export html --node-limit 20000
bun scripts/graphify-theme.mjs
