//! Typed FreeKeybox errors decoded from Connect RPC `ErrorInfo` and RFC 9457 Problem Details.

use base64ct::{Base64, Base64Unpadded, Encoding};
use prost::Message as _;
use serde::Deserialize;
use thiserror::Error;

use crate::proto::google::rpc::{BadRequest, ErrorInfo, RetryInfo};

#[derive(Debug, Error)]
pub enum FreeKeyboxError {
    #[error("BudapestKeybox is not signed in")]
    NotSignedIn,
    #[error("invalid BudapestKeybox server URL: {0}")]
    InvalidEndpoint(String),
    #[error("invalid API key: {0}")]
    InvalidApiKey(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("no active device sign-in session")]
    NoPendingDevice,
    #[error("device sign-in is disabled on this server; use a personal API key instead")]
    DeviceFlowDisabled,
    #[error("authentication required: {0}")]
    Unauthenticated(String),
    #[error("session expired; sign in again")]
    TokenExpired,
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("registration activation required: {0}")]
    RegistrationActivationRequired(String),
    #[error("an active subscription or available uses are required: {0}")]
    SubscriptionRequired(String),
    #[error("no Keybox uses remain: {0}")]
    QuotaExhausted(String),
    #[error("no Keybox is currently available: {0}")]
    KeyboxUnavailable(String),
    #[error("invalid card key: {0}")]
    CardInvalid(String),
    #[error("card key unavailable: {0}")]
    CardUnavailable(String),
    #[error("card redemption is disabled: {0}")]
    RedemptionDisabled(String),
    #[error("registration step cannot be skipped: {0}")]
    RegistrationSkipUnavailable(String),
    #[error("order not found: {0}")]
    OrderNotFound(String),
    #[error("order cannot be claimed: {0}")]
    OrderNotClaimable(String),
    #[error("order is not mapped to an active plan: {0}")]
    OrderNotMapped(String),
    #[error("too many claim attempts; try again later: {0}")]
    ClaimRateLimited(String),
    #[error("order claiming is disabled: {0}")]
    ClaimDisabled(String),
    #[error("Keybox download integrity check failed: {0}")]
    DigestMismatch(String),
    #[error("{}", format_remote_error(.code, .message, *.retry_after_seconds))]
    Remote {
        code: String,
        message: String,
        retry_after_seconds: Option<u64>,
    },
    #[error("BudapestKeybox network error: {0}")]
    Network(String),
}

impl FreeKeyboxError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotSignedIn => "freekeybox_not_signed_in",
            Self::InvalidEndpoint(_) => "freekeybox_invalid_endpoint",
            Self::InvalidApiKey(_) => "freekeybox_invalid_api_key",
            Self::InvalidInput(_) => "freekeybox_invalid_input",
            Self::NoPendingDevice => "freekeybox_no_pending_device",
            Self::DeviceFlowDisabled => "freekeybox_device_flow_disabled",
            Self::Unauthenticated(_) => "freekeybox_unauthenticated",
            Self::TokenExpired => "freekeybox_token_expired",
            Self::PermissionDenied(_) => "freekeybox_permission_denied",
            Self::RegistrationActivationRequired(_) => "freekeybox_registration_required",
            Self::SubscriptionRequired(_) => "freekeybox_subscription_required",
            Self::QuotaExhausted(_) => "freekeybox_quota_exhausted",
            Self::KeyboxUnavailable(_) => "freekeybox_keybox_unavailable",
            Self::CardInvalid(_) => "freekeybox_card_invalid",
            Self::CardUnavailable(_) => "freekeybox_card_unavailable",
            Self::RedemptionDisabled(_) => "freekeybox_redemption_disabled",
            Self::RegistrationSkipUnavailable(_) => "freekeybox_registration_skip_unavailable",
            Self::OrderNotFound(_) => "freekeybox_order_not_found",
            Self::OrderNotClaimable(_) => "freekeybox_order_not_claimable",
            Self::OrderNotMapped(_) => "freekeybox_order_not_mapped",
            Self::ClaimRateLimited(_) => "freekeybox_claim_rate_limited",
            Self::ClaimDisabled(_) => "freekeybox_claim_disabled",
            Self::DigestMismatch(_) => "freekeybox_digest_mismatch",
            Self::Remote { .. } => "freekeybox_remote_error",
            Self::Network(_) => "freekeybox_network_error",
        }
    }

    pub fn is_unauthenticated(&self) -> bool {
        matches!(self, Self::Unauthenticated(_) | Self::TokenExpired)
    }

    pub fn is_registration_required(&self) -> bool {
        matches!(self, Self::RegistrationActivationRequired(_))
    }
}

fn format_remote_error(code: &str, message: &str, retry_after: Option<u64>) -> String {
    match retry_after {
        Some(seconds) => {
            format!("BudapestKeybox request failed ({code}, retry after {seconds}s): {message}")
        }
        None => format!("BudapestKeybox request failed ({code}): {message}"),
    }
}

#[derive(Debug, Deserialize)]
struct ConnectErrorEnvelope {
    #[serde(default)]
    code: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    details: Vec<ConnectErrorDetail>,
}

#[derive(Debug, Deserialize)]
struct ConnectErrorDetail {
    #[serde(rename = "type", default)]
    type_name: String,
    #[serde(default)]
    value: String,
}

#[derive(Debug, Deserialize)]
struct ProblemDetails {
    #[serde(default)]
    title: String,
    #[serde(default)]
    detail: Option<String>,
    #[serde(default)]
    code: Option<String>,
}

/// Decodes a Connect unary error JSON body into a typed [`FreeKeyboxError`].
pub fn from_connect_error(
    status: u16,
    body: &[u8],
    header_retry_after: Option<u64>,
) -> FreeKeyboxError {
    let Ok(envelope) = serde_json::from_slice::<ConnectErrorEnvelope>(body) else {
        let snippet: String = String::from_utf8_lossy(body)
            .trim()
            .chars()
            .take(240)
            .collect();
        return if status == 401 {
            FreeKeyboxError::Unauthenticated(if snippet.is_empty() {
                format!("HTTP {status}")
            } else {
                snippet
            })
        } else {
            FreeKeyboxError::Remote {
                code: format!("http_{status}"),
                message: if snippet.is_empty() {
                    format!("HTTP {status}")
                } else {
                    snippet
                },
                retry_after_seconds: header_retry_after,
            }
        };
    };

    let mut error_info: Option<ErrorInfo> = None;
    let mut bad_request: Option<BadRequest> = None;
    let mut retry_after_seconds = header_retry_after;

    for detail in &envelope.details {
        let Some(raw) = decode_connect_base64(&detail.value) else {
            continue;
        };
        let normalized = detail
            .type_name
            .strip_prefix("type.googleapis.com/")
            .unwrap_or(&detail.type_name);
        if normalized == "google.rpc.ErrorInfo" {
            if let Ok(parsed) = ErrorInfo::decode(raw.as_slice()) {
                error_info = Some(parsed);
            }
        } else if normalized == "google.rpc.BadRequest" {
            if let Ok(parsed) = BadRequest::decode(raw.as_slice()) {
                bad_request = Some(parsed);
            }
        } else if normalized == "google.rpc.RetryInfo"
            && let Ok(parsed) = RetryInfo::decode(raw.as_slice())
            && let Some(delay) = parsed.retry_delay
        {
            if delay.seconds > 0 {
                retry_after_seconds = Some(delay.seconds as u64);
            } else if delay.seconds == 0 && delay.nanos > 0 {
                retry_after_seconds = Some(1);
            }
        }
    }

    let bad_request_summary = bad_request.as_ref().and_then(|br| {
        let items: Vec<String> = br
            .field_violations
            .iter()
            .filter_map(|v| {
                let field = v.field.trim();
                let desc = v.description.trim();
                match (field.is_empty(), desc.is_empty()) {
                    (false, false) => Some(format!("{field}: {desc}")),
                    (false, true) => Some(field.to_owned()),
                    (true, false) => Some(desc.to_owned()),
                    (true, true) => None,
                }
            })
            .collect();
        (!items.is_empty()).then(|| items.join("; "))
    });

    let raw_message = build_message(
        &envelope.message,
        error_info
            .as_ref()
            .and_then(|info| info.metadata.get("detail"))
            .map(String::as_str)
            .or(bad_request_summary.as_deref()),
    );
    let message = if raw_message.is_empty() {
        format!("HTTP {status}")
    } else {
        raw_message
    };

    if let Some(info) = error_info {
        let reason = info.reason.to_ascii_lowercase();
        if let Some(mapped) = map_reason_code(&reason, &message) {
            return mapped;
        }
        return FreeKeyboxError::Remote {
            code: reason,
            message,
            retry_after_seconds,
        };
    }

    if bad_request.is_some() || envelope.code == "invalid_argument" {
        return FreeKeyboxError::InvalidInput(message);
    }

    match envelope.code.as_str() {
        "unauthenticated" => FreeKeyboxError::Unauthenticated(message),
        "permission_denied" => FreeKeyboxError::PermissionDenied(message),
        _ if status == 401 => FreeKeyboxError::Unauthenticated(message),
        _ => FreeKeyboxError::Remote {
            code: if envelope.code.is_empty() {
                format!("http_{status}")
            } else {
                envelope.code
            },
            message,
            retry_after_seconds,
        },
    }
}

/// Decodes an RFC 9457 `application/problem+json` response into a typed [`FreeKeyboxError`].
pub fn from_problem_details(
    status: u16,
    body: &[u8],
    header_retry_after: Option<u64>,
) -> FreeKeyboxError {
    let Ok(problem) = serde_json::from_slice::<ProblemDetails>(body) else {
        let snippet: String = String::from_utf8_lossy(body)
            .trim()
            .chars()
            .take(240)
            .collect();
        return if status == 401 {
            FreeKeyboxError::Unauthenticated(if snippet.is_empty() {
                format!("HTTP {status}")
            } else {
                snippet
            })
        } else {
            FreeKeyboxError::Remote {
                code: format!("http_{status}"),
                message: if snippet.is_empty() {
                    format!("HTTP {status}")
                } else {
                    snippet
                },
                retry_after_seconds: header_retry_after,
            }
        };
    };

    let raw_message = build_message(&problem.title, problem.detail.as_deref());
    let message = if raw_message.is_empty() {
        format!("HTTP {status}")
    } else {
        raw_message
    };
    if let Some(code) = problem.code.as_deref() {
        let lower = code.to_ascii_lowercase();
        if let Some(mapped) = map_reason_code(&lower, &message) {
            return mapped;
        }
        return FreeKeyboxError::Remote {
            code: lower,
            message,
            retry_after_seconds: header_retry_after,
        };
    }

    if status == 401 {
        FreeKeyboxError::Unauthenticated(message)
    } else if status == 402 {
        FreeKeyboxError::QuotaExhausted(message)
    } else if status == 403 {
        FreeKeyboxError::PermissionDenied(message)
    } else {
        FreeKeyboxError::Remote {
            code: format!("http_{status}"),
            message,
            retry_after_seconds: header_retry_after,
        }
    }
}

fn map_reason_code(code: &str, message: &str) -> Option<FreeKeyboxError> {
    let normalized = code.strip_prefix("error_reason_").unwrap_or(code);
    let text = message.to_owned();
    Some(match normalized {
        "authentication_required" | "client_token_required" => {
            FreeKeyboxError::Unauthenticated(text)
        }
        "registration_activation_required" => FreeKeyboxError::RegistrationActivationRequired(text),
        "subscription_required" => FreeKeyboxError::SubscriptionRequired(text),
        "quota_exhausted" => FreeKeyboxError::QuotaExhausted(text),
        "keybox_unavailable" => FreeKeyboxError::KeyboxUnavailable(text),
        "card_invalid" => FreeKeyboxError::CardInvalid(text),
        "card_unavailable" => FreeKeyboxError::CardUnavailable(text),
        "redemption_disabled" => FreeKeyboxError::RedemptionDisabled(text),
        "registration_skip_unavailable" => FreeKeyboxError::RegistrationSkipUnavailable(text),
        "order_not_found" => FreeKeyboxError::OrderNotFound(text),
        "order_not_claimable" => FreeKeyboxError::OrderNotClaimable(text),
        "order_not_mapped" => FreeKeyboxError::OrderNotMapped(text),
        "claim_rate_limited" => FreeKeyboxError::ClaimRateLimited(text),
        "claim_disabled" => FreeKeyboxError::ClaimDisabled(text),
        _ => return None,
    })
}

fn build_message(primary: &str, detail: Option<&str>) -> String {
    match (
        primary.trim(),
        detail.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        ("", Some(extra)) => extra.to_owned(),
        (main, Some(extra)) if main != extra => format!("{main}: {extra}"),
        (main, _) => main.to_owned(),
    }
}

fn decode_connect_base64(value: &str) -> Option<Vec<u8>> {
    let trimmed = value.trim();
    Base64Unpadded::decode_vec(trimmed)
        .or_else(|_| Base64::decode_vec(trimmed))
        .ok()
}
