#!/usr/bin/python3
import datetime
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

AUTH_KEYS = pathlib.Path("/var/lib/zinga-identity/.ssh/authorized_keys")
ROUTER_SOURCE = pathlib.Path(__file__).with_name("zinga-identity-router.py")
ROUTER_DEST = pathlib.Path("/usr/local/libexec/zinga-identity-router")
LEGACY_LAB = pathlib.Path("/usr/local/libexec/zinga-identity-lab-5efcdda")
WIRE_V1 = pathlib.Path("/usr/local/libexec/zinga-identity-v1")
ALE_SOURCE = "200:3e75:f4a6:12ff:88db:9ec4:552:57c7"
KEY_COMMENT = "ALE-SWARM-ZINGA"
KEY_FINGERPRINT = "SHA256:wF9Wekw9U61tuKlOln3rv7BLYbh0QQCDwyV72kMfzhg"
OLD_COMMAND = (
    "/usr/bin/timeout 15s /usr/bin/env -i "
    "ZINGA_IDENTITY_BROKER_DB=/var/lib/zinga-identity/lab/broker.sqlite "
    "/usr/local/libexec/zinga-identity-v1"
)
FORCED_COMMAND = (
    "/usr/bin/timeout 15s /usr/bin/env -i "
    "ZINGA_IDENTITY_BROKER_DB=/var/lib/zinga-identity/lab/broker.sqlite "
    "/usr/local/libexec/zinga-identity-router"
)


def install(public_key_path):
    if os.geteuid() != 0:
        raise SystemExit("Run this installer as root.")
    public_key_path = pathlib.Path(public_key_path)
    if not public_key_path.is_absolute() or not public_key_path.is_file():
        raise SystemExit("Public-key path must be an existing absolute file.")
    if not ROUTER_SOURCE.is_file() or not LEGACY_LAB.is_file() or not WIRE_V1.is_file():
        raise SystemExit("Router source or one of the preserved ZINGA binaries is missing.")
    if not AUTH_KEYS.is_file():
        raise SystemExit("ZINGA authorized_keys is missing; refusing to create a replacement.")

    public_key = pathlib.Path(public_key_path).read_text(encoding="ascii").strip().split()
    if len(public_key) < 3 or public_key[0] != "ssh-ed25519":
        raise SystemExit("Expected one Ed25519 public key with a comment.")
    if public_key[-1] != KEY_COMMENT:
        raise SystemExit("Public-key comment does not match the original ALE identity.")
    fingerprint = subprocess.run(
        ["/usr/bin/ssh-keygen", "-lf", public_key_path],
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split()[1]
    if fingerprint != KEY_FINGERPRINT:
        raise SystemExit("Public key fingerprint does not match the authorized ALE key.")

    source_stat = AUTH_KEYS.stat()
    lines = AUTH_KEYS.read_text(encoding="ascii").splitlines()
    matching = [index for index, line in enumerate(lines) if line.split() and line.split()[-1] == KEY_COMMENT]
    key_text = " ".join(public_key[:2])
    if len(matching) != 1:
        raise SystemExit("Expected exactly one existing original ALE route; no key will be added.")
    ale_index = matching[0]
    ale_line = lines[ale_index]
    fields = ale_line.split()
    key_index = next((index for index, field in enumerate(fields) if field == "ssh-ed25519"), None)
    if key_index is None or fields[key_index + 1] != public_key[1]:
        raise SystemExit("Existing ALE route has a different key; no overwrite performed.")
    options = ale_line[: ale_line.index("ssh-ed25519")]
    if "restrict" not in options or f'from="{ALE_SOURCE}"' not in options:
        raise SystemExit("Existing ALE route has different restrictions; no overwrite performed.")
    current_command = f'command="{FORCED_COMMAND}"'
    old_command = f'command="{OLD_COMMAND}"'
    if current_command in ale_line:
        print("ALE Lab forced route already installed.")
        return
    if ale_line.count(old_command) != 1:
        raise SystemExit("Existing ALE route is not the expected v1 route; no overwrite performed.")

    timestamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    auth_backup = AUTH_KEYS.with_name(f"authorized_keys.backup-ragno-lab-{timestamp}")
    shutil.copy2(AUTH_KEYS, auth_backup)
    router_backup = None
    if ROUTER_DEST.exists():
        router_backup = ROUTER_DEST.with_name(f"zinga-identity-router.backup-{timestamp}")
        shutil.copy2(ROUTER_DEST, router_backup)

    router_fd, router_temp_name = tempfile.mkstemp(prefix=".zinga-identity-router.", dir=ROUTER_DEST.parent)
    try:
        with os.fdopen(router_fd, "wb") as stream:
            stream.write(ROUTER_SOURCE.read_bytes())
        os.chown(router_temp_name, 0, 0)
        os.chmod(router_temp_name, 0o755)
        os.replace(router_temp_name, ROUTER_DEST)
    finally:
        if os.path.exists(router_temp_name):
            os.unlink(router_temp_name)

    new_lines = list(lines)
    new_lines[ale_index] = ale_line.replace(old_command, current_command, 1)
    auth_fd, auth_temp_name = tempfile.mkstemp(prefix=".authorized_keys.", dir=AUTH_KEYS.parent)
    try:
        with os.fdopen(auth_fd, "w", encoding="ascii", newline="\n") as stream:
            stream.write("\n".join(new_lines) + "\n")
        os.chown(auth_temp_name, source_stat.st_uid, source_stat.st_gid)
        os.chmod(auth_temp_name, source_stat.st_mode & 0o777)
        os.replace(auth_temp_name, AUTH_KEYS)
    finally:
        if os.path.exists(auth_temp_name):
            os.unlink(auth_temp_name)

    verified = AUTH_KEYS.read_text(encoding="ascii").splitlines()
    if verified != new_lines:
        shutil.copy2(auth_backup, AUTH_KEYS)
        raise SystemExit("Post-install authorized_keys verification failed; original restored.")
    after_fingerprints = subprocess.run(
        ["/usr/bin/ssh-keygen", "-lf", str(AUTH_KEYS)],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    if fingerprint not in after_fingerprints:
        shutil.copy2(auth_backup, AUTH_KEYS)
        raise SystemExit("Post-install ALE fingerprint verification failed; original restored.")
    print(f"Updated original ALE forced route; authorized_keys backup: {auth_backup}")
    if router_backup:
        print(f"Previous router backup: {router_backup}")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit(f"Usage: {sys.argv[0]} /absolute/path/to/ALE-SWARM-ZINGA-LAB.pub")
    install(sys.argv[1])