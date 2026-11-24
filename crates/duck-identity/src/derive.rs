//! Domain-separated derivation of every identifier in an [`IdentityPlan`].
//!
//! One seed, one HKDF-SHA256 instance per identifier. Labels and contexts are
//! both explicit: a value can never be moved to a different purpose without
//! changing its derived bytes, and there is no shared mutable state.

use anyhow::{Context, Result, bail};
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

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
) -> Result<IdentityPlan> {
    let seed = decode_seed(seed_hex)?;
    let user = user_id.to_string();
    // Hardware identifiers are device-wide; Android users share them.
    let device_context = context(&[profile]);
    // SSAID is scoped to the Android user and the signing certificate.
    let user_context = context(&[profile, &user]);
    // App-scoped identifiers additionally include the package and user.
    let app_context = context(&[profile, &user, package]);

    let mut ssaid_key = [0u8; 32];
    expand(&seed, "ssaid-key", &user_context, &mut ssaid_key);

    let mut serial = [0u8; 14];
    expand(&seed, "serial", &device_context, &mut serial);
    let serial = format!(
        "{}{}",
        char::from(b'0' + serial[0] % 10),
        format::alnum(&serial[1..], 13)
    );

    let imei = (0..2)
        .map(|slot| {
            let mut entropy = [0u8; 6];
            expand(
                &seed,
                &format!("imei:{slot}"),
                &device_context,
                &mut entropy,
            );
            format::imei(family.tac(), &format::digits(&entropy, 6))
        })
        .collect();

    let meid = (0..2)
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

    let imsi = (0..2)
        .map(|slot| {
            let mut entropy = [0u8; 9];
            expand(
                &seed,
                &format!("imsi:{slot}"),
                &device_context,
                &mut entropy,
            );
            format!("310260{}", format::digits(&entropy, 9))
        })
        .collect();

    let iccid = (0..2)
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

    let mut media_drm = [0u8; 32];
    expand(&seed, "media-drm", &app_context, &mut media_drm);

    let mut advertising = [0u8; 16];
    expand(&seed, "advertising-id", &app_context, &mut advertising);
    let mut appset = [0u8; 16];
    expand(&seed, "appset-id", &app_context, &mut appset);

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
        media_drm: format::hex_lower(&media_drm),
        advertising_id: format::uuid_v4(&advertising),
        appset_id: format::uuid_v4(&appset),
        tac: family.tac().to_owned(),
    })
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
