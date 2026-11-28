#!/usr/bin/env python3
"""Device identity contract checks: derivation, formats and hook coverage."""
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
JAVA_DIR = ROOT / "components/device-identity/java/dev/duck/toolbox/identity"
NATIVE_DIR = ROOT / "components/device-identity/native"
NATIVE = NATIVE_DIR / "install.cpp"
VULKAN = NATIVE_DIR / "vulkan.cpp"
NATIVE_DRM = NATIVE_DIR / "native_drm.cpp"
NATIVE_LOADER = NATIVE_DIR / "native_loader.cpp"
PROTO = ROOT / "crates/duck-identity/proto/identity.proto"

# Every public identifier surface must be covered across the identity package.
HOOKS = [
    "getString",
    "getStringForUser",
    "getInt",
    "call",
    "query",
    "getSerial",
    "getPropertyByteArray",
    "getImei",
    "getMeid",
    "getDeviceId",
    "getSubscriberId",
    "getSimSerialNumber",
    "getTypeAllocationCode",
    "getManufacturerCode",
    "getPrimaryImei",
    "getIccId",
    "getCardString",
    "getNai",
    "getEid",
    "getMacAddress",
    "getHardwareAddress",
    "getStaMacAddress",
    "getAddress",
    "getName",
    "getUuid",
    "getMediaStoreVolumeName",
    "getGeneration",
    "getVersion",
    "getDefaultUserAgent",
    "getSettings",
    "setUserAgentMetadata",
    "loadUrl",
    "installVulkan",
    "installNativeDrm",
    "AdvertisingIdClient",
    "AppSetIdInfo",
    "AdId",
    "FirebaseInstallations",
]
FORBIDDEN = ["putString(", "SystemProperties.set", "Settings.Secure.put", "setprop"]


def main():
    java_files = sorted(JAVA_DIR.glob("*.java"))
    assert java_files, "no Java identity sources found"
    combined = "\n".join(path.read_text() for path in java_files)
    missing = [hook for hook in HOOKS if hook not in combined]
    assert not missing, f"missing identity hooks: {missing}"
    for token in [
        "android_id",
        "deviceUniqueId",
        "com.google.android.gsf.gservices",
        "GET_secure",
        "GET_global",
        "boot_count",
        "device_name",
        "Landroid/app/ActivityThread;",
        "GET_SIGNATURES",
        "Ssaid.material",
        "Ssaid.compute",
        "installVulkan",
        "installNativeDrm",
        "Ids.sensorId",
        "Ids.volumeUuid",
        "Ids.mac",
        "Ids.hex16",
        "Ids.carrierImsi",
        "Ids.carrierIccid",
        "Ids.rewriteUserAgent",
        "Ids.rewriteDalvikAgent",
        "ContentProviderClient",
        "copyStringToBuffer",
        "Android WebView",
        "http.agent",
    ]:
        assert token in combined, f"missing contract token: {token}"

    # The component is read-only: it must never write platform state.
    # Bundle.putString on a cloned response copy in IdentityContent is not a
    # platform Settings write; forbid Settings.*.putString and putString outside
    # Bundle response copies.
    for path in java_files:
        text = path.read_text()
        for token in ["SystemProperties.set", "Settings.Secure.put", "Settings.Global.put", "setprop"]:
            assert token not in text, f"{path.name}: identity hooks must stay read-only: {token}"
        if path.name != "IdentityContent.java":
            assert "putString(" not in text, f"{path.name}: unexpected putString("

    proto = PROTO.read_text()
    for field in [
        "ssaid_key",
        "serial",
        "imei",
        "meid",
        "imsi",
        "iccid",
        "media_drm",
        "tac",
        "gsf_id",
        "device_name",
        "boot_count",
        "preserve_carrier_prefix",
        "preserve_webview_version",
        "spoof_native_drm",
    ]:
        assert (
            f"string {field}" in proto
            or f"repeated string {field}" in proto
            or f"int32 {field}" in proto
            or f"bool {field}" in proto
        ), field

    native = NATIVE.read_text()
    for token in ["IdentityHooks", "duck_identity_install", "RegisterNatives", "deoptimize", "installNativeDrm"]:
        assert token in native, token
    vulkan_src = VULKAN.read_text()
    for token in [
        "vkGetPhysicalDeviceProperties",
        "vkGetInstanceProcAddr",
        "VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_PROPERTIES",
    ]:
        assert token in vulkan_src, token
    assert "AMediaDrm_getPropertyByteArray" in NATIVE_DRM.read_text()
    assert "RTLD_NOLOAD" in NATIVE_LOADER.read_text()

    subprocess.run(
        ["cargo", "test", "--locked", "-p", "duck-identity"],
        cwd=ROOT,
        check=True,
        env=os.environ.copy(),
    )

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
