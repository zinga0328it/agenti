#!/usr/bin/python3
import json
import os
import subprocess
import sys

MAX_FRAME = 128 * 1024
DB = "/var/lib/zinga-identity/lab/broker.sqlite"
WIRE_V1 = "/usr/local/libexec/zinga-identity-v1"
LAB_V1 = "/usr/local/libexec/zinga-identity-lab-5efcdda"
ROUTES = {
    "challenge": WIRE_V1,
    "authenticate": WIRE_V1,
    "authorize": WIRE_V1,
    "aaa_lab_permit": WIRE_V1,
    "revoke": WIRE_V1,
    "lab_permit": LAB_V1,
}


def reject():
    sys.stdout.buffer.write(b'{"status":"rejected"}\n')
    return 0


def main():
    if len(sys.argv) != 1:
        return reject()
    frame = sys.stdin.buffer.read(MAX_FRAME + 1)
    if len(frame) > MAX_FRAME or not frame.endswith(b"\n"):
        return reject()
    if b"\n" in frame[:-1]:
        return reject()
    try:
        request = json.loads(frame[:-1])
    except (UnicodeDecodeError, json.JSONDecodeError):
        return reject()
    if not isinstance(request, dict) or not isinstance(request.get("op"), str):
        return reject()
    binary = ROUTES.get(request["op"])
    if binary is None or not os.path.isfile(binary) or not os.access(binary, os.X_OK):
        return reject()

    try:
        child = subprocess.run(
            [binary],
            input=frame,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            env={"ZINGA_IDENTITY_BROKER_DB": DB},
            timeout=12,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired):
        return 1
    if len(child.stdout) > MAX_FRAME:
        return 1
    sys.stdout.buffer.write(child.stdout)
    sys.stdout.buffer.flush()
    return child.returncode


if __name__ == "__main__":
    raise SystemExit(main())