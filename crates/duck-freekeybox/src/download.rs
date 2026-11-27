//! Authenticated Keybox download (`POST /api/v1/paid/keybox`) with RFC 9530 `Repr-Digest` check.

use anyhow::Result;
use base64ct::{Base64, Base64Unpadded, Encoding};
use duck_core::AppPaths;
use reqwest::header::AUTHORIZATION;
use sha2::{Digest, Sha256};

use crate::{
    error::{FreeKeyboxError, from_problem_details},
    http, oauth,
    store::{self, AuthMode},
};

const PAID_KEYBOX_PATH: &str = "/api/v1/paid/keybox";
const MAX_KEYBOX_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct DownloadedKeybox {
    pub xml: String,
    pub cached: bool,
    pub quota_remaining: Option<u32>,
}

/// Downloads the account's Keybox using either an OAuth access token or a personal API key.
pub async fn download_keybox(paths: &AppPaths) -> Result<DownloadedKeybox> {
    let config = store::load_config(paths)?;
    let url = format!(
        "{}{PAID_KEYBOX_PATH}",
        config.base_url.trim_end_matches('/')
    );

    match config.auth_mode {
        AuthMode::None => Err(FreeKeyboxError::NotSignedIn.into()),
        AuthMode::ApiKey => {
            let secrets = store::load_secrets(paths)?;
            let api_key = secrets
                .api_key
                .clone()
                .ok_or(FreeKeyboxError::NotSignedIn)?;
            request_once(&url, &api_key).await
        }
        AuthMode::Oauth => {
            let token = oauth::current_access_token(paths).await?;
            match request_once(&url, &token).await {
                Ok(downloaded) => Ok(downloaded),
                Err(error) if is_unauthenticated(&error) => {
                    let refreshed = oauth::refresh_after_unauthorized(paths, &token).await?;
                    request_once(&url, &refreshed).await
                }
                Err(error) => Err(error),
            }
        }
    }
}

async fn request_once(url: &str, bearer: &str) -> Result<DownloadedKeybox> {
    let response = http::client()?
        .post(url)
        .header(AUTHORIZATION, format!("Bearer {bearer}"))
        .header(http::REQUEST_ID_HEADER, http::new_request_id())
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
