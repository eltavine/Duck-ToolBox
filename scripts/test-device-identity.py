#!/usr/bin/env python3
"""Device identity contract checks: derivation, formats and hook coverage."""
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
JAVA = ROOT / "components/device-identity/java/dev/duck/toolbox/identity/IdentityHooks.java"
NATIVE = ROOT / "components/device-identity/native/install.cpp"
PROTO = ROOT / "crates/duck-identity/proto/identity.proto"

# Every public identifier named in the research document must be covered.
HOOKS = [
    "getString",
    "getStringForUser",
    "getSerial",
    "getPropertyByteArray",
    "getImei",
    "getMeid",
    "getDeviceId",
    "getSubscriberId",
    "getSimSerialNumber",
    "getTypeAllocationCode",
]
FORBIDDEN = ["putString(", "SystemProperties.set", "Settings.Secure.put", "ro.serialno\"", "setprop"]

def main():
    source = JAVA.read_text()
    missing = [hook for hook in HOOKS if hook not in source]
    assert not missing, f"missing identity hooks: {missing}"
    for token in ["android_id", "deviceUniqueId", "deviceUniqueId", "Landroid/app/ActivityThread;"]:
        assert token in source, f"missing contract token: {token}"
    # The component is read-only: it must never write platform state.
    for token in FORBIDDEN:
        assert token not in source, f"identity hooks must stay read-only: {token}"

    proto = PROTO.read_text()
    for field in ["ssaid_key", "serial", "imei", "meid", "imsi", "iccid", "media_drm", "tac"]:
        assert f"string {field}" in proto or f"repeated string {field}" in proto, field

    native = NATIVE.read_text()
    for token in ["IdentityHooks", "duck_identity_install", "RegisterNatives"]:
        assert token in native, token

    subprocess.run(
        ["cargo", "test", "--locked", "-p", "duck-identity"],
        cwd=ROOT,
        check=True,
        env=os.environ.copy(),
    )
    print("Device identity derivation, formats and hook coverage passed")

if __name__ == "__main__":
    main()
