# Process-local device identity

Device Identity replaces the identifiers a third-party app can read through
public Android APIs with values derived from the Device Faker profile:

- `Settings.Secure.ANDROID_ID` (SSAID, scoped to the current signing certificate)
- `MediaDrm.getPropertyByteArray("deviceUniqueId")`
- `Build.getSerial()` and a non-placeholder `Build.SERIAL` (the platform placeholder and denials are preserved)
- `TelephonyManager` IMEI/MEID/device ID/subscriber ID/SIM serial/TAC accessors; subscription/UICC ICCID and EID accessors
- Wi-Fi, Bluetooth, `NetworkInterface` and Wi-Fi 7 MLO STA MAC addresses
- `Sensor.getId()` values
- `StorageVolume.getUuid()`, `MediaStore.getGeneration()` and `MediaStore.getVersion()`
- WebView page-load user agent and AndroidX WebKit UA metadata
- Google Play services advertising/app-set ids and Firebase Installation id
- Vulkan `pipelineCacheUUID`, `deviceUUID` and `driverUUID`

Placeholders and denials are preserved: a caller that would receive `unknown`,
`null` or `SecurityException` keeps it. The derived serial is also written to the
process-local `ro.serialno` value. Serial, IMEI/MEID, IMSI and ICCID are
device- or subscription-level and stay stable across Android users of one
profile; SSAID and the DRM ID vary by Android user, and the DRM ID also by
package. Different profiles never share values. Formats follow the platform
contracts: 16-hex SSAID, Luhn-valid IMEI, 14-hex MEID, 14-character serial,
20-digit ICCID, locally administered MACs, four-hex volume UUIDs,
22-character Firebase ids and RFC 4122 version 4 UUIDs.

KeyMint/TEE attestation identifiers are not written here. On devices that
support OhMyKeymint (or another provisionable KeyMint/Keymaster trustlet), use
`duckd device-faker keymint-profile` with the Device IDs tool. An existing
OhMyKeymint version 3 config can receive the `[device]` values through
`duckd device-ids oh-my-keymint --stdin-json --package <target>`; keymint must
then be restarted.
Provisioning is hardware-specific and must be explicitly confirmed. Hooks call the platform method first whenever the API
has an access check, so a denied caller still receives the original exception.

The profile seed lives in the Device Faker configuration (`[identity] seed`).
The Java hook class is loaded from the combined module DEX by the shared ART
hook backend; installation happens after ART specialization and only for apps
selected in Device Faker. The component never writes settings, properties or
package state.

Licensed under GPL-3.0-only. The reference to Android APIs is documentation
only; no AOSP implementation is bundled.
