//! Fine-grained derivation parameters, surface toggles, and explicit overrides
//! for [`crate::IdentityPlan`].

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::format;

/// Optional derivation controls and explicit overrides applied on top of
/// seed-based deterministic derivation.
///
/// Every field defaults to preserving the original deterministic derivation
/// contract so configurations that specify only `[identity] seed` behave
/// identically.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeriveOptions {
    /// Optional 8-digit IMEI Type Allocation Code overriding [`crate::Family::tac`].
    #[serde(default)]
    pub tac: Option<String>,
    /// Optional 5- or 6-digit carrier MCC+MNC prefix for IMSI derivation (default `310260`).
    #[serde(default)]
    pub mcc_mnc: Option<String>,
    /// Optional Chromium/WebView version string (default `140.0.7339.207`).
    #[serde(default)]
    pub webview_full_version: Option<String>,
    /// Optional surface toggles (all default to `true`).
    #[serde(default = "default_true")]
    pub spoof_advertising_id: bool,
    #[serde(default = "default_true")]
    pub spoof_appset_id: bool,
    #[serde(default = "default_true")]
    pub spoof_firebase_id: bool,
    #[serde(default = "default_true")]
    pub spoof_vulkan: bool,
    #[serde(default = "default_true")]
    pub spoof_bluetooth_mac: bool,
    #[serde(default = "default_true")]
    pub spoof_webview: bool,
    #[serde(default = "default_true")]
    pub spoof_eid: bool,
    #[serde(default = "default_true")]
    pub spoof_gsf_id: bool,
    #[serde(default = "default_true")]
    pub spoof_device_name: bool,
    #[serde(default = "default_true")]
    pub spoof_boot_count: bool,
    #[serde(default = "default_true")]
    pub spoof_native_drm: bool,
    /// Explicit per-identifier overrides; omitted/empty entries use seed derivation.
    #[serde(default)]
    pub overrides: IdentityOverrides,
}

impl Default for DeriveOptions {
    fn default() -> Self {
        Self::all_enabled()
    }
}

const fn default_true() -> bool {
    true
}

impl DeriveOptions {
    /// Returns a default configuration with all optional surfaces enabled.
    pub fn all_enabled() -> Self {
        Self {
            tac: None,
            mcc_mnc: None,
            webview_full_version: None,
            spoof_advertising_id: true,
            spoof_appset_id: true,
            spoof_firebase_id: true,
            spoof_vulkan: true,
            spoof_bluetooth_mac: true,
            spoof_webview: true,
            spoof_eid: true,
            spoof_gsf_id: true,
            spoof_device_name: true,
            spoof_boot_count: true,
            spoof_native_drm: true,
            overrides: IdentityOverrides::default(),
        }
    }

    /// Validates every non-empty parameter and explicit override against
    /// Android / telephony / RFC format contracts.
    pub fn validate(&self) -> Result<()> {
        if let Some(tac) = clean(&self.tac)
            && !is_digits(tac, 8)
        {
            bail!("identity tac must be exactly 8 decimal digits");
        }
        if let Some(mcc_mnc) = clean(&self.mcc_mnc)
            && !((5..=6).contains(&mcc_mnc.len()) && mcc_mnc.bytes().all(|b| b.is_ascii_digit()))
        {
            bail!("identity mcc_mnc must be 5 or 6 decimal digits");
        }
        if let Some(ver) = clean(&self.webview_full_version)
            && !valid_version(ver)
        {
            bail!(
                "identity webview_full_version must be dotted digits (for example 140.0.7339.207)"
            );
        }
        self.overrides.validate()
    }
}

/// Explicit per-field overrides for an [`crate::IdentityPlan`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityOverrides {
    #[serde(default)]
    pub serial: Option<String>,
    #[serde(default)]
    pub imei: Option<String>,
    #[serde(default)]
    pub imei2: Option<String>,
    #[serde(default)]
    pub meid: Option<String>,
    #[serde(default)]
    pub meid2: Option<String>,
    #[serde(default)]
    pub imsi: Option<String>,
    #[serde(default)]
    pub imsi2: Option<String>,
    #[serde(default)]
    pub iccid: Option<String>,
    #[serde(default)]
    pub iccid2: Option<String>,
    #[serde(default)]
    pub eid: Option<String>,
    #[serde(default)]
    pub mac: Option<String>,
    #[serde(default)]
    pub bluetooth_mac: Option<String>,
    #[serde(default)]
    pub media_drm: Option<String>,
    #[serde(default)]
    pub advertising_id: Option<String>,
    #[serde(default)]
    pub appset_id: Option<String>,
    #[serde(default)]
    pub firebase_id: Option<String>,
    #[serde(default)]
    pub webview_user_agent: Option<String>,
    #[serde(default)]
    pub vulkan_device_uuid: Option<String>,
    #[serde(default)]
    pub vulkan_driver_uuid: Option<String>,
    #[serde(default)]
    pub vulkan_pipeline_uuid: Option<String>,
    #[serde(default)]
    pub gsf_id: Option<String>,
    #[serde(default)]
    pub device_name: Option<String>,
}

impl IdentityOverrides {
    pub fn validate(&self) -> Result<()> {
        if let Some(serial) = clean(&self.serial)
            && (serial.len() > 32
                || serial.eq_ignore_ascii_case("unknown")
                || serial.bytes().all(|b| b == b'0')
                || !serial
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
        {
            bail!(
                "identity serial override must be 1–32 non-placeholder ASCII alphanumeric, '-' or '_' characters"
            );
        }
        for (label, value) in [("imei", &self.imei), ("imei2", &self.imei2)] {
            if let Some(v) = clean(value)
                && (!is_digits(v, 15) || !format::luhn_valid(v))
            {
                bail!("identity {label} override must be 15 Luhn-valid digits");
            }
        }
        for (label, value) in [("meid", &self.meid), ("meid2", &self.meid2)] {
            if let Some(v) = clean(value)
                && !is_hex(v, 14)
            {
                bail!("identity {label} override must be 14 hexadecimal characters");
            }
        }
        for (label, value) in [("imsi", &self.imsi), ("imsi2", &self.imsi2)] {
            if let Some(v) = clean(value)
                && !is_digits(v, 15)
            {
                bail!("identity {label} override must be 15 decimal digits");
            }
        }
        for (label, value) in [("iccid", &self.iccid), ("iccid2", &self.iccid2)] {
            if let Some(v) = clean(value)
                && !((19..=20).contains(&v.len()) && format::luhn_valid(v))
            {
                bail!("identity {label} override must be 19–20 Luhn-valid digits");
            }
        }
        if let Some(eid) = clean(&self.eid)
            && !is_digits(eid, 32)
        {
            bail!("identity eid override must be 32 decimal digits");
        }
        for (label, value) in [("mac", &self.mac), ("bluetooth_mac", &self.bluetooth_mac)] {
            if let Some(v) = clean(value)
                && !valid_mac(v)
            {
                bail!("identity {label} override must use xx:xx:xx:xx:xx:xx hex format");
            }
        }
        if let Some(drm) = clean(&self.media_drm)
            && (!is_hex(drm, 64) || all_zero_hex(drm))
        {
            bail!("identity media_drm override must be 64 non-zero hexadecimal characters");
        }
        for (label, value) in [
            ("advertising_id", &self.advertising_id),
            ("appset_id", &self.appset_id),
        ] {
            if let Some(v) = clean(value)
                && (!valid_uuid(v) || all_zero_hex(v))
            {
                bail!("identity {label} override must be a non-zero canonical 36-character UUID");
            }
        }
        if let Some(fid) = clean(&self.firebase_id)
            && (fid.len() != 22
                || !fid
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
        {
            bail!("identity firebase_id override must be 22 URL-safe base64 characters");
        }
        if let Some(ua) = clean(&self.webview_user_agent)
            && (ua.len() > 512 || ua.chars().any(char::is_control))
        {
            bail!("identity webview_user_agent override must be at most 512 printable characters");
        }
        for (label, value) in [
            ("vulkan_device_uuid", &self.vulkan_device_uuid),
            ("vulkan_driver_uuid", &self.vulkan_driver_uuid),
            ("vulkan_pipeline_uuid", &self.vulkan_pipeline_uuid),
        ] {
            if let Some(v) = clean(value)
                && (!is_hex(v, 32) || all_zero_hex(v))
            {
                bail!("identity {label} override must be 32 non-zero hexadecimal characters");
            }
        }
        if let Some(gsf) = clean(&self.gsf_id)
            && !valid_gsf_id(gsf)
        {
            bail!("identity gsf_id override must be a positive 64-bit decimal integer");
        }
        if let Some(name) = clean(&self.device_name)
            && (name.len() > 64
                || name.eq_ignore_ascii_case("unknown")
                || name.chars().any(char::is_control))
        {
            bail!(
                "identity device_name override must be 1–64 printable non-placeholder characters"
            );
        }
        Ok(())
    }
}

pub(crate) fn clean(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

fn is_digits(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|b| b.is_ascii_digit())
}

fn is_hex(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn all_zero_hex(value: &str) -> bool {
    value.bytes().all(|b| b == b'0' || b == b'-' || b == b':')
}

fn valid_version(value: &str) -> bool {
    value.len() <= 64
        && value.contains('.')
        && value
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

fn valid_mac(value: &str) -> bool {
    let parts: Vec<_> = value.split(':').collect();
    if parts.len() != 6
        || !parts
            .iter()
            .all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return false;
    }
    let Ok(first) = u8::from_str_radix(parts[0], 16) else {
        return false;
    };
    // Reject multicast/broadcast (LSB = 1) and all-zero sentinel MACs.
    (first & 0x01) == 0 && !all_zero_hex(value)
}

fn valid_gsf_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 19
        && value.bytes().all(|b| b.is_ascii_digit())
        && value.parse::<i64>().is_ok_and(|n| n > 0)
}

fn valid_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && bytes[8] == b'-'
        && bytes[13] == b'-'
        && bytes[18] == b'-'
        && bytes[23] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| matches!(i, 8 | 13 | 18 | 23) || b.is_ascii_hexdigit())
}
