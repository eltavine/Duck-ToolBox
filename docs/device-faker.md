# Device Faker compatibility and validation

## Built-in device presets

The WebUI bundles 207 device records supplied by
[SkyQiQiQwQ in Issue #48](https://github.com/eltavine/Duck-ToolBox/issues/48).
The [original attachment](https://github.com/user-attachments/files/34215450/default.txt)
has SHA-256 `3217f4e6096e9fd0ca2891d31b3a58a1ddcc1aeca38902c7cf596422af370586`.
The catalog at `ui/src/features/device-faker/presets/devices.json` retains the record
order, original spelling and case. The source labels map as follows:

| Source field | Profile field |
| --- | --- |
| 制造商 / 品牌 / 型号 | `manufacturer` / `brand` / `model` |
| 市场名称 / 设备 / 产品 | `marketname` / `device` / `product` |
| 名称 / 构建ID / 指纹 | `name` / `build_id` / `fingerprint` |

New profiles start from a built-in Pixel 7 identity (`panther`, Android 17
build `CP4A.261105.040.A1`). The built-in profile also supplies the hardware,
board, SoC manufacturer/model, display id, security patch, SDK level and
`ro.board.platform` value that the community preset catalog does not carry. It
is not one of the contributed records, so the community catalog count is
unchanged. Blank source values are omitted. All 207
records contain basic identity fields; 16 contain a fingerprint. These are community observations, not verified injection
results or an integrity verdict. Explicit fields that disagree with a supplied
fingerprint remain unchanged and are identified before loading the fields. Normal engine
derivation from a fingerprint still applies after configuration parsing.

Selection fills the editable profile form and clears values absent from the next
record. It preserves template names, target packages and the current TOML draft.
Appending, validating and applying continue through the existing revision-checked
process interface; selecting a preset never enables the engine. No network access
is required to search or use the bundled catalog. Contract tests validate every
preset as a template against the real configuration parser without publication.

## Random device identity

`random_device_id = true` on a template or direct app profile makes the
toolbox derive the identifiers that ordinary apps read through public Android
APIs. A single 32-byte seed lives in the configuration:

```toml
[identity]
seed = "<64 lowercase hexadecimal characters>"

[[apps]]
package = "com.example.app"
random_device_id = true
```

The WebUI generates the seed when the option is enabled; it never prints a
generated seed into logs. Changing the seed changes every derived value, while
saving, previewing and enabling remain separate operations. Profiles without
the flag keep their existing behavior.

| Public surface | Derived value |
| --- | --- |
| `Settings.Secure.getString(resolver, "android_id")` / `getStringForUser` / `ContentResolver.call("GET_secure")` / `query(content://settings/secure)` | 16 lowercase hex characters, scoped to the profile, Android user and signing certificate |
| `ContentResolver.query(content://com.google.android.gsf.gservices)` (`android_id`) | 19-digit positive 64-bit decimal GSF ID per profile and Android user; denials and empty cursors are preserved |
| `Settings.Global` (`device_name`, `boot_count`) & `ContentResolver.call("GET_global")` / `query(content://settings/global)` | Profile model name (or override) and plausible positive boot count (`3..=48`) |
| `MediaDrm.getPropertyByteArray("deviceUniqueId")` & NDK `libmediandk.so` `AMediaDrm_getPropertyByteArray` | 32 bytes per profile, user and package; Java and NDK return identical bytes and preserve platform length and errors |
| `Build.getSerial()` | 14-character uppercase serial for callers the platform already allows; `unknown`, empty, zeroed and denied results are preserved |
| `Build.SERIAL` | A platform placeholder (`unknown`/empty/zeroed) is preserved; a non-placeholder field exposed by API 26–28 or an OEM variant receives the derived serial |
| `ro.serialno` & existing `ro.boot.serialno` / OEM RIL serial properties | Process-local derived serial; absent keys are skipped so no ghost properties are created |
| `TelephonyManager` IMEI / MEID / device ID / subscriber ID (with `subId`) / SIM serial / NAI / TAC; `SubscriptionInfo` ICCID & `getCardString()`; `UiccCardInfo`/`UiccPortInfo` ICCID; `UiccCardInfo`/`EuiccManager` EID | Luhn-valid IMEI with OEM-appropriate TAC, 14-hex MEID, carrier-prefix-preserving 15-digit IMSI and 19/20-digit Luhn-valid ICCID per slot (aware of `createForSubscriptionId`), 32-digit EID and matching TAC |
| `WifiInfo.getMacAddress`, `BluetoothAdapter.getAddress` / `getName`, `NetworkInterface.getHardwareAddress`, `MloLink.getStaMacAddress` | Locally administered unicast MACs; AOSP's `02:00:00:00:00:00` privacy sentinel is preserved instead of inventing unprivileged MAC access |
| `Settings.Secure` `bluetooth_address`, `bluetooth_address_2`, `bluetooth_name` | Same Bluetooth MACs and device name as the corresponding Java surfaces (preserving placeholders) |
| `Sensor.getId()` | Stable non-sentinel 32-bit id per app and sensor identity |
| `StorageVolume.getUuid()` | Stable `XXXX-XXXX` volume UUID derived per volume |
| `MediaStore.getGeneration(context, volume)` | Stable positive generation per volume |
| `MediaStore.getVersion(context[, volume])` | 16 lowercase hex characters per app, user and volume |
| `WebSettings.getDefaultUserAgent`, `WebView.getSettings` / `loadUrl`, `loadData`, `loadDataWithBaseURL`, `postUrl` | Profile device/Android/Build UA tuple preserving the host Chromium version (unless overridden) and app-appended UA suffixes |
| AndroidX WebKit `setUserAgentMetadata`/`getUserAgentMetadata` | Matching UA-CH metadata synchronized with the detected or configured Chromium version |
| `AdvertisingIdClient$Info.getId()`, `AdId.getAdId()` | Stable UUID; zeroed/limit-tracking results are preserved |
| `AppSetIdInfo.getId()` | Stable UUID; zeroed results are preserved |
| `FirebaseInstallations.getId()` | Resolved `Task` with a 22-character Firebase-style id |
| Vulkan `vkGetPhysicalDeviceProperties[2][KHR]` & `vkGetInstanceProcAddr` | `pipelineCacheUUID`, `deviceUUID` and `driverUUID` filtered across both `VkPhysicalDeviceIDProperties` and Vulkan 1.2 `VkPhysicalDeviceVulkan11Properties` |

All values come from HKDF-SHA256 with a length-prefixed label and context; the
plan is generated by the `duck-identity` crate from `proto/identity.proto`.
Identifiers follow the platform's scope: serial, IMEI/MEID, IMSI, ICCID, MACs,
storage volumes and Vulkan UUIDs are device- or subscription-level and stay the
same across Android users of one profile, while IMEI/MEID keep separate slot
values. SSAID is per Android user and signing certificate; DRM, advertising,
AppSet, Firebase and sensor ids are per Android user and package. Different
profiles never share values. SSAID additionally depends on the installed
signing certificate, matching the scope documented by
[Android's identifier guidance](https://developer.android.com/identity/user-data-ids).

Direct `ContentResolver` queries against the secure settings table and direct
Binder transactions bypass these Java getters. A caller that has inlined a
framework getter can also bypass the hook. Hooks call the platform
implementation before replacing a value whenever the API has an access check.
A caller that would receive `SecurityException`, `null` or a placeholder still
receives it, so the feature cannot widen an app's permissions. A missing or
malformed seed fails configuration validation instead of generating an
unpredictable identity. Values only exist inside the selected application
process; the component never writes settings, properties or package state.

### KeyMint attestation IDs

Device Faker does not write TEE identifiers. On a device whose KeyMint or
Keymaster trustlet is provisionable through OhMyKeymint, export the same
profile with:

```sh
duckd device-faker keymint-profile
```

and provision the resulting serial/IMEI/MEID values with the Device IDs tool.
Alternatively, write them into an existing OhMyKeymint configuration (version 3)
with `duckd device-ids oh-my-keymint --stdin-json --package <target>`; the
command edits only `[device]`, optionally adds the target to `injector.toml`'s
`scoop`, forces `overrideTelephonyProperties = true`, preserves `[crypto]`, and
reports that a keymint restart is required. The exporter sets
`"dry_run": true`; change it to `false` to apply the write. This is only supported on
devices where OhMyKeymint (or another compatible, provisionable
KeyMint/Keymaster implementation) is installed and the hardware accepts the
provisioning command. The write remains an explicit,
confirmed operation; KeyMint rejects ID attestation when the frameworks values
do not match its own provisioned identifiers. The random plan in the app
process and the TEE values are only consistent when provisioning uses the same
profile and seed.

### Limits

The WebView surface applies the Pixel 7 UA when the host obtains `WebSettings`
and again immediately before each page load. If the host bundles
AndroidX WebKit, `setUserAgentMetadata` is replaced with Pixel 7 metadata so
the negotiated `Sec-CH-UA*` hints and `navigator.userAgentData` agree with the
UA. A WebView provider used without AndroidX WebKit has no public metadata
entry point; its low-level hints, storage and data directories are not
rewritten by this component. GMS hooks are installed through the app class loader at
`Application.attachBaseContext` (before provider initialization) and again at
`Application.onCreate`; an application that bypasses both superclass methods
can still miss them. Firebase returns a resolved task
without contacting the real installation service. Sensor ids are informational;
the native sensor service still uses the real sensor UUID internally. VLAN/
network topology, BSSID, SSID, IPv6 link-local/EUI addresses, storage capacity
(`StatFs`/`File`/`StorageStatsManager` totals) and radio firmware values are
not changed. `StorageManager.getUuidForPath()` intentionally keeps the
platform's fixed `UUID_DEFAULT` for the default volume because it is a shared
constant, not a per-device identifier. Vulkan
filtering covers the platform `libvulkan.so` loader; ANGLE, a custom loader, a
software renderer or an app that queries the driver directly can bypass it.

`Build.HOST`, `Build.USER`, `Build.TIME`, `Build.BOOTLOADER`, `Build.RADIO`,
SKU/ODM_SKU, `BASE_OS` and `MEDIA_PERFORMANCE_CLASS` are not rewritten; they
remain host values unless a profile supplies a matching `custom_props` entry,
and a static Build field cannot be changed by a property alone. Advertising/
AppSet IDs require the Google Play services classes and are only rewritten
after those classes are loaded. A host build and an emulator do not prove
vendor ART, bionic, KeyMint, Vulkan or telephony behavior; `injection_verified`
remains false.

## Property memory

Reference baseline: AOSP Android 16 release, bionic commit
[`09a271af557444c9a6b3f3146d6d474156fd6cdb`](https://android.googlesource.com/platform/bionic/+/09a271af557444c9a6b3f3146d6d474156fd6cdb/libc/system_properties/system_properties.cpp).
Bionic retains pointers into property areas; cloned areas therefore remain mapped
for process lifetime. The scanner checks readable code, complete writable context
arrays, bounded SELinux names and readable, complete property mapping starts.
Unreadable, reversed, oversized and nonzero-offset mappings are rejected before copying. Unknown layouts
skip property-memory mutation. A maps snapshot cannot protect against unrelated
concurrent unmapping; runtime discovery is still vendor/version sensitive.

Private copies also validate the complete bounded trie, record offsets, names,
inline/long payload bounds and clean property serials. At most three attempts
bracket a second copy with source allocation/serial checks; a changing or dirty
area is skipped before bionic receives its address. Waiting on a copied dirty bit
would have no writer to wake it. This follows the dirty backup and acquire/release
protocol in [bionic property reads and updates](https://android.googlesource.com/platform/bionic/+/09a271af557444c9a6b3f3146d6d474156fd6cdb/libc/system_properties/system_properties.cpp).
Bit 16 is interpreted as the long-value flag only for `ro.*`, matching that read
path; it remains part of the counter for mutable properties. The pinned property
library still performs property access and mutation. A local nonblocking snapshot
guard is necessary because its public API does not enumerate whole-area serial
offsets without reading/waiting on values. A private area freezes its complete
snapshot, including unrelated values in the same area; it does not track later
global updates. Synthetic areas are protected read-only before attachment. Clone
sealing checks protection failure and never reopens writable memory just to retain
a cosmetic anonymous mapping name.

Linux Android common kernel baseline
[`bc537c78955c9e22326fa13e2982b9e06a3d9f23`](https://android.googlesource.com/kernel/common/+/bc537c78955c9e22326fa13e2982b9e06a3d9f23/mm/mmap.c)
provides the VMA lifecycle reference. Owned private clones replace neither bionic's
real mappings nor another object's Rust mapping owner. `hide_maps` is ignored.
No kernel ABI or private bionic structure layout is assumed universally stable.
Platform command cleanup also follows [Android common kernel child reaping semantics](https://android.googlesource.com/kernel/common/+/bc537c78955c9e22326fa13e2982b9e06a3d9f23/kernel/exit.c):
a failed wait can mean PID ownership was lost (for example, automatic SIGCHLD
reaping). That path returns an error without signalling the numeric PID/group.
Both the native platform adapter and management process boundary use `waitid`
with `WNOWAIT` to retain a completed child's identity until its process group has
been terminated and its status reaped. Normal completion also stops leftover descendants.
Density transaction guards explicitly unlock before closing their descriptor,
consistent with [kernel file-lock lifetime](https://android.googlesource.com/kernel/common/+/bc537c78955c9e22326fa13e2982b9e06a3d9f23/fs/locks.c).
A forked child retaining a descriptor must not extend a completed transaction.
An isolated host fixture verifies reacquisition while that child is still alive.

Global areas are never compacted during session application or restoration.
The pinned [property library rebuild implementation](https://github.com/KernelSU2/ksu_props/blob/ddb6ee7294467f7f25bad2118e9e24eee104144b/crates/prop-rs-android/src/sys_prop.rs)
recreates entries and copies the new area over the old area; cached `prop_info*`
pointers could then refer to relocated or unrelated entries. Long-value orphan
buffers are retained rather than reclaiming them through live-area reordering.
The [AOSP ContextNode definition](https://android.googlesource.com/platform/bionic/+/09a271af557444c9a6b3f3146d6d474156fd6cdb/libc/system_properties/include/system_properties/context_node.h)
is the layout reference, with unknown layouts still rejected conservatively.

Global property profiles accept only `ro.*` keys, including deletion requests.
The pinned [mutable update implementation](https://github.com/KernelSU2/ksu_props/blob/ddb6ee7294467f7f25bad2118e9e24eee104144b/crates/prop-rs-android/src/mmap_prop_area.rs)
sets the dirty bit without maintaining the dirty backup used by current AOSP
readers, and restores the previous serial counter after publishing. That protocol
cannot guarantee safe concurrent mutable reads. Both shared configuration parsing
and the global mutation adapter reject these keys before writing. Mutable keys
remain available in private COW mode, with the existing 91-byte payload bound;
private updates occur during application specialization. No replacement global
property writer or new dependency is introduced. Changing read-only properties
through root-only direct writes still falls outside init's ordinary immutable
property contract and is not an atomic transaction across keys or external writers.

## Boot and mutation order

AOSP init/property reference:
[`68be0c2c0006a0740d0b1809abe4717308f90d15`](https://android.googlesource.com/platform/system/core/+/68be0c2c0006a0740d0b1809abe4717308f90d15/init/property_service.cpp),
[system property guidance](https://source.android.com/docs/core/architecture/configuration/add-system-properties).
The toolbox waits for boot completion and finishes legacy property and PI late
stages under an exclusive boot lock before publishing a boot/build-specific
readiness token. Duplicate calls skip global writes once that token is valid.
The compatibility command `stage ready` enters this same ordered boot transaction;
it cannot publish readiness directly or bypass property stages and their lock.
Every legacy property read/write failure contributes to the stage result; later
success cannot hide an earlier failure. Property reads use Android `getprop`, whose
empty default permits absent OEM keys; `resetprop` returns failure for missing keys
and is reserved for writes in this pass. The host command fixture reproduces that
missing-key exit status and runs the actual management boot transaction.
Failure records startup failure and a bounded, boot-scoped cause for the status
response and WebUI details, leaving the gate closed. Stop-token acknowledgement prevents a
stale enable from reopening the gate. Sessions and individual property/DPI writes
retain their enable generation: a rapid stop/re-enable cancels the old generation.
Standalone module conflicts require reboot. A pending toolbox update closes both
the native activation gate and management enable operation until reboot. Empty
enable/stop acknowledgements never count as enabled; stop can replace corrupt tokens.

Global-property cleanup tracks attempted writes and compares the current value
with the applied value before
restoring. This avoids overwriting a later external edit, but global-property
backup is companion-process state: companion crashes and power loss can lose that
backup. Before the first global-property write of a foreground session, a private atomic `global-active` marker
records boot ID, companion PID/start time and enable generation. A missing/dead,
zombie or reused owner blocks further injection and enabling; it does not create
a replacement backup from the remaining spoofed values. The marker is removed only
after successful cleanup by that owner, or during initialization of a new boot.
Same-boot unfinished ownership blocks late initialization before property writes.
Corrupt markers fail closed and are retained for manual inspection. The marker
is ownership evidence, not a persistent copy of the original property values.
A reboot may be required. Cleanup failure markers identify their boot; a
successful boot pass clears an older boot’s global marker after density recovery.
Density recovery requires a readback for the exact recorded user. A mismatched
user leaves the journal intact and performs no restore write. The pre-mutation
baseline must fit the helper’s positive Java integer range; it is checked before
publishing the journal or changing density. Density has a durable private recovery journal,
independent of companion memory, and retains the journal if recovery fails.
Recovery also validates the recorded user, original override and applied density
before invoking the platform. A syntactically valid but out-of-range record remains
intact and cannot be mistaken for a later settings edit. Invalid activation values
are rejected before recovery or publication can replace an existing record. Legacy
zero/unset baseline records still normalize to reset.
The current user must also match the profile-bound user before publishing a new
density journal. A user switch between the focus observation and baseline read
therefore cannot apply that profile to the newly active user. Writes and recovery
continue to address the recorded user explicitly.

The density helper uses explicit user IDs, following the window manager interface
at AOSP frameworks/base
[`99b01a65cc4c104933788b3143285ab6bae65827`](https://android.googlesource.com/platform/frameworks/base/+/99b01a65cc4c104933788b3143285ab6bae65827/services/core/java/com/android/server/wm/WindowManagerShellCommand.java).
Package/user, PID start time and confirmed focused window gate global activation.
One session monitor owns foreground observations. Session state and mutations are
serialized by their ownership mutex; Binder callbacks only send bounded,
coalesced notifications. Periodic checks remain active if observer registration
fails. Queries are rate limited to at most one every 200 ms, with a normal 500 ms
period. This is a scheduling bound, not a device performance measurement.
The registry retains up to 256 live process-bound targets, deduplicates identical
registrations and removes dead or stopped generations after recovery. Registering
a background target preserves the active owner. Switching from A to B restores A
before applying B; returning to the still-live A can activate it without another
Zygisk callback. Unknown focus has a two-second grace period before restoration.
Failed restoration retains the owner and blocks another activation.
Window dumps are filtered before the 64 KiB output limit is applied. On the
[AOSP display dump layout](https://android.googlesource.com/platform/frameworks/base/+/99b01a65cc4c104933788b3143285ab6bae65827/services/core/java/com/android/server/wm/DisplayContent.java),
only display 0 can authorize the global profile because the density helper targets
display 0. Unscoped conflicting focuses, missing users and null focus remain unknown;
a previous focused activity does not override an explicit null current focus.
The Android helper preserves positive integer overrides without an arbitrary
upper threshold, and normalizes the zero/unset sentinel to reset. These semantics
follow the [AOSP window manager implementation](https://android.googlesource.com/platform/frameworks/base/+/99b01a65cc4c104933788b3143285ab6bae65827/services/core/java/com/android/server/wm/WindowManagerService.java).
An unstartable management executable (exit 126/127) releases late property work to
the legacy/PI path. A normal failed boot transaction does not trigger a second
unowned pass. Uninstall reports a pending global cleanup as failure so its private
recovery data is retained.

TOML is parsed and checked for embedded NUL characters in keys and values before
creating a native property plan. This also checks unused templates; no truncated
C string may be published through a configuration save. Custom property names and
mutable value lengths follow [AOSP init validation](https://android.googlesource.com/platform/system/core/+/68be0c2c0006a0740d0b1809abe4717308f90d15/init/util.cpp).
Non-`ro.*` values must fit the 91-byte inline payload; allowing long-value records
would conflict with bionic's mutable read path. Read-only properties retain long-value support.
SDK integer and DPI limits are checked by the shared parser for every direct app
and template, including unused or shadowed records. Invalid values are rejected
before JNI fields are modified; the native path cannot silently discard an invalid
density while the management path rejects it. The positive Java integer SDK bound
follows the [JNI primitive type contract](https://docs.oracle.com/en/java/javase/21/docs/specs/jni/types.html).
The canonical `custom_props."ro.build.version.sdk"` override has the same positive
Java integer bound and must use canonical decimal notation. Empty, signed,
zero-padded, fractional and overflowing strings are rejected; `__DELETE__` retains
its existing skip-JNI deletion semantics. The JNI adapter checks SDK conversion
before modifying any Build field, including when called directly with a plan.

Commands and frames have deadlines; stop closes new injection immediately, while
cleanup can take longer and reports pending failures.

## Zygisk integration

Activation state and configuration remain private under `/data/adb/duck-device-faker`.
Application callbacks must resolve them through the root companion: the zygote
SELinux domain can be denied access even while the management process reports
the engine ready and enabled. The companion validates the saved configuration,
selects the exact package and Android user with a bare-package fallback, and
returns only the merged profile and its diagnostics. It checks the activation
generation during resolution and again before JNI or property changes.

Upstream Device Faker also moves profile selection into the companion for Zygisk
Next 1.5.3. The embedded engine reads the saved file on each resolution so a
new app process uses the latest saved configuration.
[Upstream commit](https://github.com/Seyud/device_faker/commit/e43b74ed7986114ee5bafab7c0291428ba53d6c5)

The picker uses the installed KernelSU package API to distinguish Android users.
When the host has no user metadata, the picker offers the package-wide key and
preserves existing user-specific assignments.

The public [Zygisk API v4 header](https://github.com/topjohnwu/zygisk-module-sample/blob/7bb941ac8edfcffd1d23761e401c45ca95409dc1/module/jni/zygisk.hpp)
is the ABI contract. The composite callback table registers once and dispatches PI
before Device Faker, deferring library unload until callbacks finish. PI-selected
processes receive no Device Faker callback. Companion routing validates a versioned
frame and owns descriptors explicitly. Original header copyright is retained.
Package extraction falls back to the process name when the data-directory Java
reference is null, and removes the process suffix before matching a profile.
The enable generation is rechecked after configuration resolution and before hooks.

[ZygiskNext documentation](https://github.com/LSPosed/ZygiskNext/tree/db994f8caebd440eedd02beab38ca62f3d1f8a2a)
distinguishes ordinary Zygisk application callbacks from its init-oriented API and
HyperOS native-only callbacks. The embedded engine requires ordinary Android
ART/JNI Zygisk callbacks; the native-only HyperOS runtime is not a supported target.
No proprietary ZygiskNext implementation is bundled or modified.

Pre-specialization diagnostics remain in a bounded process-local buffer until
the companion connection is available. It retains at most 24 KiB and 256 recent
lines, truncates each line at a UTF-8 boundary within 2 KiB, and reports how many
older lines were dropped. The bound leaves room for worst-case JSON escaping in
the 256 KiB companion frame. Draining resets the buffer; excessive debug output
cannot cause the entire diagnostic frame to exceed that transport limit. This
does not impose a rotation policy on the companion's on-disk log file.

Build field lookup follows [Android JNI guidance](https://developer.android.com/ndk/guides/jni-tips)
and the JNI library’s typed lookup errors. Missing fields are skipped individually;
other lookup or initialization failures abort the hook. For example,
[`Build.SOC_MODEL` starts at API 31](https://developer.android.com/reference/android/os/Build#SOC_MODEL).
A missing field on older Android must not prevent subsequent fingerprint/version
updates. An exception already pending on entry is preserved. A host JVM fixture
exercises the actual Rust JNI hook against a class without `SOC_MODEL`; it is not
an ART or OEM compatibility test. An explicit SDK override updates both `SDK_INT`
and the deprecated string `SDK`, whose shared source is shown in
[AOSP Build](https://android.googlesource.com/platform/frameworks/base/+/99b01a65cc4c104933788b3143285ab6bae65827/core/java/android/os/Build.java).
JNI consumes the same final property map as COW/global adapters. Canonical custom
keys therefore override top-level fields consistently, including custom-only
profiles. An absent/deleted key leaves its existing Java field untouched, while
an explicit empty value writes an empty string. Product name, marketing name and
security-patch custom overrides update the same derived aliases as their top-level
fields before precise custom keys are applied. An explicitly specified alias still
wins, and inferred OEM aliases retain the existing absent-key filter.

## Interface and accessibility

The interface applies Material 3 Expressive hierarchy and tonal surfaces while
following [Android accessibility](https://developer.android.com/design/ui/mobile/guides/foundations/accessibility)
and [Apple accessibility principles](https://developer.apple.com/design/human-interface-guidelines/accessibility).
[Google's Material 3 Expressive overview](https://blog.google/products-and-platforms/platforms/android/material-3-expressive-android-wearos-launch/)
and [Material design research](https://design.google/library/expressive-material-design-google-research)
are the visual references. Section headings and field surfaces share a leading
alignment, following [Apple layout guidance](https://developer.apple.com/design/human-interface-guidelines/layout).
Controls use the shared design tokens, explicit labels,
visible state text and 48 px minimum touch targets. Editing, preview, apply and
power state are separate. Unsaved drafts persist across navigation. The editor caps manual input length
and retains a bounded draft even when multibyte text exceeds the 48 KiB publication
limit. It shows a localized error linked to the text area; oversized text cannot
be previewed/applied. Identical cached/saved content uses the current revision. Source code
and TOML remain left-to-right within translated or right-to-left layouts. Counts
use locale-aware number formatting. Startup failure suppresses the generic waiting
notice; an armed but blocked engine reports unmet conditions rather than claiming injection.
Preview requests retain a generation invalidated by edits or page disposal, including
edits that return to the original text. A successful stop updates cached power state
before readback, so a failed status refresh cannot make the engine appear enabled again.
Changing the saved revision also invalidates pending/visible previews. An apply
confirmation closes whenever its preview changes, including an external refresh
while a dirty draft is retained, so it cannot confirm a stale candidate.
Enable acknowledgements also update cached state before readback, following
[TanStack mutation-response guidance](https://tanstack.com/query/latest/docs/framework/vue/guides/updates-from-mutation-responses).
A later stop or page disposal invalidates pending enable responses and errors.
A configuration-save acknowledgement updates the shared saved snapshot, preserves
edits made while saving, and cannot clear another page's stored draft after the
submitting page has closed. Retained edits use the new saved revision as their
base. Invalid saved configuration exposes its technical parse details alongside
the localized error, following [Apple feedback guidance](https://developer.apple.com/design/human-interface-guidelines/feedback).
The property-mode restriction is explained in all sixteen locale dictionaries and
is programmatically associated with the TOML field. Technical diagnostics remain
left-to-right inside RTL pages; their disclosure is keyboard accessible.
Runtime template names use bidirectional isolation and localized list separators,
following [W3C inline bidirectional text guidance](https://www.w3.org/International/articles/inline-bidi-markup/).
Template-name input determines its direction from the entered text. Confirmation
dialogs preserve intrinsic row heights and scroll rather than compressing the
description into their actions at large text sizes.
Manufacturer, brand and model inputs likewise determine direction from their
content; machine identifiers retain LTR. Arabic package-help examples isolate
`@0` and `@999` so punctuation and digits stay in their logical order, following
[W3C direction guidance for forms and runtime text](https://www.w3.org/International/questions/qa-html-dir).

Sixteen locale dictionaries share the same keys. Browser checks cover all locales
at 320 px, light/dark themes, 200% root font size, draft preservation and independent
stop during startup failure. Automated geometry checks do not certify translation
quality, TalkBack behavior or every dynamic device theme; those need device review.

## Reproduction and limits

```sh
cargo test --locked --workspace
cargo test --locked -p duck-identity
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --manifest-path components/device-faker/manager/Cargo.toml --target-dir target/device-faker-manager
cargo build --locked --manifest-path components/device-faker/manager/Cargo.toml --target-dir target/device-faker-manager
python3 scripts/test-device-faker.py
python3 scripts/test-device-identity.py
python3 scripts/test-zygisk-runtime.py
pnpm --dir ui test
pnpm --dir ui typecheck
pnpm --dir ui lint
pnpm --dir ui exec playwright test e2e/device-faker.spec.ts
python3 scripts/build-play-integrity.py
```

The installation ZIP contains one root-manager module, one Zygisk library per ABI,
both management CLIs, licenses, hashes and corresponding-source links pinned to
the build commit. Device Faker remains an ordinary source component statically
linked into that module, with no Git submodule or second installable root module.
Packaging rejects modified source checkouts and gitlinks, verifies artifact hashes
and notices, preserves executable bits, and publishes the ZIP atomically after CRC validation.
Host tests, ABI harnesses, source inspection and Android cross-compilation do not
prove real injection, every OEM bionic layout, JNI field availability or actual
property/density restoration on a device. `injection_verified` remains false.
