#!/bin/sh
set -eu

if [ "$(id -u)" -ne 0 ]; then
    printf '%s\n' 'Run this installer as root.' >&2
    exit 1
fi

binary=${1:-}
destination=/usr/local/libexec/zinga-identity-v1
if [ -z "$binary" ] || [ ! -x "$binary" ]; then
    printf 'Usage: %s /absolute/path/to/zinga-identity-v1\n' "$0" >&2
    exit 1
fi
case "$binary" in
    /*) ;;
    *) printf '%s\n' 'Binary path must be absolute.' >&2; exit 1 ;;
esac
if [ ! -x "$destination" ]; then
    printf 'Installed wire server missing: %s\n' "$destination" >&2
    exit 1
fi

backup="$destination.backup-aaa20-$(date -u +%Y%m%dT%H%M%SZ)"
temporary="$destination.new.$$"
cp -a "$destination" "$backup"
install -o root -g root -m 0755 "$binary" "$temporary"
mv -f "$temporary" "$destination"
printf 'Installed %s; previous binary: %s\n' "$destination" "$backup"