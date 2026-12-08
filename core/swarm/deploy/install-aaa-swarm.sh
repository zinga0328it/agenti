#!/bin/sh
set -eu

if [ "$(id -u)" -ne 0 ]; then
    printf '%s\n' 'Run this installer as root.' >&2
    exit 1
fi

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_dir=$(CDPATH= cd -- "$script_dir/.." && pwd)
binary="$repo_dir/target/release/swarm"
binary_dest=/usr/local/libexec/aaa-swarm-mcp/swarm
key_source=/home/aaa/.config/ale-swarm/aaa-v1/zinga_public.key
key_dest=/var/lib/aaa-swarm-executor/.config/ale-swarm/aaa-v1/zinga_public.key
executor_source="$script_dir/aaa-swarm-execute.py"
executor_dest=/usr/local/libexec/aaa-swarm-execute

if [ ! -x "$binary" ]; then
    printf 'Release binary missing: %s\n' "$binary" >&2
    exit 1
fi
if [ ! -r "$key_source" ]; then
    printf 'AAA trust key missing: %s\n' "$key_source" >&2
    exit 1
fi
if [ ! -f "$executor_source" ]; then
    printf 'AAA executor source missing: %s\n' "$executor_source" >&2
    exit 1
fi
getent passwd aaa-swarm-executor >/dev/null
getent group aaa >/dev/null

backup_if_present() {
    path=$1
    if [ -e "$path" ]; then
        cp -a "$path" "$path.backup.$(date -u +%Y%m%dT%H%M%SZ)"
    fi
}

install -d -o aaa-swarm-executor -g aaa-swarm-executor -m 0750 /var/lib/aaa-swarm
install -d -o aaa-swarm-executor -g aaa-swarm-executor -m 0700 \
    /var/lib/aaa-swarm-executor/.config/ale-swarm/aaa-v1
install -d -o root -g root -m 0755 /usr/local/libexec/aaa-swarm-mcp
backup_if_present "$binary_dest"
install -o root -g root -m 0755 "$binary" "$binary_dest"
backup_if_present "$executor_dest"
install -o root -g root -m 0755 "$executor_source" "$executor_dest"
install -o aaa-swarm-executor -g aaa-swarm-executor -m 0644 "$key_source" "$key_dest"

for unit in aaa-swarm-bootstrap.service aaa-swarm-mcp.socket aaa-swarm-mcp@.service; do
    destination="/etc/systemd/system/$unit"
    backup_if_present "$destination"
    install -o root -g root -m 0644 "$script_dir/systemd/$unit" "$destination"
done

systemctl daemon-reload
systemctl enable --now aaa-swarm-bootstrap.service
systemctl enable --now aaa-swarm-mcp.socket
systemctl is-active --quiet aaa-swarm-bootstrap.service
systemctl is-active --quiet aaa-swarm-mcp.socket
printf '%s\n' 'AAA Swarm bootstrap and MCP socket are enabled.'