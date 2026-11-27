//! RFC 8628 OAuth 2.1 Device Authorization Grant start, polling and cancellation.

use anyhow::Result;
use duck_core::{AppPaths, unix_now};
use reqwest::Url;
use serde::{Deserialize, Serialize};

use super::{
    DEVICE_CODE_GRANT, MAX_TOKEN_TTL_SECONDS, OAuthErrorResponse, TokenResponse,
    discover_endpoints, lock_credentials_async, parse_oauth_error,
};
use crate::{
    FIRST_PARTY_CLIENT_ID, OAUTH_SCOPE,
    error::FreeKeyboxError,
    http::form_post,
    store::{self, AuthMode, PendingDeviceFlow, is_same_origin},
};

#[derive(Debug, Deserialize)]
struct DeviceAuthorizationResponse {
    device_code: String,
    user_code: String,
    verification_uri: String,
    verification_uri_complete: Option<String>,
    expires_in: u64,
    #[serde(default = "default_interval")]
    interval: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceStartView {
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: String,
    pub expires_at_unix: u64,
    pub interval_seconds: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DevicePollState {
    Pending,
    SlowDown,
    Authorized,
    Denied,
    Expired,
}

#[derive(Debug, Clone, Serialize)]
pub struct DevicePollView {
    pub state: DevicePollState,
    pub interval_seconds: Option<u64>,
    pub expires_at_unix: Option<u64>,
}

/// Starts RFC 8628 device authorization and persists `device_code` in mode-0600 secrets.
pub async fn device_start(paths: &AppPaths) -> Result<DeviceStartView> {
    let config = store::load_config(paths)?;
    let base = Url::parse(&config.base_url).map_err(|error| {
        FreeKeyboxError::InvalidEndpoint(format!("{}: {error}", config.base_url))
    })?;
    let endpoints = discover_endpoints(&config.base_url).await?;
    let Some(device_endpoint) = endpoints.device_authorization_endpoint else {
        return Err(FreeKeyboxError::DeviceFlowDisabled.into());
    };

    let (status, retry_after, body) = form_post(
        &device_endpoint,
        &[("client_id", FIRST_PARTY_CLIENT_ID), ("scope", OAUTH_SCOPE)],
    )
    .await?;
    if status == 404 {
        return Err(FreeKeyboxError::DeviceFlowDisabled.into());
    }
    if !(200..300).contains(&status) {
        return Err(parse_oauth_error(status, &body, retry_after).into());
    }
    let started: DeviceAuthorizationResponse = serde_json::from_slice(&body).map_err(|error| {
        FreeKeyboxError::Network(format!("decode device authorization response: {error}"))
    })?;
    if started.device_code.trim().is_empty() || started.user_code.trim().is_empty() {
        return Err(FreeKeyboxError::Network(
            "device authorization response missing device_code or user_code".into(),
        )
        .into());
    }

    if !is_same_origin(&base, &started.verification_uri) {
        return Err(FreeKeyboxError::InvalidEndpoint(
            "server returned a cross-origin or non-HTTP verification_uri".into(),
        )
        .into());
    }
    let verification_uri_complete = match started.verification_uri_complete {
        Some(uri) if is_same_origin(&base, &uri) => uri,
        Some(_) => {
            return Err(FreeKeyboxError::InvalidEndpoint(
                "server returned a cross-origin or non-HTTP verification_uri_complete".into(),
            )
            .into());
        }
        None => {
            let mut uri = Url::parse(&started.verification_uri).map_err(|error| {
                FreeKeyboxError::InvalidEndpoint(format!("invalid verification_uri: {error}"))
            })?;
            uri.query_pairs_mut()
                .append_pair("user_code", &started.user_code);
            uri.into()
        }
    };

    let now = unix_now();
    let expires_at_unix = now.saturating_add(started.expires_in.clamp(30, 86_400));
    let interval_seconds = started.interval.clamp(1, 60);

    let pending = PendingDeviceFlow {
        device_code: started.device_code,
        user_code: started.user_code.clone(),
        verification_uri: started.verification_uri.clone(),
        verification_uri_complete: verification_uri_complete.clone(),
        expires_at_unix,
        interval_seconds,
        token_endpoint: endpoints.token_endpoint,
        revocation_endpoint: endpoints.revocation_endpoint,
    };

    let _guard = lock_credentials_async(paths).await?;
    let latest_config = store::load_config(paths)?;
    if latest_config.base_url != config.base_url {
        return Err(FreeKeyboxError::InvalidEndpoint(
            "server URL changed while starting device sign-in".into(),
        )
        .into());
    }
    let mut secrets = store::load_secrets(paths)?;
    secrets.pending_device = Some(pending);
    store::save_secrets(paths, &secrets)?;

    Ok(DeviceStartView {
        user_code: started.user_code,
        verification_uri: started.verification_uri,
        verification_uri_complete,
        expires_at_unix,
        interval_seconds,
    })
}

/// Polls the token endpoint once for the pending device authorization flow.
pub async fn device_poll(paths: &AppPaths) -> Result<DevicePollView> {
    let pending = {
        let _guard = lock_credentials_async(paths).await?;
        let secrets = store::load_secrets(paths)?;
        match secrets.pending_device.as_ref() {
            Some(flow) if !flow.is_expired(unix_now()) => flow.clone(),
            Some(_) => {
                let mut cleared = secrets;
                cleared.pending_device = None;
                store::save_secrets(paths, &cleared)?;
                return Ok(DevicePollView {
                    state: DevicePollState::Expired,
                    interval_seconds: None,
                    expires_at_unix: None,
                });
            }
            None => return Err(FreeKeyboxError::NoPendingDevice.into()),
        }
    };

    let (status, retry_after, body) = form_post(
        &pending.token_endpoint,
        &[
            ("client_id", FIRST_PARTY_CLIENT_ID),
            ("grant_type", DEVICE_CODE_GRANT),
            ("device_code", &pending.device_code),
        ],
    )
    .await?;

    if (200..300).contains(&status) {
        let tokens: TokenResponse = serde_json::from_slice(&body).map_err(|error| {
            FreeKeyboxError::Network(format!("decode OAuth token response: {error}"))
        })?;
        if tokens.access_token.is_empty()
            || !tokens.access_token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(FreeKeyboxError::Network(
                "OAuth token response contains an invalid access_token".into(),
            )
            .into());
        }
        let now = unix_now();
        let access_expire_unix = (tokens.expires_in > 0)
            .then(|| now.saturating_add(tokens.expires_in.min(MAX_TOKEN_TTL_SECONDS)));

        let committed = {
            let _guard = lock_credentials_async(paths).await?;
            let mut config = store::load_config(paths)?;
            let mut secrets = store::load_secrets(paths)?;
            // Guard against a concurrent cancel, API-key switch or server URL change while polling.
            let still_matches = secrets
                .pending_device
                .as_ref()
                .is_some_and(|current| current.device_code == pending.device_code);
            if !still_matches {
                false
            } else {
                config.auth_mode = AuthMode::Oauth;
                config.api_key_prefix = None;
                config.account = None;
                config.access_expire_unix = access_expire_unix;
                secrets.access_token = Some(tokens.access_token.clone());
                secrets.refresh_token = tokens.refresh_token.clone();
                secrets.token_endpoint = Some(pending.token_endpoint.clone());
                secrets.revocation_endpoint = pending.revocation_endpoint.clone();
                secrets.api_key = None;
                secrets.pending_device = None;
                store::save_secrets(paths, &secrets)?;
                store::save_config(paths, &config)?;
                true
            }
        };

        if !committed {
            if let Some(revoke_url) = pending.revocation_endpoint.as_deref() {
                if let Some(refresh) = tokens.refresh_token.as_deref() {
                    let _ = form_post(
                        revoke_url,
                        &[
                            ("client_id", FIRST_PARTY_CLIENT_ID),
                            ("token", refresh),
                            ("token_type_hint", "refresh_token"),
                        ],
                    )
                    .await;
                }
                let _ = form_post(
                    revoke_url,
                    &[
                        ("client_id", FIRST_PARTY_CLIENT_ID),
                        ("token", &tokens.access_token),
                        ("token_type_hint", "access_token"),
                    ],
                )
                .await;
            }
            return Err(FreeKeyboxError::NoPendingDevice.into());
        }

        return Ok(DevicePollView {
            state: DevicePollState::Authorized,
            interval_seconds: None,
            expires_at_unix: None,
        });
    }

    if status == 429 {
        let next_interval = retry_after
            .unwrap_or_else(|| pending.interval_seconds.saturating_add(5))
            .clamp(pending.interval_seconds.max(1), 60);
        update_pending_interval(paths, &pending.device_code, next_interval).await?;
        return Ok(DevicePollView {
            state: DevicePollState::SlowDown,
            interval_seconds: Some(next_interval),
            expires_at_unix: Some(pending.expires_at_unix),
        });
    }

    let oauth_err = serde_json::from_slice::<OAuthErrorResponse>(&body).ok();
    match oauth_err.as_ref().map(|e| e.error.as_str()) {
        Some("authorization_pending") => Ok(DevicePollView {
            state: DevicePollState::Pending,
            interval_seconds: Some(pending.interval_seconds),
            expires_at_unix: Some(pending.expires_at_unix),
        }),
        Some("slow_down") => {
            let stepped = pending.interval_seconds.saturating_add(5);
            let next_interval = retry_after.unwrap_or(stepped).max(stepped).min(60);
            update_pending_interval(paths, &pending.device_code, next_interval).await?;
            Ok(DevicePollView {
                state: DevicePollState::SlowDown,
                interval_seconds: Some(next_interval),
                expires_at_unix: Some(pending.expires_at_unix),
            })
        }
        Some("access_denied") => {
            clear_pending_device_matching(paths, &pending.device_code).await?;
            Ok(DevicePollView {
                state: DevicePollState::Denied,
                interval_seconds: None,
                expires_at_unix: None,
            })
        }
        Some("expired_token" | "invalid_grant") => {
            clear_pending_device_matching(paths, &pending.device_code).await?;
            Ok(DevicePollView {
                state: DevicePollState::Expired,
                interval_seconds: None,
                expires_at_unix: None,
            })
        }
        _ => Err(parse_oauth_error(status, &body, retry_after).into()),
    }
}

pub async fn clear_pending_device(paths: &AppPaths) -> Result<()> {
    let _guard = lock_credentials_async(paths).await?;
    let mut secrets = store::load_secrets(paths).unwrap_or_default();
    secrets.pending_device = None;
    store::save_secrets(paths, &secrets)
}

async fn update_pending_interval(
    paths: &AppPaths,
    expected_device_code: &str,
    next_interval: u64,
) -> Result<()> {
    let _guard = lock_credentials_async(paths).await?;
    let mut secrets = store::load_secrets(paths)?;
    if let Some(current) = secrets.pending_device.as_mut()
        && current.device_code == expected_device_code
    {
        current.interval_seconds = next_interval;
        store::save_secrets(paths, &secrets)?;
    }
    Ok(())
}

async fn clear_pending_device_matching(paths: &AppPaths, expected_device_code: &str) -> Result<()> {
    let _guard = lock_credentials_async(paths).await?;
    let mut secrets = store::load_secrets(paths)?;
    if secrets
        .pending_device
        .as_ref()
        .is_some_and(|current| current.device_code == expected_device_code)
    {
        secrets.pending_device = None;
        store::save_secrets(paths, &secrets)?;
    }
    Ok(())
}

fn default_interval() -> u64 {
    5
}
