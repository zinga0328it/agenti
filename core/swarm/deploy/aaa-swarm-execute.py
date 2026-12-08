#!/usr/bin/python3
import datetime
import hashlib
import json
import os
import sqlite3
import struct
import subprocess
import sys
import tempfile

DOMAIN = b"ale-swarm/zinga/aaa/task/v1\0"
PUBLIC_KEY_PATH = "/var/lib/aaa-swarm-executor/.config/ale-swarm/aaa-v1/zinga_public.key"
DB_PATH = "/var/lib/aaa-swarm/permit-nonces.sqlite"
MAX_ENVELOPE = 16 * 1024
CHECKS = {
    "aaa-hardware": ("hardware", ["/usr/bin/lscpu", "--json"]),
    "aaa-boot": ("boot", ["/usr/bin/systemctl", "get-default"]),
    "aaa-services": (
        "services",
        ["/usr/bin/systemctl", "--no-pager", "--plain", "list-units", "--type=service", "--state=running"],
    ),
    "aaa-network": ("network", ["/usr/sbin/ip", "-brief", "address"]),
    "aaa-yggdrasil": (
        "yggdrasil",
        ["/usr/bin/systemctl", "is-active", "yggdrasil", "zerotier-one"],
    ),
    "aaa-edge-network": (
        "edge_network",
        ["/usr/bin/systemctl", "is-active", "nftables", "ufw", "openvpn", "tor"],
    ),
    "aaa-identity": ("identity", ["/usr/bin/systemctl", "is-active", "ssh", "sssd"]),
    "aaa-security": (
        "security",
        ["/usr/bin/systemctl", "is-active", "apparmor", "fail2ban"],
    ),
    "aaa-containers": (
        "containers",
        ["/usr/bin/systemctl", "is-active", "docker", "containerd"],
    ),
    "aaa-postgresql": ("postgresql", ["/usr/bin/pg_lsclusters", "--no-header"]),
    "aaa-application": ("application", ["/usr/bin/systemctl", "is-active", "apache2"]),
    "aaa-python": ("python", ["/usr/bin/python3", "--version"]),
    "aaa-dipendenti-api": (
        "dipendenti_api",
        ["/usr/bin/systemctl", "is-active", "dipendenti-api", "test2-flask"],
    ),
    "aaa-ftth": (
        "ftth",
        ["/usr/bin/systemctl", "is-active", "ftth", "ftth-bot", "ftth_bot"],
    ),
    "aaa-torciabook": (
        "torciabook",
        [
            "/usr/bin/systemctl",
            "is-active",
            "torciabook-bot",
            "torciabook-magazzino",
            "torciabook-ordina",
        ],
    ),
    "aaa-backup": ("backup", ["/usr/bin/ls", "-la", "/var/backups"]),
    "aaa-scheduling": (
        "scheduling",
        ["/usr/bin/systemctl", "list-timers", "--all", "--no-pager"],
    ),
    "aaa-observability": (
        "observability",
        ["/usr/bin/systemctl", "is-active", "rsyslog", "sysstat", "systemd-oomd"],
    ),
    "aaa-updates": (
        "updates",
        ["/usr/bin/systemctl", "is-active", "snapd", "unattended-upgrades"],
    ),
    "aaa-peripherals": (
        "peripherals",
        ["/usr/bin/systemctl", "is-active", "cups", "bluetooth", "ModemManager"],
    ),
}


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")


def audit(event, permit=None, payload_hash=None, exit_code=None):
    row = {
        "at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "event": event,
        "node": "aaa",
        "nonce": permit.get("nonce") if permit else None,
        "specialist": permit.get("specialist") if permit else None,
        "operation": permit.get("operation") if permit else None,
        "payload_sha256": payload_hash,
        "exit_code": exit_code,
        "mutates_production": False,
    }
    try:
        os.makedirs("/var/log/aaa-swarm", mode=0o750, exist_ok=True)
        with open("/var/log/aaa-swarm/executor.jsonl", "a", encoding="utf-8") as stream:
            stream.write(json.dumps(row, sort_keys=True) + "\n")
    except Exception:
        pass


def append_field(message, value):
    message.extend(struct.pack(">Q", len(value)))
    message.extend(value)


def verify_permit(envelope):
    if not isinstance(envelope, dict) or set(envelope) != {"permit", "payload"}:
        raise ValueError("invalid_envelope")
    permit = envelope["permit"]
    payload_value = envelope["payload"]
    if not isinstance(permit, dict) or not isinstance(payload_value, dict):
        raise ValueError("invalid_types")
    payload = canonical(payload_value)
    required = {
        "sender",
        "recipient",
        "specialist",
        "operation",
        "payload_sha256",
        "issued_at",
        "expires_at",
        "nonce",
        "signature",
    }
    if set(permit) != required:
        raise ValueError("invalid_permit_fields")
    if permit["sender"] != "node:ale" or permit["recipient"] != "aaa":
        raise ValueError("invalid_identity")
    check = CHECKS.get(permit["specialist"])
    if check is None or check[0] != permit["operation"]:
        raise ValueError("invalid_scope")
    if payload_value != {"check": permit["operation"]}:
        raise ValueError("invalid_payload")

    now = int(datetime.datetime.now(datetime.timezone.utc).timestamp())
    issued = permit["issued_at"]
    expires = permit["expires_at"]
    if not isinstance(issued, int) or not isinstance(expires, int):
        raise ValueError("invalid_time")
    if issued < 0 or issued > now or expires <= now or expires - issued != 90:
        raise ValueError("permit_expired")
    nonce = permit["nonce"]
    if not isinstance(nonce, str) or len(nonce) != 64:
        raise ValueError("invalid_nonce")
    try:
        int(nonce, 16)
    except Exception as error:
        raise ValueError("invalid_nonce") from error

    digest = hashlib.sha256(payload).hexdigest()
    if permit["payload_sha256"] != digest:
        raise ValueError("payload_mismatch")
    message = bytearray(DOMAIN)
    fields = [
        permit["sender"].encode(),
        permit["recipient"].encode(),
        permit["specialist"].encode(),
        permit["operation"].encode(),
        permit["payload_sha256"].encode(),
        struct.pack(">q", issued),
        struct.pack(">q", expires),
        nonce.encode(),
    ]
    for field in fields:
        append_field(message, field)

    try:
        public = open(PUBLIC_KEY_PATH, "rb").read()
    except OSError as error:
        raise ValueError("trust_key_unavailable") from error
    if len(public) != 32:
        raise ValueError("invalid_trust_key")
    public_der = bytes.fromhex("302a300506032b6570032100") + public
    try:
        signature = bytes.fromhex(permit["signature"])
    except Exception as error:
        raise ValueError("invalid_signature") from error
    if len(signature) != 64:
        raise ValueError("invalid_signature")

    with tempfile.TemporaryDirectory() as temporary:
        public_der_path = os.path.join(temporary, "public.der")
        message_path = os.path.join(temporary, "message")
        signature_path = os.path.join(temporary, "signature")
        public_pem_path = os.path.join(temporary, "public.pem")
        with open(public_der_path, "wb") as stream:
            stream.write(public_der)
        with open(message_path, "wb") as stream:
            stream.write(message)
        with open(signature_path, "wb") as stream:
            stream.write(signature)
        subprocess.run(
            ["/usr/bin/openssl", "pkey", "-inform", "DER", "-pubin", "-in", public_der_path,
             "-pubout", "-out", public_pem_path],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=True,
        )
        verified = subprocess.run(
            ["/usr/bin/openssl", "pkeyutl", "-verify", "-rawin", "-pubin", "-inkey",
             public_pem_path, "-in", message_path, "-sigfile", signature_path],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=False,
        )
        if verified.returncode != 0:
            raise ValueError("invalid_signature")

    try:
        os.makedirs(os.path.dirname(DB_PATH), mode=0o750, exist_ok=True)
        with sqlite3.connect(DB_PATH, timeout=2) as connection:
            connection.execute(
                "CREATE TABLE IF NOT EXISTS aaa_used_nonces "
                "(nonce TEXT PRIMARY KEY, used_at INTEGER NOT NULL, payload_sha256 TEXT NOT NULL)"
            )
            cursor = connection.execute(
                "INSERT OR IGNORE INTO aaa_used_nonces(nonce,used_at,payload_sha256) VALUES (?,?,?)",
                (nonce, now, digest),
            )
            if cursor.rowcount != 1:
                raise ValueError("nonce_replay")
    except sqlite3.Error as error:
        raise ValueError("replay_state_unavailable") from error

    audit("permit_accepted", permit, digest)
    return payload, check[1]


permit = None
try:
    raw = sys.stdin.buffer.read(MAX_ENVELOPE + 1)
    if len(raw) > MAX_ENVELOPE:
        raise ValueError("envelope_too_large")
    envelope = json.loads(raw)
    permit = envelope.get("permit") if isinstance(envelope, dict) else None
    payload_value = envelope.get("payload") if isinstance(envelope, dict) else None
    payload, command = verify_permit(envelope)
    result = subprocess.run(
        command,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        timeout=10,
        check=False,
    )
    audit("executed_read_only", permit, hashlib.sha256(payload).hexdigest(), result.returncode)
    print(
        json.dumps(
            {
                "status": "ok",
                "check": permit["operation"],
                "exit_code": result.returncode,
                "stdout": result.stdout.decode("utf-8", "replace")[:4096],
                "stderr": result.stderr.decode("utf-8", "replace")[:1024],
                "mutates_production": False,
            }
        )
    )
except Exception as error:
    reason = str(error) if isinstance(error, ValueError) else "executor_error"
    audit("rejected", permit if isinstance(permit, dict) else None)
    print(json.dumps({"status": "rejected", "reason": reason, "mutates_production": False}))
    raise SystemExit(2)