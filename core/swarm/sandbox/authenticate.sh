#!/usr/bin/env bash
set -euo pipefail

profile=${1:-}
method=${2:-device}
case "$profile" in
    codex)
        cli=/opt/node/bin/codex
        ;;
    security)
        cli=/opt/node/bin/codex-security
        ;;
    *)
        printf 'Usage: %s {codex|security}\n' "$0" >&2
        exit 2
        ;;
esac
    case "$method" in
        device) login_args=(login --device-auth) ;;
        api-key) login_args=(login --with-api-key) ;;
        access-token) login_args=(login --with-access-token) ;;
        *)
        printf 'Auth method must be device, api-key, or access-token.\n' >&2
        exit 2
        ;;
    esac

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
image=ale-swarm-dev:latest
network=ale-swarm-openai-internal
auth_dir="/home/ale/einstein/.ale-swarm/auth/$profile"
proxy_name="ale-swarm-auth-proxy-${$}-${RANDOM}"
uid=$(id -u)
gid=$(id -g)
umask 077

if ! docker image inspect "$image" >/dev/null 2>&1; then
    docker build --tag "$image" --file "$script_dir/Dockerfile" "$script_dir"
fi

internal=$(docker network inspect --format '{{.Internal}}' "$network" 2>/dev/null || true)
if [[ -z "$internal" ]]; then
    docker network create --driver bridge --internal "$network" >/dev/null
elif [[ "$internal" != true ]]; then
    printf 'Refusing to use a non-internal executor network.\n' >&2
    exit 1
fi

mkdir -p "$auth_dir"
if [[ -L "$auth_dir" ]]; then
    printf 'Authentication directory must not be a symlink.\n' >&2
    exit 1
fi
chmod 700 "$auth_dir"

cleanup() {
    docker rm --force "$proxy_name" >/dev/null 2>&1 || true
}
trap cleanup EXIT

docker run --detach --rm \
    --name "$proxy_name" \
    --network bridge \
    --read-only \
    --user 65534:65534 \
    --cap-drop ALL \
    --security-opt no-new-privileges \
    --pids-limit 32 \
    --memory 128m \
    --tmpfs /tmp:rw,noexec,nosuid,size=16m \
    --entrypoint /usr/bin/tinyproxy \
    "$image" -d -c /etc/tinyproxy/tinyproxy.conf >/dev/null

docker network connect --alias openai-proxy "$network" "$proxy_name"

docker run --rm -it \
    --network "$network" \
    --read-only \
    --user "$uid:$gid" \
    --cap-drop ALL \
    --security-opt no-new-privileges \
    --pids-limit 64 \
    --memory 1g \
    --tmpfs /tmp:rw,nosuid,size=128m \
    --mount "type=bind,src=$auth_dir,dst=/codex-home" \
    --env CODEX_HOME=/codex-home \
    --env HOME=/tmp/codex-user \
    --env HTTPS_PROXY=http://openai-proxy:3128 \
    --env https_proxy=http://openai-proxy:3128 \
    --env HTTP_PROXY=http://openai-proxy:3128 \
    --env http_proxy=http://openai-proxy:3128 \
    --env NO_PROXY=localhost,127.0.0.1 \
    --entrypoint "$cli" \
    "$image" "${login_args[@]}"

if [[ "$profile" == codex ]]; then
    auth_file="$auth_dir/auth.json"
else
    auth_file="$auth_dir/state/plugins/codex-security/codex-home/auth.json"
fi
if [[ -f "$auth_file" && ! -L "$auth_file" ]]; then
    chmod 600 "$auth_file"
fi