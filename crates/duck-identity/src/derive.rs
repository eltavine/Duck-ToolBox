//! Domain-separated derivation of every identifier in an [`IdentityPlan`].
//!
//! One seed, one HKDF-SHA256 instance per identifier. Labels and contexts are
//! both explicit: a value can never be moved to a different purpose without
//! changing its derived bytes, and there is no shared mutable state.

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use crate::options::{DeriveOptions, clean};
use crate::{CONTRACT, IdentityPlan, format};

/// Device family used for values that are visible in the number itself, such
/// as the IMEI type allocation code. Profiles that do not identify a Pixel
/// still receive a valid Google-style TAC rather than a hardware value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Pixel,
    Generic,
}

impl Family {
    pub fn for_device(brand: Option<&str>, model: Option<&str>) -> Self {
        let brand = brand.unwrap_or_default();
        let model = model.unwrap_or_default().to_ascii_lowercase();
        if brand.eq_ignore_ascii_case("google") || model.starts_with("pixel") {
            Self::Pixel
        } else {
            Self::Generic
        }
    }

    /// Pixel 7 (`panther`) TAC. Multiple TACs are registered to one model; this
    /// value is used only to keep the generated IMEI self-consistent.
    pub const fn tac(self) -> &'static str {
        match self {
            Self::Pixel => "35444980",
            Self::Generic => "35391805",
        }
    }
}

/// Returns a brand-appropriate 8-digit GSMA TAC for the target profile when no
/// explicit `[identity] tac` or IMEI override is configured.
pub fn suggested_tac(brand: Option<&str>, model: Option<&str>) -> &'static str {
    let brand_lc = brand.unwrap_or_default().trim().to_ascii_lowercase();
    let model_lc = model.unwrap_or_default().trim().to_ascii_lowercase();
    if brand_lc == "google" || model_lc.starts_with("pixel") {
        "35444980"
    } else if brand_lc.contains("samsung") || model_lc.starts_with("sm-") {
        "35280911"
    } else if brand_lc.contains("xiaomi")
        || brand_lc.contains("redmi")
        || brand_lc.contains("poco")
        || model_lc.starts_with("2") && model_lc.len() >= 10 && model_lc.ends_with('g')
    {
        "86822706"
    } else if brand_lc.contains("oneplus") {
        "86971806"
    } else if brand_lc.contains("oppo") || brand_lc.contains("realme") {
        "86420706"
    } else if brand_lc.contains("vivo") || brand_lc.contains("iqoo") {
        "86739106"
    } else if brand_lc.contains("motorola") || model_lc.starts_with("moto") {
        "35897211"
    } else if brand_lc.contains("sony") || model_lc.starts_with("xq-") {
        "35584911"
    } else if brand_lc.contains("nothing") {
        "35629311"
    } else if brand_lc.contains("asus") || model_lc.starts_with("asus_") {
        "35402811"
    } else if brand_lc.contains("honor") {
        "86591306"
    } else if brand_lc.contains("huawei") {
        "86301406"
    } else {
        Family::Generic.tac()
    }
}

/// Display values used by surfaces that need a human-readable device identity.
#[derive(Clone, Copy, Debug)]
pub struct DeviceInfo<'a> {
    pub model: &'a str,
    pub build_id: &'a str,
    pub android_version: &'a str,
}

/// Derives a complete plan from a 32-byte hexadecimal seed.
///
/// `profile` identifies the logical fake device (for example brand/model/product)
/// and `package` scopes app-owned identifiers such as the DRM ID. No identifier
/// depends on wall-clock time, process state or iteration order.
pub fn derive(
    seed_hex: &str,
    profile: &str,
    package: &str,
    user_id: u32,
    family: Family,
    device: DeviceInfo<'_>,
) -> Result<IdentityPlan> {
    derive_with_options(
        seed_hex,
        profile,
        package,
        user_id,
        family,
        device,
        &DeriveOptions::all_enabled(),
    )
}

/// Derives a complete plan from a 32-byte hexadecimal seed with optional
/// fine-grained parameters, surface toggles, and per-identifier overrides.
pub fn derive_with_options(
    seed_hex: &str,
    profile: &str,
    package: &str,
    user_id: u32,
    family: Family,
    device: DeviceInfo<'_>,
    options: &DeriveOptions,
) -> Result<IdentityPlan> {
    options.validate()?;
    let seed = decode_seed(seed_hex)?;
    let overrides = &options.overrides;
    let user = user_id.to_string();
    // Hardware identifiers are device-wide; Android users share them.
    let device_context = context(&[profile]);
    // SSAID is scoped to the Android user and the signing certificate.
    let user_context = context(&[profile, &user]);
    // App-scoped identifiers additionally include the package and user.
    let app_context = context(&[profile, &user, package]);

    let mut ssaid_key = [0u8; 32];
    expand(&seed, "ssaid-key", &user_context, &mut ssaid_key);

    let mut serial_bytes = [0u8; 14];
    expand(&seed, "serial", &device_context, &mut serial_bytes);
    let serial = clean(&overrides.serial)
        .map(str::to_owned)
        .unwrap_or_else(|| {
            format!(
                "{}{}",
                char::from(b'0' + serial_bytes[0] % 10),
                format::alnum(&serial_bytes[1..], 13)
            )
        });

    let effective_tac = clean(&options.tac)
        .or_else(|| clean(&overrides.imei).map(|imei| &imei[..8]))
        .unwrap_or(family.tac());

    let mut imei: Vec<String> = (0..2)
        .map(|slot| {
            let mut entropy = [0u8; 6];
            expand(
                &seed,
                &format!("imei:{slot}"),
                &device_context,
                &mut entropy,
            );
            format::imei(effective_tac, &format::digits(&entropy, 6))
        })
        .collect();
    if let Some(value) = clean(&overrides.imei) {
        imei[0] = value.to_owned();
    }
    if let Some(value) = clean(&overrides.imei2) {
        imei[1] = value.to_owned();
    }

    let mut meid: Vec<String> = (0..2)
        .map(|slot| {
            let mut entropy = [0u8; 7];
            expand(
                &seed,
                &format!("meid:{slot}"),
                &device_context,
                &mut entropy,
            );
            format::hex_upper(&entropy)
        })
        .collect();
    if let Some(value) = clean(&overrides.meid) {
        meid[0] = value.to_ascii_uppercase();
    }
    if let Some(value) = clean(&overrides.meid2) {
        meid[1] = value.to_ascii_uppercase();
    }

    let mcc_mnc = clean(&options.mcc_mnc).unwrap_or("310260");
    let msin_len = 15usize.saturating_sub(mcc_mnc.len());
    let mut imsi: Vec<String> = (0..2)
        .map(|slot| {
            let mut entropy = [0u8; 10];
            expand(
                &seed,
                &format!("imsi:{slot}"),
                &device_context,
                &mut entropy[..msin_len],
            );
            format!(
                "{mcc_mnc}{}",
                format::digits(&entropy[..msin_len], msin_len)
            )
        })
        .collect();
    if let Some(value) = clean(&overrides.imsi) {
        imsi[0] = value.to_owned();
    }
    if let Some(value) = clean(&overrides.imsi2) {
        imsi[1] = value.to_owned();
    }

    let mut iccid: Vec<String> = (0..2)
        .map(|slot| {
            let mut entropy = [0u8; 17];
            expand(
                &seed,
                &format!("iccid:{slot}"),
                &device_context,
                &mut entropy,
            );
            format::iccid(&format!("89{}", format::digits(&entropy, 17)))
        })
        .collect();
    if let Some(value) = clean(&overrides.iccid) {
        iccid[0] = value.to_owned();
    }
    if let Some(value) = clean(&overrides.iccid2) {
        iccid[1] = value.to_owned();
    }

    let mut media_drm_bytes = [0u8; 32];
    expand(&seed, "media-drm", &app_context, &mut media_drm_bytes);
    let media_drm = clean(&overrides.media_drm)
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| format::hex_lower(&media_drm_bytes));

    let mut advertising = [0u8; 16];
    expand(&seed, "advertising-id", &app_context, &mut advertising);
    let advertising_id = if options.spoof_advertising_id {
        clean(&overrides.advertising_id)
            .map(str::to_ascii_lowercase)
            .unwrap_or_else(|| format::uuid_v4(&advertising))
    } else {
        String::new()
    };

    let mut appset = [0u8; 16];
    expand(&seed, "appset-id", &app_context, &mut appset);
    let appset_id = if options.spoof_appset_id {
        clean(&overrides.appset_id)
            .map(str::to_ascii_lowercase)
            .unwrap_or_else(|| format::uuid_v4(&appset))
    } else {
        String::new()
    };

    // 16 bytes encode as the 22-character URL-safe ID used by Firebase.
    let mut firebase = [0u8; 16];
    expand(&seed, "firebase-id", &app_context, &mut firebase);
    let firebase_id = if options.spoof_firebase_id {
        clean(&overrides.firebase_id)
            .map(str::to_owned)
            .unwrap_or_else(|| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(firebase))
    } else {
        String::new()
    };

    // A locally administered unicast address, matching Android's randomized
    // Wi-Fi MAC convention rather than a factory address.
    let mut mac_bytes = [0u8; 6];
    expand(&seed, "mac", &device_context, &mut mac_bytes);
    mac_bytes[0] = (mac_bytes[0] & 0xfc) | 0x02;
    let mac = clean(&overrides.mac)
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| format::mac(&mac_bytes));

    let mut bluetooth_mac_bytes = [0u8; 6];
    expand(
        &seed,
        "bluetooth-mac",
        &device_context,
        &mut bluetooth_mac_bytes,
    );
    bluetooth_mac_bytes[0] = (bluetooth_mac_bytes[0] & 0xfc) | 0x02;
    let bluetooth_mac = if options.spoof_bluetooth_mac {
        clean(&overrides.bluetooth_mac)
            .map(str::to_ascii_lowercase)
            .unwrap_or_else(|| format::mac(&bluetooth_mac_bytes))
    } else {
        String::new()
    };

    let mut mac_key = [0u8; 32];
    expand(&seed, "mac-key", &device_context, &mut mac_key);
    let mut sensor_key = [0u8; 32];
    expand(&seed, "sensor-key", &app_context, &mut sensor_key);
    let mut media_store_key = [0u8; 32];
    expand(&seed, "media-store-key", &app_context, &mut media_store_key);
    let mut storage_key = [0u8; 32];
    expand(&seed, "storage-key", &device_context, &mut storage_key);

    let mut vulkan_device_bytes = [0u8; 16];
    expand(
        &seed,
        "vulkan-device-uuid",
        &device_context,
        &mut vulkan_device_bytes,
    );
    let mut vulkan_driver_bytes = [0u8; 16];
    expand(
        &seed,
        "vulkan-driver-uuid",
        &device_context,
        &mut vulkan_driver_bytes,
    );
    let mut vulkan_pipeline_bytes = [0u8; 16];
    expand(
        &seed,
        "vulkan-pipeline-uuid",
        &device_context,
        &mut vulkan_pipeline_bytes,
    );
    let (vulkan_device_uuid, vulkan_driver_uuid, vulkan_pipeline_uuid) = if options.spoof_vulkan {
        (
            clean(&overrides.vulkan_device_uuid)
                .map(str::to_ascii_lowercase)
                .unwrap_or_else(|| format::hex_lower(&vulkan_device_bytes)),
            clean(&overrides.vulkan_driver_uuid)
                .map(str::to_ascii_lowercase)
                .unwrap_or_else(|| format::hex_lower(&vulkan_driver_bytes)),
            clean(&overrides.vulkan_pipeline_uuid)
                .map(str::to_ascii_lowercase)
                .unwrap_or_else(|| format::hex_lower(&vulkan_pipeline_bytes)),
        )
    } else {
        (String::new(), String::new(), String::new())
    };

    let mut generation = [0u8; 8];
    expand(
        &seed,
        "media-store-generation",
        &device_context,
        &mut generation,
    );
    let media_store_generation =
        (u64::from_be_bytes(generation) & 0x7fff_ffff_ffff_ffff).max(1) as i64;

    let model = nonempty(device.model, "Pixel 7");
    let build_id = nonempty(device.build_id, "CP4A.261105.040.A1");
    let android_version = nonempty(device.android_version, "17");
    let (webview_model, webview_platform_version, webview_full_version, webview_user_agent) =
        if options.spoof_webview {
            let platform_ver = if !android_version.contains('.') {
                format!("{android_version}.0.0")
            } else if android_version.matches('.').count() == 1 {
                format!("{android_version}.0")
            } else {
                android_version.to_owned()
            };
            let full_ver = clean(&options.webview_full_version)
                .unwrap_or("140.0.7339.207")
                .to_owned();
            let ua = clean(&overrides.webview_user_agent)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    format!(
                        "Mozilla/5.0 (Linux; Android {android_version}; {model} Build/{build_id}; wv) \
AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/{full_ver} \
Mobile Safari/537.36"
                    )
                });
            (model.to_owned(), platform_ver, full_ver, ua)
        } else {
            (String::new(), String::new(), String::new(), String::new())
        };
    let mut eid_bytes = [0u8; 32];
    expand(&seed, "eid", &device_context, &mut eid_bytes);
    let eid = if options.spoof_eid {
        clean(&overrides.eid)
            .map(str::to_owned)
            .unwrap_or_else(|| format::digits(&eid_bytes, 32))
    } else {
        String::new()
    };

    // GSF android_id is a positive 64-bit decimal integer scoped to the device
    // and Android user. Setting bit 60 keeps the derived decimal in the same
    // 19-digit range observed on real GMS devices.
    let mut gsf_bytes = [0u8; 8];
    expand(&seed, "gsf-id", &user_context, &mut gsf_bytes);
    let gsf_id = if options.spoof_gsf_id {
        clean(&overrides.gsf_id)
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let value =
                    (u64::from_be_bytes(gsf_bytes) & 0x7fff_ffff_ffff_ffff) | 0x1000_0000_0000_0000;
                value.to_string()
            })
    } else {
        String::new()
    };

    let device_name = if options.spoof_device_name {
        clean(&overrides.device_name)
            .map(str::to_owned)
            .unwrap_or_else(|| model.to_owned())
    } else {
        String::new()
    };

    let mut boot_count_bytes = [0u8; 4];
    expand(&seed, "boot-count", &device_context, &mut boot_count_bytes);
    let boot_count = if options.spoof_boot_count {
        3 + (u32::from_be_bytes(boot_count_bytes) % 46) as i32
    } else {
        0
    };

    let mut boot_id_bytes = [0u8; 16];
    expand(&seed, "boot-id", &device_context, &mut boot_id_bytes);
    let boot_id = format::uuid_v4(&boot_id_bytes);

    let preserve_carrier_prefix = clean(&options.mcc_mnc).is_none()
        && clean(&overrides.imsi).is_none()
        && clean(&overrides.imsi2).is_none()
        && clean(&overrides.iccid).is_none()
        && clean(&overrides.iccid2).is_none();
    let preserve_webview_version = options.spoof_webview
        && clean(&options.webview_full_version).is_none()
        && clean(&overrides.webview_user_agent).is_none();
    let spoof_native_drm = options.spoof_native_drm;

    Ok(IdentityPlan {
        version: CONTRACT,
        profile: profile.to_owned(),
        package_name: package.to_owned(),
        user_id,
        ssaid_key: format::hex_lower(&ssaid_key),
        serial,
        imei,
        meid,
        imsi,
        iccid,
        media_drm,
        advertising_id,
        appset_id,
        tac: effective_tac.to_owned(),
        firebase_id,
        mac,
        mac_key: format::hex_lower(&mac_key),
        sensor_key: format::hex_lower(&sensor_key),
        storage_key: format::hex_lower(&storage_key),
        vulkan_device_uuid,
        vulkan_driver_uuid,
        vulkan_pipeline_uuid,
        webview_user_agent,
        media_store_generation,
        bluetooth_mac,
        media_store_key: format::hex_lower(&media_store_key),
        webview_model,
        webview_platform_version,
        webview_full_version,
        eid,
        gsf_id,
        device_name,
        boot_count,
        boot_id,
        preserve_carrier_prefix,
        preserve_webview_version,
        spoof_native_drm,
    })
}

fn nonempty<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.trim().is_empty() {
        fallback
    } else {
        value.trim()
    }
}

fn decode_seed(value: &str) -> Result<[u8; 32]> {
    let bytes = hex::decode(value.trim()).context("identity seed must be hexadecimal")?;
    let seed: [u8; 32] = bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("identity seed must contain exactly 32 bytes"))?;
    if seed.iter().all(|byte| *byte == 0) {
        bail!("identity seed must not be all zero");
    }
    Ok(seed)
}

fn expand(seed: &[u8; 32], label: &str, context: &str, out: &mut [u8]) {
    Hkdf::<Sha256>::new(Some(context.as_bytes()), seed)
        .expand(label.as_bytes(), out)
        .expect("HKDF output stays within the SHA-256 expansion bound");
}

/// Length-prefixes each field so concatenated contexts cannot be ambiguous.
fn context(parts: &[&str]) -> String {
    let mut value = String::new();
    for part in parts {
        value.push_str(&part.len().to_string());
        value.push(':');
        value.push_str(part);
    }
    value
}

/// Derives the 16-character lowercase SSAID that a signer sees on this profile.
///
/// `material` is the concatenation of the same length-prefixed DER certificate
/// bytes used by AOSP's `SettingsProvider`, so the Java hook can produce it at
/// runtime from the installed signing certificates.
pub fn ssaid(ssaid_key_hex: &str, material: &[u8]) -> Result<String> {
    let key = hex::decode(ssaid_key_hex).context("SSAID key must be hexadecimal")?;
    if key.len() != 32 {
        bail!("SSAID key must contain exactly 32 bytes");
    }
    let mut mac = Hmac::<Sha256>::new_from_slice(&key)
        .map_err(|_| anyhow::anyhow!("SSAID key is not a valid HMAC key"))?;
    mac.update(material);
    Ok(format::hex_lower(&mac.finalize().into_bytes()[..8]))
}
