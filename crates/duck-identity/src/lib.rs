//! Deterministic device identity derivation for Device Faker.
//!
//! The public contract is the generated [`IdentityPlan`] message in
//! `proto/identity.proto`. Every identifier is derived from one 32-byte seed
//! with HKDF-SHA256 and a domain-separated label/context pair, so the caller
//! only has to persist the seed: no extra per-identifier state, no random
//! number generator at call time and no ordering dependency between fields.
//!
//! Formats intentionally follow the platform contracts documented by AOSP and
//! Android's identifier guidance, including Luhn check digits for IMEI/ICCID,
//! 14-character MEID hex, 16-character lowercase SSAID material and RFC 4122
//! version 4 UUID strings for advertising/app-set identifiers.

mod derive;
mod format;
mod options;
#[allow(clippy::all)]
mod proto {
    include!(concat!(env!("OUT_DIR"), "/duck.identity.v1.rs"));
}
#[cfg(test)]
mod tests;

pub use derive::{DeviceInfo, Family, derive, derive_with_options, ssaid, suggested_tac};
pub use format::{alnum, digits, hex_lower, hex_upper, luhn_check_digit, luhn_valid, uuid_v4};
pub use options::{DeriveOptions, IdentityOverrides};
pub use proto::IdentityPlan;

/// Version carried by every plan. Additive changes keep this value; a semantic
/// break increments it so older consumers can reject the message explicitly.
pub const CONTRACT: u32 = 1;

impl IdentityPlan {
    /// Serializes the plan into the compact protobuf wire form.
    pub fn to_bytes(&self) -> Vec<u8> {
        use prost::Message;
        self.encode_to_vec()
    }

    /// Parses a plan produced by [`IdentityPlan::to_bytes`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, prost::DecodeError> {
        use prost::Message;
        Self::decode(bytes)
    }

    /// JSON projection consumed by the process-local Java hook layer.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
}
