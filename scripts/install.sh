#!/bin/sh
# Installs Rook IDE for this user, from the folder this is in.
set -e
here=$(cd "$(dirname "$0")" && pwd)
exec "$here/notes/node/bin/node" "$here/install-app.mjs"
