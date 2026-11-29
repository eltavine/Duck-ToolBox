//! Authenticated Keybox download (`POST /api/v1/paid/keybox`) and two-phase per-use
//! reservation (`reserve` / `confirm` / `release`) with RFC 9530 `Repr-Digest` check.

use std::future::Future;

use anyhow::Result;
use base64ct::{Base64, Base64Unpadded, Encoding};
use duck_core::AppPaths;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    error::{FreeKeyboxError, from_problem_details},
    http, oauth,
    store::{self, AuthMode},
};

const PAID_KEYBOX_PATH: &str = "/api/v1/paid/keybox";
const PAID_KEYBOX_RESERVE_PATH: &str = "/api/v1/paid/keybox/reserve";
const PAID_KEYBOX_CONFIRM_PATH: &str = "/api/v1/paid/keybox/confirm";
const PAID_KEYBOX_RELEASE_PATH: &str = "/api/v1/paid/keybox/release";
const MAX_KEYBOX_BYTES: usize = 1024 * 1024;
const MAX_JSON_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct DownloadedKeybox {
    pub xml: String,
    pub cached: bool,
    pub quota_remaining: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyboxReservation {
    pub reservation_id: String,
    pub expires_at_unix: u64,
    pub keybox_expires_at_unix: u64,
    pub quota_remaining: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseReservationResult {
    pub released: bool,
    pub quota_remaining: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReserveResponseWire {
    reservation_id: String,
    expires_at: u64,
    keybox_expires_at: u64,
    quota_remaining: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReleaseResponseWire {
    released: bool,
    quota_remaining: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ReservationIdBody<'a> {
    reservation_id: &'a str,
}

async fn with_bearer<T, F, Fut>(paths: &AppPaths, path: &str, call: F) -> Result<T>
where
    F: Fn(String, String) -> Fut,
    Fut: Future<Output = Result<T>>,
{
    let config = store::load_config(paths)?;
    let url = format!("{}{path}", config.base_url.trim_end_matches('/'));

    match config.auth_mode {
        AuthMode::None => Err(FreeKeyboxError::NotSignedIn.into()),
        AuthMode::ApiKey => {
            let secrets = store::load_secrets(paths)?;
            let api_key = secrets
                .api_key
                .clone()
                .ok_or(FreeKeyboxError::NotSignedIn)?;
            call(url, api_key).await
        }
        AuthMode::Oauth => {
            let token = oauth::current_access_token(paths).await?;
            match call(url.clone(), token.clone()).await {
                Ok(value) => Ok(value),
                Err(error) if is_unauthenticated(&error) => {
                    let refreshed = oauth::refresh_after_unauthorized(paths, &token).await?;
                    call(url, refreshed).await
                }
                Err(error) => Err(error),
            }
        }
    }
}

/// Downloads the account's Keybox using either an OAuth access token or a personal API key.
pub async fn download_keybox(paths: &AppPaths) -> Result<DownloadedKeybox> {
    with_bearer(paths, PAID_KEYBOX_PATH, |url, bearer| async move {
        request_xml_once(&url, &bearer, None).await
    })
    .await
}

/// Phase 1: reserves one fresh Keybox and holds one quota use without disclosing XML yet.
pub async fn reserve_keybox(paths: &AppPaths) -> Result<KeyboxReservation> {
    with_bearer(paths, PAID_KEYBOX_RESERVE_PATH, |url, bearer| async move {
        let body = request_json_once(&url, &bearer, None).await?;
        let wire: ReserveResponseWire = serde_json::from_slice(&body).map_err(|error| {
            FreeKeyboxError::Network(format!("invalid reserve response from {url}: {error}"))
        })?;
        if wire.reservation_id.trim().is_empty() {
            return Err(FreeKeyboxError::Network(format!(
                "missing reservationId in response from {url}"
            ))
            .into());
        }
        Ok(KeyboxReservation {
            reservation_id: wire.reservation_id,
            expires_at_unix: wire.expires_at / 1000,
            keybox_expires_at_unix: wire.keybox_expires_at / 1000,
            quota_remaining: wire.quota_remaining,
        })
    })
    .await
}

/// Phase 2: confirms a pending reservation, spending one use and returning the Keybox XML.
pub async fn confirm_keybox(paths: &AppPaths, reservation_id: &str) -> Result<DownloadedKeybox> {
    let trimmed = reservation_id.trim();
    if trimmed.is_empty() {
        return Err(FreeKeyboxError::InvalidInput("reservation_id is required".into()).into());
    }
    let payload = serde_json::to_vec(&ReservationIdBody {
        reservation_id: trimmed,
    })?;
    with_bearer(paths, PAID_KEYBOX_CONFIRM_PATH, move |url, bearer| {
        let payload = payload.clone();
        async move { request_xml_once(&url, &bearer, Some(payload)).await }
    })
    .await
}

/// Cancels a pending reservation and returns both the Keybox and its held quota use.
pub async fn release_keybox(
    paths: &AppPaths,
    reservation_id: &str,
) -> Result<ReleaseReservationResult> {
    let trimmed = reservation_id.trim();
    if trimmed.is_empty() {
        return Err(FreeKeyboxError::InvalidInput("reservation_id is required".into()).into());
    }
    let payload = serde_json::to_vec(&ReservationIdBody {
        reservation_id: trimmed,
    })?;
    with_bearer(paths, PAID_KEYBOX_RELEASE_PATH, move |url, bearer| {
        let payload = payload.clone();
        async move {
            let body = request_json_once(&url, &bearer, Some(payload)).await?;
            let wire: ReleaseResponseWire = serde_json::from_slice(&body).map_err(|error| {
                FreeKeyboxError::Network(format!("invalid release response from {url}: {error}"))
            })?;
            Ok(ReleaseReservationResult {
                released: wire.released,
                quota_remaining: wire.quota_remaining,
            })
        }
    })
    .await
}

async fn request_json_once(url: &str, bearer: &str, json_body: Option<Vec<u8>>) -> Result<Vec<u8>> {
    let mut request = http::client()?
        .post(url)
        .header(AUTHORIZATION, format!("Bearer {bearer}"))
        .header(http::REQUEST_ID_HEADER, http::new_request_id());
    if let Some(bytes) = json_body {
        request = request.header(CONTENT_TYPE, "application/json").body(bytes);
    }
    let response = request
        .send()
        .await
        .map_err(|error| FreeKeyboxError::Network(format!("{url}: {error}")))?;
    let status = response.status();
    let retry_after = http::retry_after_seconds(response.headers());
    let body = http::read_body_limited(response, MAX_JSON_BYTES, url).await?;
    if !status.is_success() {
        return Err(from_problem_details(status.as_u16(), &body, retry_after).into());
    }
    Ok(body)
}

async fn request_xml_once(
    url: &str,
    bearer: &str,
    json_body: Option<Vec<u8>>,
) -> Result<DownloadedKeybox> {
    let mut request = http::client()?
        .post(url)
        .header(AUTHORIZATION, format!("Bearer {bearer}"))
        .header(http::REQUEST_ID_HEADER, http::new_request_id());
    if let Some(bytes) = json_body {
        request = request.header(CONTENT_TYPE, "application/json").body(bytes);
    }
    let response = request
        .send()
        .await
        .map_err(|error| FreeKeyboxError::Network(format!("{url}: {error}")))?;

    let status = response.status();
    let retry_after = http::retry_after_seconds(response.headers());
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        });
    let cached = response
        .headers()
        .get("x-keybox-cached")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("true"));
    let quota_remaining = response
        .headers()
        .get("x-quota-remaining")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u32>().ok());
    let repr_digest = collect_repr_digest_header(response.headers())?;
    let body = http::read_body_limited(response, MAX_KEYBOX_BYTES, url).await?;

    if !status.is_success() {
        return Err(from_problem_details(status.as_u16(), &body, retry_after).into());
    }

    if body.is_empty()
        || matches!(
            content_type.as_deref(),
            Some("text/html" | "application/xhtml+xml" | "application/json")
        )
    {
        return Err(FreeKeyboxError::Network(format!(
            "unexpected {} response from Keybox download endpoint",
            if body.is_empty() {
                "empty"
            } else {
                content_type.as_deref().unwrap_or("non-XML")
            }
        ))
        .into());
    }

    if let Some(header) = repr_digest.as_deref() {
        verify_repr_digest(header, &body)?;
    }

    let xml = String::from_utf8(body).map_err(|_| {
        FreeKeyboxError::DigestMismatch("downloaded Keybox is not valid UTF-8".into())
    })?;
    if !xml
        .trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with('<')
    {
        return Err(FreeKeyboxError::Network("downloaded Keybox payload is not XML".into()).into());
    }
    Ok(DownloadedKeybox {
        xml,
        cached,
        quota_remaining,
    })
}

/// Joins all `Repr-Digest` header lines per RFC 9110 §5.3 and rejects non-ASCII header bytes.
fn collect_repr_digest_header(headers: &reqwest::header::HeaderMap) -> Result<Option<String>> {
    let mut parts = Vec::new();
    for value in headers.get_all("repr-digest") {
        let text = value.to_str().map_err(|_| {
            FreeKeyboxError::DigestMismatch("Repr-Digest header contains non-ASCII bytes".into())
        })?;
        parts.push(text);
    }
    if parts.is_empty() {
        Ok(None)
    } else {
        Ok(Some(parts.join(", ")))
    }
}

/// Verifies RFC 9530 `Repr-Digest: sha-256=:<base64>:` when present.
pub(crate) fn verify_repr_digest(field: &str, payload: &[u8]) -> Result<()> {
    let Some(expected) = parse_sha256_digest(field)? else {
        return Ok(());
    };
    let actual: [u8; 32] = Sha256::digest(payload).into();
    if actual != expected {
        return Err(FreeKeyboxError::DigestMismatch(format!(
            "SHA-256 mismatch (expected {}, got {})",
            hex::encode(expected),
            hex::encode(actual),
        ))
        .into());
    }
    Ok(())
}

fn parse_sha256_digest(field: &str) -> Result<Option<[u8; 32]>> {
    let member = field.split(',').map(str::trim).rfind(|entry| {
        entry
            .split(['=', ';'])
            .next()
            .is_some_and(|key| key.trim() == "sha-256")
    });
    let Some(member) = member else {
        return Ok(None);
    };
    let after_key = member["sha-256".len()..].trim_start();
    let Some(rest) = after_key.strip_prefix('=') else {
        return Err(FreeKeyboxError::DigestMismatch("malformed Repr-Digest".into()).into());
    };
    let rest = rest.trim();
    let Some(after_colon) = rest.strip_prefix(':') else {
        return Err(FreeKeyboxError::DigestMismatch("malformed Repr-Digest".into()).into());
    };
    let Some((b64, params)) = after_colon.split_once(':') else {
        return Err(FreeKeyboxError::DigestMismatch("malformed Repr-Digest".into()).into());
    };
    let trailing = params.trim();
    if !trailing.is_empty() && !trailing.starts_with(';') {
        return Err(
            FreeKeyboxError::DigestMismatch("malformed Repr-Digest parameters".into()).into(),
        );
    }
    let decoded = Base64::decode_vec(b64)
        .or_else(|_| Base64Unpadded::decode_vec(b64))
        .map_err(|_| FreeKeyboxError::DigestMismatch("invalid base64 in Repr-Digest".into()))?;
    let digest: [u8; 32] = decoded
        .try_into()
        .map_err(|_| FreeKeyboxError::DigestMismatch("sha-256 digest must be 32 bytes".into()))?;
    Ok(Some(digest))
}

fn is_unauthenticated(error: &anyhow::Error) -> bool {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<FreeKeyboxError>())
        .is_some_and(FreeKeyboxError::is_unauthenticated)
}
