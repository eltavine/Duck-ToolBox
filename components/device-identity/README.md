# Process-local device identity

Device Identity replaces the identifiers a third-party app can read through
public Android APIs with values derived from the Device Faker profile:

- `Settings.Secure.ANDROID_ID` (SSAID, scoped to the current signing certificate)
- `MediaDrm.getPropertyByteArray("deviceUniqueId")`
- `Build.getSerial()` and `Build.SERIAL`
- `TelephonyManager` IMEI/MEID/device ID/subscriber ID/SIM serial/TAC accessors

Values are stable for one profile and Android user, and independent between
profiles, users and packages. Formats follow the platform contracts (16-hex
SSAID, Luhn-valid IMEI, 14-hex MEID, 14-character serial, 20-digit ICCID and
RFC 4122 version 4 UUIDs). Hooks call the platform method first whenever the API
has an access check, so a denied caller still receives the original exception.

The profile seed lives in the Device Faker configuration (`[identity] seed`).
The Java hook class is loaded from the combined module DEX by the shared ART
hook backend; installation happens after ART specialization and only for apps
selected in Device Faker. The component never writes settings, properties or
package state.

Licensed under GPL-3.0-only. The reference to Android APIs is documentation
only; no AOSP implementation is bundled.
