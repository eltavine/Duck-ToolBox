//! Hardened HTTP client for FreeKeybox APIs (redirects disabled, Android Mozilla roots,
//! per-request `X-Request-ID` correlation, and form-urlencoded helpers).

use std::time::Duration;

use anyhow::{Context, Result};
use reqwest::{Client, header::CONTENT_TYPE, redirect::Policy};

use crate::error::FreeKeyboxError;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

pub const REQUEST_ID_HEADER: &str = "X-Request-ID";
pub const MAX_DISCOVERY_BYTES: usize = 128 * 1024;
const MAX_OAUTH_RESPONSE_BYTES: usize = 256 * 1024;

/// Returns a `reqwest::Client` that never follows HTTP redirects, preventing credential or
/// POST-method downgrade across unexpected 3xx responses.
///
/// Reuses a single pooled client in production so concurrent `status()` RPCs share TLS/HTTP2
/// connections; tests build a fresh client per call to stay isolated across Tokio runtimes.
#[cfg(not(test))]
pub fn client() -> Result<Client> {
    static CLIENT: std::sync::OnceLock<Client> = std::sync::OnceLock::new();
    if let Some(existing) = CLIENT.get() {
        return Ok(existing.clone());
    }
    let built = build_client()?;
    Ok(CLIENT.get_or_init(|| built).clone())
}

#[cfg(test)]
pub fn client() -> Result<Client> {
    build_client()
}

fn build_client() -> Result<Client> {
    let builder = Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .redirect(Policy::none())
        .user_agent(concat!("duck-toolbox/", env!("CARGO_PKG_VERSION")));

    let builder = if cfg!(target_os = "android") {
        builder.tls_backend_preconfigured(duck_platform::net::embedded_rustls_config())
    } else {
        builder
    };

    builder.build().context("build EltavineKeybox HTTP client")
}

/// Streams a `reqwest::Response` body while strictly enforcing `max_bytes`, rejecting
/// oversized chunked responses before buffering them into memory.
pub async fn read_body_limited(
    mut response: reqwest::Response,
    max_bytes: usize,
    url: &str,
) -> Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|len| len > max_bytes as u64)
    {
        return Err(
            FreeKeyboxError::Network(format!("{url}: response exceeds {max_bytes} bytes")).into(),
        );
    }

    let initial_cap = response
        .content_length()
        .and_then(|len| usize::try_from(len).ok())
        .map_or(0, |len| len.min(max_bytes));
    let mut buf = Vec::with_capacity(initial_cap);
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| FreeKeyboxError::Network(format!("read {url}: {error}")))?
    {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(FreeKeyboxError::Network(format!(
                "{url}: response exceeds {max_bytes} bytes"
            ))
            .into());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

/// Generates a random 128-bit hex identifier for `X-Request-ID`.
pub fn new_request_id() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        use std::{
            process,
            sync::atomic::{AtomicU64, Ordering},
            time::{SystemTime, UNIX_EPOCH},
        };
        static FALLBACK_SEQ: AtomicU64 = AtomicU64::new(1);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        let seq = FALLBACK_SEQ.fetch_add(1, Ordering::Relaxed);
        bytes[..8].copy_from_slice(&nanos.to_be_bytes());
        bytes[8..12].copy_from_slice(&process::id().to_be_bytes());
        bytes[12..16].copy_from_slice(&(seq as u32).to_be_bytes());
    }
    hex::encode(bytes)
}

/// Extracts an integer `Retry-After` delay in seconds when present.
pub fn retry_after_seconds(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|seconds| *seconds > 0)
}

/// Posts an `application/x-www-form-urlencoded` body without following redirects.
pub async fn form_post(url: &str, fields: &[(&str, &str)]) -> Result<(u16, Option<u64>, Vec<u8>)> {
    let encoded = encode_form(fields);
    let response = client()?
        .post(url)
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(REQUEST_ID_HEADER, new_request_id())
        .body(encoded)
        .send()
        .await
        .map_err(|error| FreeKeyboxError::Network(format!("{url}: {error}")))?;
    let status = response.status().as_u16();
    let retry_after = retry_after_seconds(response.headers());
    let body = read_body_limited(response, MAX_OAUTH_RESPONSE_BYTES, url).await?;
    Ok((status, retry_after, body))
}

pub fn encode_form(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(key, value)| format!("{}={}", percent_encode(key), percent_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{byte:02X}"));
            }
        }
    }
    out
}
