//! High-level FreeKeybox operations backed by the vendored protobuf services.

use anyhow::Result;
use duck_core::{AppPaths, unix_now};
use prost_types::Timestamp;
use serde::Serialize;

use crate::{
    DEFAULT_BASE_URL,
    connect::call_account_rpc,
    download::{self, DownloadedKeybox, KeyboxReservation, ReleaseReservationResult},
    error::FreeKeyboxError,
    oauth::{self, DevicePollView, DeviceStartView},
    proto::freekeybox::{
        afdian::v1::{ClaimOrderRequest, ClaimOrderResponse},
        client_auth::v1::{GetCurrentSessionRequest, GetCurrentSessionResponse},
        entitlements::v1::{
            GetQuotaRequest, GetQuotaResponse, GetRegistrationStatusRequest,
            GetRegistrationStatusResponse, ListOwnSubscriptionsRequest,
            ListOwnSubscriptionsResponse, OwnSubscription, RedeemCardKeyRequest,
            RedeemCardKeyResponse, RegistrationPolicy, SkipRegistrationRequest,
            SkipRegistrationResponse, SubscriptionStatus,
        },
        inventory::v1::{
            AssignProfileRequest, AssignProfileResponse, GetKeyboxAccessRequest,
            GetKeyboxAccessResponse, KeyboxAccess, ServiceState,
        },
    },
    store::{self, AuthMode, CachedAccount},
};

const SESSION_SERVICE: &str = "freekeybox.client_auth.v1.SessionService";
const REGISTRATION_SERVICE: &str = "freekeybox.entitlements.v1.RegistrationService";
const SUBSCRIPTION_SERVICE: &str = "freekeybox.entitlements.v1.SubscriptionService";
const QUOTA_SERVICE: &str = "freekeybox.entitlements.v1.QuotaService";
const KEYBOX_SERVICE: &str = "freekeybox.inventory.v1.KeyboxService";
const ORDER_CLAIM_SERVICE: &str = "freekeybox.afdian.v1.OrderClaimService";

#[derive(Debug, Clone, Serialize)]
pub struct PendingDeviceSummary {
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: String,
    pub expires_at_unix: u64,
    pub interval_seconds: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountView {
    pub id: String,
    pub name: String,
    pub email: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegistrationView {
    pub policy: &'static str,
    pub pending: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct KeyboxAccessView {
    pub state: &'static str,
    pub entitled: bool,
    pub subscription_start_unix: Option<u64>,
    pub subscription_expire_unix: Option<u64>,
    pub keybox_expire_unix: Option<u64>,
    pub quota_remaining: u32,
    pub uses_quota: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct QuotaBalanceView {
    pub remaining: u32,
    pub granted: u32,
    pub used: u32,
    pub next_expire_unix: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SubscriptionView {
    pub id: String,
    pub plan_name: String,
    pub status: &'static str,
    pub start_unix: Option<u64>,
    pub expire_unix: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusView {
    pub base_url: String,
    pub default_base_url: &'static str,
    pub auth_mode: AuthMode,
    pub api_key_prefix: Option<String>,
    pub account: Option<AccountView>,
    pub pending_device: Option<PendingDeviceSummary>,
    pub registration: Option<RegistrationView>,
    pub access: Option<KeyboxAccessView>,
    pub quota: Option<QuotaBalanceView>,
    pub subscriptions: Vec<SubscriptionView>,
    pub remote_error_code: Option<String>,
    pub remote_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RedeemResultView {
    pub plan_name: String,
    pub uses_granted: u32,
    pub subscription: Option<SubscriptionView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClaimOrderResultView {
    pub order_number: String,
    pub plan_name: String,
    pub uses_granted: u32,
    pub subscription_id: Option<String>,
    pub start_unix: Option<u64>,
    pub expire_unix: Option<u64>,
}

/// Returns local FreeKeybox configuration and, when signed in via OAuth and `!offline`,
/// live account, registration, Keybox access, quota and subscription status via Connect RPC.
pub async fn status(paths: &AppPaths, offline: bool) -> Result<StatusView> {
    let config = store::load_config(paths)?;
    let (secrets, secrets_corrupt) = match store::load_secrets(paths) {
        Ok(loaded) => (loaded, false),
        Err(_) => (store::SecretState::default(), true),
    };
    let pending_device = secrets
        .pending_device
        .as_ref()
        .filter(|flow| !flow.is_expired(unix_now()))
        .map(|flow| PendingDeviceSummary {
            user_code: flow.user_code.clone(),
            verification_uri: flow.verification_uri.clone(),
            verification_uri_complete: flow.verification_uri_complete.clone(),
            expires_at_unix: flow.expires_at_unix,
            interval_seconds: flow.interval_seconds,
        });

    let mut view = StatusView {
        base_url: config.base_url.clone(),
        default_base_url: DEFAULT_BASE_URL,
        auth_mode: config.auth_mode,
        api_key_prefix: config.api_key_prefix.clone(),
        account: config.account.clone().map(|acc| AccountView {
            id: acc.id,
            name: acc.name,
            email: acc.email,
        }),
        pending_device,
        registration: None,
        access: None,
        quota: None,
        subscriptions: Vec::new(),
        remote_error_code: None,
        remote_error: None,
    };

    if secrets_corrupt {
        view.auth_mode = AuthMode::None;
        view.account = None;
        view.api_key_prefix = None;
        view.remote_error_code = Some("freekeybox_unauthenticated".to_owned());
        view.remote_error =
            Some("stored BudapestKeybox credentials could not be read; sign in again".to_owned());
        return Ok(view);
    }

    let missing_oauth = config.auth_mode == AuthMode::Oauth
        && secrets.access_token.is_none()
        && secrets
            .refresh_token
            .as_deref()
            .is_none_or(|t| t.trim().is_empty());
    let missing_api_key = config.auth_mode == AuthMode::ApiKey && secrets.api_key.is_none();
    if missing_oauth || missing_api_key {
        view.auth_mode = AuthMode::None;
        view.account = None;
        view.api_key_prefix = None;
        view.remote_error_code = Some("freekeybox_not_signed_in".to_owned());
        view.remote_error = Some(FreeKeyboxError::NotSignedIn.to_string());
        return Ok(view);
    }

    if offline || config.auth_mode != AuthMode::Oauth {
        return Ok(view);
    }

    match fetch_remote_status(paths).await {
        Ok(remote) => {
            // Re-read config under the credential guard so we never clobber a concurrent token
            // rotation, logout or server URL change that happened while RPCs were in flight.
            if let Ok(_guard) = oauth::lock_credentials_async(paths).await
                && let Ok(mut current) = store::load_config(paths)
                && current.auth_mode == AuthMode::Oauth
                && current.base_url == config.base_url
            {
                if let Some(account) = &remote.account {
                    current.account = Some(CachedAccount {
                        id: account.id.clone(),
                        name: account.name.clone(),
                        email: account.email.clone(),
                    });
                }
                if let Some(exp) = remote.access_expire_unix {
                    current.access_expire_unix =
                        Some(current.access_expire_unix.map_or(exp, |prev| prev.max(exp)));
                }
                let _ = store::save_config(paths, &current);
            }
            view.account = remote.account.or(view.account);
            view.registration = Some(remote.registration);
            view.access = remote.access;
            view.quota = remote.quota;
            view.subscriptions = remote.subscriptions;
        }
        Err(error) => {
            let refreshed_config = store::load_config(paths).unwrap_or(config);
            view.auth_mode = refreshed_config.auth_mode;
            view.account = refreshed_config.account.map(|acc| AccountView {
                id: acc.id,
                name: acc.name,
                email: acc.email,
            });
            view.remote_error_code = Some(crate::code_of(&error).to_owned());
            view.remote_error = Some(format!("{error:#}"));
        }
    }

    Ok(view)
}

struct RemoteStatus {
    account: Option<AccountView>,
    access_expire_unix: Option<u64>,
    registration: RegistrationView,
    access: Option<KeyboxAccessView>,
    quota: Option<QuotaBalanceView>,
    subscriptions: Vec<SubscriptionView>,
}

async fn fetch_remote_status(paths: &AppPaths) -> Result<RemoteStatus> {
    let (session, registration): (GetCurrentSessionResponse, GetRegistrationStatusResponse) = tokio::try_join!(
        call_account_rpc(
            paths,
            SESSION_SERVICE,
            "GetCurrentSession",
            &GetCurrentSessionRequest {},
        ),
        call_account_rpc(
            paths,
            REGISTRATION_SERVICE,
            "GetRegistrationStatus",
            &GetRegistrationStatusRequest {},
        ),
    )?;

    let account = session.account.map(|acc| AccountView {
        id: acc.id,
        name: acc.name,
        email: acc.email,
    });
    let access_expire_unix = session
        .session
        .and_then(|s| timestamp_unix(s.access_expire_time));
    let policy = RegistrationPolicy::try_from(registration.policy).unwrap_or_default();
    let reg_view = RegistrationView {
        policy: registration_policy_name(policy),
        pending: registration.pending,
    };

    if policy == RegistrationPolicy::Required && registration.pending {
        return Ok(RemoteStatus {
            account,
            access_expire_unix,
            registration: reg_view,
            access: None,
            quota: None,
            subscriptions: Vec::new(),
        });
    }

    let fetched: Result<(
        GetKeyboxAccessResponse,
        GetQuotaResponse,
        ListOwnSubscriptionsResponse,
    )> = tokio::try_join!(
        call_account_rpc(
            paths,
            KEYBOX_SERVICE,
            "GetKeyboxAccess",
            &GetKeyboxAccessRequest {},
        ),
        call_account_rpc(paths, QUOTA_SERVICE, "GetQuota", &GetQuotaRequest {}),
        call_account_rpc(
            paths,
            SUBSCRIPTION_SERVICE,
            "ListOwnSubscriptions",
            &ListOwnSubscriptionsRequest {},
        ),
    );

    let (access_resp, quota_resp, subs_resp) = match fetched {
        Ok(tuple) => tuple,
        Err(error) if is_registration_required(&error) => {
            return Ok(RemoteStatus {
                account,
                access_expire_unix,
                registration: RegistrationView {
                    policy: "required",
                    pending: true,
                },
                access: None,
                quota: None,
                subscriptions: Vec::new(),
            });
        }
        Err(error) => return Err(error),
    };

    Ok(RemoteStatus {
        account,
        access_expire_unix,
        registration: reg_view,
        access: access_resp.access.map(keybox_access_view),
        quota: quota_resp.balance.map(|balance| QuotaBalanceView {
            remaining: balance.remaining,
            granted: balance.granted,
            used: balance.used,
            next_expire_unix: timestamp_unix(balance.next_expire_time),
        }),
        subscriptions: subs_resp
            .subscriptions
            .into_iter()
            .map(subscription_view)
            .collect(),
    })
}

fn is_registration_required(error: &anyhow::Error) -> bool {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<FreeKeyboxError>())
        .is_some_and(FreeKeyboxError::is_registration_required)
}

/// Updates the configured FreeKeybox server URL. Changing hosts clears existing credentials.
pub async fn set_base_url(paths: &AppPaths, raw_url: &str) -> Result<StatusView> {
    let normalized = store::normalize_base_url(raw_url)?;
    let changed = {
        let _guard = oauth::lock_credentials_async(paths).await?;
        let mut config = store::load_config(paths).unwrap_or_default();
        let changed = config.base_url != normalized;
        config.base_url = normalized;
        if changed {
            config.auth_mode = AuthMode::None;
            config.api_key_prefix = None;
            config.account = None;
            config.access_expire_unix = None;
            let mut secrets = store::load_secrets(paths).unwrap_or_default();
            secrets.access_token = None;
            secrets.refresh_token = None;
            secrets.token_endpoint = None;
            secrets.revocation_endpoint = None;
            secrets.api_key = None;
            secrets.pending_device = None;
            store::save_secrets(paths, &secrets)?;
        }
        store::save_config(paths, &config)?;
        changed
    };
    status(paths, changed).await
}

/// Saves a personal API key (`fk_key_*`) as the active credential.
pub async fn set_api_key(paths: &AppPaths, raw_key: &str) -> Result<StatusView> {
    let (key, prefix) = store::validate_api_key(raw_key)?;
    {
        let _guard = oauth::lock_credentials_async(paths).await?;
        let mut config = store::load_config(paths).unwrap_or_default();
        let mut secrets = store::load_secrets(paths).unwrap_or_default();
        config.auth_mode = AuthMode::ApiKey;
        config.api_key_prefix = Some(prefix);
        config.account = None;
        config.access_expire_unix = None;
        secrets.access_token = None;
        secrets.refresh_token = None;
        secrets.token_endpoint = None;
        secrets.revocation_endpoint = None;
        secrets.pending_device = None;
        secrets.api_key = Some(key);
        store::save_secrets(paths, &secrets)?;
        store::save_config(paths, &config)?;
    }
    status(paths, true).await
}

pub async fn device_start(paths: &AppPaths) -> Result<DeviceStartView> {
    oauth::device_start(paths).await
}

pub async fn device_poll(paths: &AppPaths) -> Result<DevicePollView> {
    oauth::device_poll(paths).await
}

pub async fn device_cancel(paths: &AppPaths) -> Result<()> {
    oauth::clear_pending_device(paths).await
}

pub async fn logout(paths: &AppPaths) -> Result<StatusView> {
    oauth::logout(paths).await?;
    status(paths, true).await
}

pub async fn skip_registration(paths: &AppPaths) -> Result<StatusView> {
    let _: SkipRegistrationResponse = call_account_rpc(
        paths,
        REGISTRATION_SERVICE,
        "SkipRegistration",
        &SkipRegistrationRequest {},
    )
    .await?;
    status(paths, false).await
}

pub async fn assign_profile(paths: &AppPaths) -> Result<KeyboxAccessView> {
    let response: AssignProfileResponse = call_account_rpc(
        paths,
        KEYBOX_SERVICE,
        "AssignProfile",
        &AssignProfileRequest {},
    )
    .await?;
    response.access.map(keybox_access_view).ok_or_else(|| {
        FreeKeyboxError::KeyboxUnavailable("empty AssignProfile response".into()).into()
    })
}

pub async fn redeem_card(paths: &AppPaths, code: &str) -> Result<RedeemResultView> {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return Err(FreeKeyboxError::InvalidInput("card key must not be empty".into()).into());
    }
    if trimmed.chars().count() > 512 {
        return Err(FreeKeyboxError::InvalidInput("card key exceeds 512 characters".into()).into());
    }
    let response: RedeemCardKeyResponse = call_account_rpc(
        paths,
        SUBSCRIPTION_SERVICE,
        "RedeemCardKey",
        &RedeemCardKeyRequest {
            code: trimmed.to_owned(),
        },
    )
    .await?;
    Ok(RedeemResultView {
        plan_name: response.plan_name,
        uses_granted: response.uses_granted,
        subscription: response.subscription.map(subscription_view),
    })
}

pub async fn claim_order(paths: &AppPaths, order_number: &str) -> Result<ClaimOrderResultView> {
    let trimmed = order_number.trim();
    if trimmed.is_empty() {
        return Err(FreeKeyboxError::InvalidInput("order number must not be empty".into()).into());
    }
    if trimmed.chars().count() > 64 {
        return Err(
            FreeKeyboxError::InvalidInput("order number exceeds 64 characters".into()).into(),
        );
    }
    let response: ClaimOrderResponse = call_account_rpc(
        paths,
        ORDER_CLAIM_SERVICE,
        "ClaimOrder",
        &ClaimOrderRequest {
            order_number: trimmed.to_owned(),
        },
    )
    .await?;
    Ok(ClaimOrderResultView {
        order_number: response.order_number,
        plan_name: response.plan_name,
        uses_granted: response.uses_granted,
        subscription_id: (!response.subscription_id.is_empty()).then_some(response.subscription_id),
        start_unix: timestamp_unix(response.start_time),
        expire_unix: timestamp_unix(response.expire_time),
    })
}

pub async fn download_keybox(paths: &AppPaths) -> Result<DownloadedKeybox> {
    download::download_keybox(paths).await
}

pub async fn reserve_keybox(paths: &AppPaths) -> Result<KeyboxReservation> {
    download::reserve_keybox(paths).await
}

pub async fn confirm_keybox(paths: &AppPaths, reservation_id: &str) -> Result<DownloadedKeybox> {
    download::confirm_keybox(paths, reservation_id).await
}

pub async fn release_keybox(
    paths: &AppPaths,
    reservation_id: &str,
) -> Result<ReleaseReservationResult> {
    download::release_keybox(paths, reservation_id).await
}

fn keybox_access_view(access: KeyboxAccess) -> KeyboxAccessView {
    let state = ServiceState::try_from(access.state).unwrap_or_default();
    KeyboxAccessView {
        state: service_state_name(state),
        entitled: access.entitled,
        subscription_start_unix: timestamp_unix(access.subscription_start_time),
        subscription_expire_unix: timestamp_unix(access.subscription_expire_time),
        keybox_expire_unix: timestamp_unix(access.keybox_expire_time),
        quota_remaining: access.quota_remaining,
        uses_quota: access.uses_quota,
    }
}

fn subscription_view(sub: OwnSubscription) -> SubscriptionView {
    let status = SubscriptionStatus::try_from(sub.status).unwrap_or_default();
    SubscriptionView {
        id: sub.id,
        plan_name: sub.plan_name,
        status: subscription_status_name(status),
        start_unix: timestamp_unix(sub.start_time),
        expire_unix: timestamp_unix(sub.expire_time),
    }
}

fn service_state_name(state: ServiceState) -> &'static str {
    match state {
        ServiceState::Inactive => "inactive",
        ServiceState::Ready => "ready",
        ServiceState::Unavailable => "unavailable",
        ServiceState::Unspecified => "unspecified",
    }
}

fn registration_policy_name(policy: RegistrationPolicy) -> &'static str {
    match policy {
        RegistrationPolicy::Off => "off",
        RegistrationPolicy::Optional => "optional",
        RegistrationPolicy::Required => "required",
        RegistrationPolicy::Unspecified => "unspecified",
    }
}

fn subscription_status_name(status: SubscriptionStatus) -> &'static str {
    match status {
        SubscriptionStatus::Scheduled => "scheduled",
        SubscriptionStatus::Active => "active",
        SubscriptionStatus::Paused => "paused",
        SubscriptionStatus::Expired => "expired",
        SubscriptionStatus::Revoked => "revoked",
        SubscriptionStatus::Unspecified => "unspecified",
    }
}

fn timestamp_unix(ts: Option<Timestamp>) -> Option<u64> {
    ts.and_then(|value| u64::try_from(value.seconds).ok())
}
