#!/usr/bin/env bash
# Replaces the container's Git with the pinned one, built from source.
set -euo pipefail

name="git-$GIT_VERSION"
place=$(mktemp -d)
cd "$place"
curl -fsSLO "https://mirrors.edge.kernel.org/pub/software/scm/git/$name.tar.xz"
echo "$GIT_SHA256  $name.tar.xz" | sha256sum --check --quiet
tar -xf "$name.tar.xz"
make -C "$name" -j4 prefix=/usr NO_GETTEXT=1 NO_TCLTK=1 NO_PERL=1 NO_EXPAT=1 install > build.log 2>&1 ||
	{ tail -40 build.log; exit 1; }
[ "$(git --version)" = "git version $GIT_VERSION" ]
