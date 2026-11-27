//! Connect binary protobuf RPC client over `reqwest`.
//!
//! Speaks Connect unary (`POST /rpc/<package.Service>/<Method>`, `Content-Type: application/proto`,
//! `Connect-Protocol-Version: 1`) directly against the vendored `prost` messages.

use anyhow::Result;
use duck_core::AppPaths;
use prost::Message;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};

use crate::{
    error::{FreeKeyboxError, from_connect_error},
    http, oauth,
    store::{self, AuthMode},
};

const CONNECT_PROTOCOL_HEADER: &str = "Connect-Protocol-Version";
const CONNECT_PROTOCOL_VERSION: &str = "1";
const CONTENT_TYPE_PROTO: &str = "application/proto";
const MAX_RPC_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

/// Calls an account-level Connect unary RPC using the stored OAuth access token.
///
/// Automatically rotates the refresh token once and retries when the server responds
/// with `401 Unauthenticated`.
pub async fn call_account_rpc<Req, Resp>(
    paths: &AppPaths,
    service: &str,
    method: &str,
    request: &Req,
) -> Result<Resp>
where
    Req: Message,
    Resp: Message + Default,
{
    let config = store::load_config(paths)?;
    match config.auth_mode {
        AuthMode::None => return Err(FreeKeyboxError::NotSignedIn.into()),
        AuthMode::ApiKey => {
            return Err(FreeKeyboxError::PermissionDenied(
                "personal API keys can only download Keyboxes".into(),
            )
            .into());
        }
        AuthMode::Oauth => {}
    }

    let token = oauth::current_access_token(paths).await?;
    match invoke_once::<Req, Resp>(&config.base_url, service, method, request, Some(&token)).await {
        Ok(response) => Ok(response),
        Err(error) if is_unauthenticated(&error) => {
            let refreshed = oauth::refresh_after_unauthorized(paths, &token).await?;
            invoke_once::<Req, Resp>(&config.base_url, service, method, request, Some(&refreshed))
                .await
        }
        Err(error) => Err(error),
    }
}

/// Calls a single Connect unary RPC without retries.
pub async fn invoke_once<Req, Resp>(
    base_url: &str,
    service: &str,
    method: &str,
    request: &Req,
    bearer_token: Option<&str>,
) -> Result<Resp>
where
    Req: Message,
    Resp: Message + Default,
{
    let url = format!("{}/rpc/{service}/{method}", base_url.trim_end_matches('/'));
    let payload = request.encode_to_vec();

    let mut builder = http::client()?
        .post(&url)
        .header(CONTENT_TYPE, CONTENT_TYPE_PROTO)
        .header(ACCEPT, CONTENT_TYPE_PROTO)
        .header(CONNECT_PROTOCOL_HEADER, CONNECT_PROTOCOL_VERSION)
        .header(http::REQUEST_ID_HEADER, http::new_request_id())
        .body(payload);

    if let Some(token) = bearer_token {
        builder = builder.header(AUTHORIZATION, format!("Bearer {token}"));
    }

    let response = builder
        .send()
        .await
        .map_err(|error| FreeKeyboxError::Network(format!("{url}: {error}")))?;
    let status = response.status();
    let retry_after = http::retry_after_seconds(response.headers());
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        });
    let body = http::read_body_limited(response, MAX_RPC_RESPONSE_BYTES, &url).await?;

    if !status.is_success() {
        return Err(from_connect_error(status.as_u16(), &body, retry_after).into());
    }

    if content_type.as_deref() != Some(CONTENT_TYPE_PROTO) {
        let got = content_type.as_deref().unwrap_or("<missing>");
        return Err(FreeKeyboxError::Network(format!(
            "unexpected Content-Type `{got}` from {service}/{method}"
        ))
        .into());
    }

    Resp::decode(body.as_ref())
        .map_err(|error| FreeKeyboxError::Network(format!("decode {service}/{method}: {error}")))
        .map_err(Into::into)
}

fn is_unauthenticated(error: &anyhow::Error) -> bool {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<FreeKeyboxError>())
        .is_some_and(FreeKeyboxError::is_unauthenticated)
}
