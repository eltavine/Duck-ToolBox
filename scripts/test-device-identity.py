#!/usr/bin/env python3
"""Device identity contract checks: derivation, formats and hook coverage."""
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
JAVA = ROOT / "components/device-identity/java/dev/duck/toolbox/identity/IdentityHooks.java"
NATIVE = ROOT / "components/device-identity/native/install.cpp"
VULKAN = ROOT / "components/device-identity/native/vulkan.cpp"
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
    "getPrimaryImei",
    "getIccId",
    "getEid",
    "getMacAddress",
    "getHardwareAddress",
    "getStaMacAddress",
    "getAddress",
    "getUuid",
    "getGeneration",
    "getVersion",
    "getSettings",
    "setUserAgentMetadata",
    "loadUrl",
    "installVulkan",
    "AdvertisingIdClient",
    "AppSetIdInfo",
    "AdId",
    "FirebaseInstallations",
]
FORBIDDEN = ["putString(", "SystemProperties.set", "Settings.Secure.put", "setprop"]

def main():
    source = JAVA.read_text()
    missing = [hook for hook in HOOKS if hook not in source]
    assert not missing, f"missing identity hooks: {missing}"
    for token in [
        "android_id",
        "deviceUniqueId",
        "Landroid/app/ActivityThread;",
        "GET_SIGNATURES",
        "Ssaid.material",
        "Ssaid.compute",
        '"unknown".equals(value)',
        "installVulkan",
        "Ids.sensorId",
        "Ids.volumeUuid",
        "Ids.mac",
        "Ids.hex16",
    ]:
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
    assert "vkGetPhysicalDeviceProperties" in VULKAN.read_text()

    subprocess.run(
        ["cargo", "test", "--locked", "-p", "duck-identity"],
        cwd=ROOT,
        check=True,
        env=os.environ.copy(),
    )

    # The SSAID class has no Android imports, so the exact AOSP HMAC contract is
    # checked on the host JVM against the Rust golden vectors.
    component = ROOT / "components/device-identity"
    with tempfile.TemporaryDirectory(prefix="duck-ssaid-") as directory:
        subprocess.run(
            [
                "javac",
                "-d",
                directory,
                str(component / "java/dev/duck/toolbox/identity/Ssaid.java"),
                str(component / "java/dev/duck/toolbox/identity/Ids.java"),
                str(component / "tests/SsaidTest.java"),
                str(component / "tests/IdsTest.java"),
            ],
            check=True,
        )
        subprocess.run(
            ["java", "-cp", directory, "dev.duck.toolbox.identity.SsaidTest"],
            check=True,
            timeout=10,
        )
        subprocess.run(
            ["java", "-cp", directory, "dev.duck.toolbox.identity.IdsTest"],
            check=True,
            timeout=10,
        )
    print("Device identity derivation, formats, SSAID HMAC and hook coverage passed")

if __name__ == "__main__":
    main()
