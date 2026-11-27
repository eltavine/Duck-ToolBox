//! OAuth 2.1 RFC 8414 discovery, rotating refresh tokens, RFC 7009 token revocation,
//! and RFC 8628 device authorization (`device` submodule).

mod device;

pub use device::{
    DevicePollState, DevicePollView, DeviceStartView, clear_pending_device, device_poll,
    device_start,
};

use anyhow::Result;
use duck_core::{AppPaths, unix_now};
use reqwest::Url;
use serde::Deserialize;
use tokio::sync::{Mutex, MutexGuard};

use crate::{
    FIRST_PARTY_CLIENT_ID,
    error::FreeKeyboxError,
    http::{self, form_post},
    store::{self, AuthMode, is_same_origin},
};

/// Serializes concurrent credential mutations within the same process before taking the
/// cross-process file lock, preventing `tokio::try_join!` RPCs from deadlocking on `flock`.
static REFRESH_GATE: Mutex<()> = Mutex::const_new(());

/// Combined in-process async gate and cross-process OS file lock for credential state.
pub(crate) struct CredentialGuard {
    _file: store::CredentialLock,
    _gate: MutexGuard<'static, ()>,
}

/// Acquires the in-process gate and cross-process credential lock without blocking Tokio workers.
pub(crate) async fn lock_credentials_async(paths: &AppPaths) -> Result<CredentialGuard> {
    let gate = REFRESH_GATE.lock().await;
    let lock_paths = paths.clone();
    let file = tokio::task::spawn_blocking(move || store::lock_credentials(&lock_paths))
        .await
        .map_err(|error| FreeKeyboxError::Network(format!("lock task failed: {error}")))??;
    Ok(CredentialGuard {
        _file: file,
        _gate: gate,
    })
}

pub(super) const MAX_TOKEN_TTL_SECONDS: u64 = 315_360_000; // 10 years, keeps JSON timestamps safe in JS
pub(super) const DEVICE_CODE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
const DISCOVERY_PATH: &str = "/.well-known/oauth-authorization-server/auth";
const DEFAULT_DEVICE_PATH: &str = "/auth/device/code";
const DEFAULT_TOKEN_PATH: &str = "/auth/oauth2/token";
const DEFAULT_REVOKE_PATH: &str = "/auth/oauth2/revoke";
/// Proactively rotate access tokens when fewer than 60 seconds remain.
const REFRESH_LEAD_SECONDS: u64 = 60;

#[derive(Debug, Clone)]
pub struct OAuthEndpoints {
    /// `None` when the server explicitly advertises that device flow is disabled.
    pub device_authorization_endpoint: Option<String>,
    pub token_endpoint: String,
    pub revocation_endpoint: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ServerMetadata {
    device_authorization_endpoint: Option<String>,
    token_endpoint: Option<String>,
    revocation_endpoint: Option<String>,
    #[serde(default)]
    grant_types_supported: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_in: u64,
}

#[derive(Debug, Deserialize)]
pub(super) struct OAuthErrorResponse {
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub error_description: Option<String>,
}

/// Discovers OAuth endpoints from RFC 8414 metadata, validating same-origin safety.
pub async fn discover_endpoints(base_url: &str) -> Result<OAuthEndpoints> {
    let base = Url::parse(base_url)
        .map_err(|error| FreeKeyboxError::InvalidEndpoint(format!("{base_url}: {error}")))?;
    let fallback = OAuthEndpoints {
        device_authorization_endpoint: Some(join_path(base_url, DEFAULT_DEVICE_PATH)),
        token_endpoint: join_path(base_url, DEFAULT_TOKEN_PATH),
        revocation_endpoint: Some(join_path(base_url, DEFAULT_REVOKE_PATH)),
    };

    let discovery_url = join_path(base_url, DISCOVERY_PATH);
    let response = http::client()?
        .get(&discovery_url)
        .header(http::REQUEST_ID_HEADER, http::new_request_id())
        .send()
        .await
        .map_err(|error| FreeKeyboxError::Network(format!("{discovery_url}: {error}")))?;

    if !response.status().is_success() {
        return Ok(fallback);
    }
    let Ok(body) =
        http::read_body_limited(response, http::MAX_DISCOVERY_BYTES, &discovery_url).await
    else {
        return Ok(fallback);
    };
    let Ok(meta) = serde_json::from_slice::<ServerMetadata>(&body) else {
        return Ok(fallback);
    };

    let grant_allows_device = meta
        .grant_types_supported
        .as_ref()
        .is_none_or(|grants| grants.iter().any(|grant| grant == DEVICE_CODE_GRANT));
    // If RFC 8414 metadata answered 200 OK without a device endpoint (or without the device grant),
    // respect the administrator's policy rather than guessing the fallback path.
    let device = if grant_allows_device {
        meta.device_authorization_endpoint
            .filter(|url| is_same_origin(&base, url))
    } else {
        None
    };
    let token = meta
        .token_endpoint
        .filter(|url| is_same_origin(&base, url))
        .unwrap_or(fallback.token_endpoint);
    let revoke = meta
        .revocation_endpoint
        .filter(|url| is_same_origin(&base, url))
        .or(fallback.revocation_endpoint);

    Ok(OAuthEndpoints {
        device_authorization_endpoint: device,
        token_endpoint: token,
        revocation_endpoint: revoke,
    })
}

/// Returns a usable OAuth access token, proactively rotating if close to expiry.
pub async fn current_access_token(paths: &AppPaths) -> Result<String> {
    let (token, near_expiry, has_refresh) = {
        let config = store::load_config(paths)?;
        let secrets = store::load_secrets(paths)?;
        let has_refresh = secrets
            .refresh_token
            .as_deref()
            .is_some_and(|t| !t.trim().is_empty());
        let token = secrets
            .access_token
            .clone()
            .filter(|t| !t.trim().is_empty());
        let now = unix_now();
        let near_expiry = config
            .access_expire_unix
            .is_some_and(|exp| exp <= now.saturating_add(REFRESH_LEAD_SECONDS));
        (token, near_expiry, has_refresh)
    };

    match token {
        Some(token) if !near_expiry || !has_refresh => Ok(token),
        Some(token) => refresh_after_unauthorized(paths, &token).await,
        None if has_refresh => refresh_after_unauthorized(paths, "").await,
        None => Err(FreeKeyboxError::NotSignedIn.into()),
    }
}

/// Refreshes the OAuth grant under an async in-process gate plus a cross-process file lock
/// so rotating refresh tokens are never replayed.
pub async fn refresh_after_unauthorized(
    paths: &AppPaths,
    failed_access_token: &str,
) -> Result<String> {
    let _guard = lock_credentials_async(paths).await?;
    let mut config = store::load_config(paths)?;
    if config.auth_mode != AuthMode::Oauth {
        return Err(FreeKeyboxError::NotSignedIn.into());
    }
    let mut secrets = store::load_secrets(paths)?;

    // Another concurrent invocation may have already rotated the token while we waited.
    if let Some(current) = secrets.access_token.as_deref()
        && current != failed_access_token
    {
        return Ok(current.to_owned());
    }

    let Some(refresh_token) = secrets
        .refresh_token
        .clone()
        .filter(|token| !token.trim().is_empty())
    else {
        clear_oauth_state(&mut config, &mut secrets);
        store::save_secrets(paths, &secrets)?;
        store::save_config(paths, &config)?;
        return Err(FreeKeyboxError::TokenExpired.into());
    };

    let token_endpoint = match secrets.token_endpoint.clone() {
        Some(url) => url,
        None => discover_endpoints(&config.base_url).await?.token_endpoint,
    };

    let (status, retry_after, body) = form_post(
        &token_endpoint,
        &[
            ("client_id", FIRST_PARTY_CLIENT_ID),
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh_token),
        ],
    )
    .await?;

    if !(200..300).contains(&status) {
        let oauth_err = serde_json::from_slice::<OAuthErrorResponse>(&body).ok();
        if matches!(
            oauth_err.as_ref().map(|e| e.error.as_str()),
            Some("invalid_grant" | "invalid_token" | "unauthorized_client")
        ) {
            clear_oauth_state(&mut config, &mut secrets);
            store::save_secrets(paths, &secrets)?;
            store::save_config(paths, &config)?;
            return Err(FreeKeyboxError::TokenExpired.into());
        }
        return Err(parse_oauth_error(status, &body, retry_after).into());
    }

    let rotated: TokenResponse = serde_json::from_slice(&body).map_err(|error| {
        FreeKeyboxError::Network(format!("decode refreshed OAuth tokens: {error}"))
    })?;
    if rotated.access_token.is_empty()
        || !rotated.access_token.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(FreeKeyboxError::Network(
            "refreshed OAuth token response contains an invalid access_token".into(),
        )
        .into());
    }
    let now = unix_now();
    let new_access = rotated.access_token.clone();

    secrets.access_token = Some(rotated.access_token);
    if let Some(next_refresh) = rotated
        .refresh_token
        .filter(|token| !token.trim().is_empty())
    {
        secrets.refresh_token = Some(next_refresh);
    }
    secrets.token_endpoint = Some(token_endpoint);
    config.access_expire_unix = (rotated.expires_in > 0)
        .then(|| now.saturating_add(rotated.expires_in.min(MAX_TOKEN_TTL_SECONDS)));

    // Persist the rotated refresh token immediately before releasing the lock.
    store::save_secrets(paths, &secrets)?;
    store::save_config(paths, &config)?;

    Ok(new_access)
}

/// Best-effort RFC 7009 revocation for stored OAuth tokens, then wipes local credentials.
pub async fn logout(paths: &AppPaths) -> Result<()> {
    let _in_process = REFRESH_GATE.lock().await;
    let (revoke_url, tokens_to_revoke) = {
        let config = store::load_config(paths).unwrap_or_default();
        let secrets = store::load_secrets(paths).unwrap_or_default();
        let mut tokens = Vec::new();
        if let Some(refresh) = secrets.refresh_token.clone() {
            tokens.push(("refresh_token", refresh));
        }
        if let Some(access) = secrets.access_token.clone() {
            tokens.push(("access_token", access));
        }
        let revoke_url = secrets
            .revocation_endpoint
            .clone()
            .unwrap_or_else(|| join_path(&config.base_url, DEFAULT_REVOKE_PATH));
        (revoke_url, tokens)
    };

    for (hint, token) in tokens_to_revoke {
        let _ = form_post(
            &revoke_url,
            &[
                ("client_id", FIRST_PARTY_CLIENT_ID),
                ("token", &token),
                ("token_type_hint", hint),
            ],
        )
        .await;
    }

    let lock_paths = paths.clone();
    let _file_lock = tokio::task::spawn_blocking(move || store::lock_credentials(&lock_paths))
        .await
        .map_err(|error| FreeKeyboxError::Network(format!("lock task failed: {error}")))??;
    let mut config = store::load_config(paths).unwrap_or_default();
    let mut secrets = store::load_secrets(paths).unwrap_or_default();
    clear_oauth_state(&mut config, &mut secrets);
    config.auth_mode = AuthMode::None;
    config.api_key_prefix = None;
    secrets.api_key = None;
    secrets.pending_device = None;
    store::save_secrets(paths, &secrets)?;
    store::save_config(paths, &config)?;
    Ok(())
}

fn clear_oauth_state(config: &mut store::ConfigState, secrets: &mut store::SecretState) {
    if config.auth_mode == AuthMode::Oauth {
        config.auth_mode = AuthMode::None;
    }
    config.account = None;
    config.access_expire_unix = None;
    secrets.access_token = None;
    secrets.refresh_token = None;
    secrets.token_endpoint = None;
    secrets.revocation_endpoint = None;
}

pub(super) fn parse_oauth_error(
    status: u16,
    body: &[u8],
    retry_after: Option<u64>,
) -> FreeKeyboxError {
    if let Ok(err) = serde_json::from_slice::<OAuthErrorResponse>(body)
        && !err.error.is_empty()
    {
        let message = err.error_description.unwrap_or_else(|| err.error.clone());
        return FreeKeyboxError::Remote {
            code: err.error,
            message,
            retry_after_seconds: retry_after,
        };
    }
    FreeKeyboxError::Remote {
        code: format!("http_{status}"),
        message: String::from_utf8_lossy(body)
            .trim()
            .chars()
            .take(240)
            .collect(),
        retry_after_seconds: retry_after,
    }
}

fn join_path(base_url: &str, path: &str) -> String {
    format!("{}{}", base_url.trim_end_matches('/'), path)
}
