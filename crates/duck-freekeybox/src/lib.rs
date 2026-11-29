//! FreeKeybox client crate: protobuf Connect RPC, OAuth 2.1 device login, and API key downloads.

pub mod connect;
pub mod download;
pub mod error;
mod http;
pub mod oauth;
pub mod proto;
pub mod service;
pub mod store;

#[cfg(test)]
mod tests;

pub const DEFAULT_BASE_URL: &str = "https://keybox.eltavine.com";
pub const FIRST_PARTY_CLIENT_ID: &str = "duck-toolbox";
pub const OAUTH_SCOPE: &str = "offline_access";
pub const API_KEY_PREFIX: &str = "fk_key_";

pub use download::{DownloadedKeybox, KeyboxReservation, ReleaseReservationResult};
pub use error::FreeKeyboxError;
pub use oauth::{DevicePollState, DevicePollView, DeviceStartView};
pub use service::{
    AccountView, ClaimOrderResultView, KeyboxAccessView, PendingDeviceSummary, QuotaBalanceView,
    RedeemResultView, RegistrationView, StatusView, SubscriptionView, assign_profile, claim_order,
    confirm_keybox, device_cancel, device_poll, device_start, download_keybox, logout, redeem_card,
    release_keybox, reserve_keybox, set_api_key, set_base_url, skip_registration, status,
};
pub use store::AuthMode;

pub fn code_of(error: &anyhow::Error) -> &'static str {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<FreeKeyboxError>())
        .map_or("internal_error", FreeKeyboxError::code)
}
