#!/bin/sh
set -eu

mkdir -p "$ELAN_HOME"
cp -a --update=none /opt/elan-seed/. "$ELAN_HOME/"

if [ -n "${ALE_CODEX_AUTH_SOURCE:-}" ]; then
	mkdir -p "$CODEX_HOME"
	cp -a "$ALE_CODEX_AUTH_SOURCE"/. "$CODEX_HOME"/
	chmod -R go-rwx "$CODEX_HOME"
fi

exec "$@"