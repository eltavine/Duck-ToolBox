// SPDX-License-Identifier: GPL-3.0-only
//! Import only an allowlisted summary of a decoded report. No token or account data is retained.
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct RequestContext {
    pub mode: RequestMode,
    pub timestamp_ms: Option<u64>,
    pub provider: ProviderState,
    pub api_error: Option<i32>,
}

#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RequestMode {
    #[default]
    Unknown,
    Classic,
    Standard,
}

#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProviderState {
    #[default]
    Unknown,
    Prepared,
    Reused,
}

fn valid_timestamp(ms: u64) -> bool {
    (1..=253_402_300_799_999).contains(&ms)
}

fn timestamp(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| {
            let text = value.as_str()?;
            if !text.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            text.parse().ok()
        })
        .filter(|ms| valid_timestamp(*ms))
}

impl RequestContext {
    pub fn reported(input: &Value) -> Result<Self> {
        let context: Self = match input.get("request") {
            Some(value) => Self::deserialize(value)?,
            None => Self::default(),
        };
        if context.timestamp_ms.is_some_and(|ms| !valid_timestamp(ms))
            || context.api_error == Some(0)
            || (context.provider != ProviderState::Unknown && context.mode != RequestMode::Standard)
        {
            bail!("invalid request context");
        }
        Ok(context)
    }

    pub fn decoded(details: &Value) -> Self {
        let mode = match (details.get("nonce"), details.get("requestHash")) {
            (Some(Value::String(nonce)), None) if !nonce.is_empty() => RequestMode::Classic,
            (None, Some(Value::String(hash))) if !hash.is_empty() => RequestMode::Standard,
            _ => RequestMode::Unknown,
        };
        Self {
            mode,
            timestamp_ms: timestamp(&details["timestampMillis"]),
            ..Self::default()
        }
    }
}

pub fn summarize(payload: &Value) -> Result<Value> {
    if !payload.is_object() {
        bail!("expected a decoded integrity report object");
    }
    let device = &payload["deviceIntegrity"];
    if !device.is_object() {
        bail!("report has no deviceIntegrity object");
    }
    let labels = match device.get("deviceRecognitionVerdict") {
        None => vec![],
        Some(Value::Array(labels)) if labels.len() <= 8 && labels.iter().all(Value::is_string) => {
            labels
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| {
                    [
                        "MEETS_BASIC_INTEGRITY",
                        "MEETS_DEVICE_INTEGRITY",
                        "MEETS_STRONG_INTEGRITY",
                        "MEETS_VIRTUAL_INTEGRITY",
                    ]
                    .contains(s)
                })
                .collect()
        }
        _ => bail!("invalid deviceRecognitionVerdict"),
    };
    let licensing = payload["accountDetails"]["appLicensingVerdict"]
        .as_str()
        .filter(|s| ["LICENSED", "UNLICENSED", "UNEVALUATED"].contains(s));
    let recognition = payload["appIntegrity"]["appRecognitionVerdict"]
        .as_str()
        .filter(|s| ["PLAY_RECOGNIZED", "UNRECOGNIZED_VERSION", "UNEVALUATED"].contains(s));
    let sdk = device["deviceAttributes"]["sdkVersion"]
        .as_u64()
        .filter(|s| *s <= 100);
    Ok(json!({"labels":labels,"licensing":licensing,"recognition":recognition,"sdk":sdk}))
}
pub fn observation(input: &Value) -> Result<Value> {
    let payload = input["report"]
        .get("tokenPayloadExternal")
        .unwrap_or(&input["report"]);
    let details = &payload["requestDetails"];
    let app = details["requestPackageName"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("report is missing its requesting package"))?;
    let report = summarize(payload)?;
    let mut result = json!({
        "app": app,
        "version": payload["appIntegrity"]["versionCode"].as_str().unwrap_or(""),
        "request": RequestContext::decoded(details),
    });
    for key in ["revision", "installation_source", "note"] {
        if let Some(value) = input.get(key) {
            result[key] = value.clone();
        }
    }
    for (key, label) in [
        ("basic", "MEETS_BASIC_INTEGRITY"),
        ("device", "MEETS_DEVICE_INTEGRITY"),
        ("strong", "MEETS_STRONG_INTEGRITY"),
    ] {
        result[key] = json!(if report["labels"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == label)
        {
            "pass"
        } else {
            "omitted"
        });
    }
    result["report"] = report;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn omitted_labels_are_not_failures_and_sensitive_fields_are_discarded() {
        let value = observation(&json!({
            "token": "outer-secret",
            "note": "user note",
            "revision": "selected revision",
            "installation_source": "manual",
            "report": {
                "deviceIntegrity": {"deviceRecognitionVerdict": ["MEETS_DEVICE_INTEGRITY"]},
                "requestDetails": {"requestPackageName": "example.checker", "nonce": "secret"},
                "token": "inner-secret",
            },
        }))
        .unwrap();
        assert_eq!(value["device"], "pass");
        assert_eq!(value["strong"], "omitted");
        assert_eq!(value["note"], "user note");
        assert_eq!(value["revision"], "selected revision");
        assert_eq!(value["installation_source"], "manual");
        assert!(!value.to_string().contains("secret"));
        assert!(summarize(&json!({"deviceIntegrity":{"deviceRecognitionVerdict":false}})).is_err());
    }

    #[test]
    fn imports_request_kind_and_time_without_retaining_request_bindings() {
        for (key, mode) in [("nonce", "classic"), ("requestHash", "standard")] {
            let mut report = json!({
                "requestDetails":{"requestPackageName":"example.checker","timestampMillis":"1794211200000"},
                "deviceIntegrity":{},
            });
            report["requestDetails"][key] = json!("binding-value");
            let parsed = observation(&json!({"report":report,"request":{"api_error":-1}})).unwrap();
            assert_eq!(parsed["request"]["mode"], mode);
            assert_eq!(parsed["request"]["timestamp_ms"], 1_794_211_200_000_u64);
            assert!(parsed["request"]["api_error"].is_null());
            assert!(!parsed.to_string().contains("binding-value"));
        }
        let ambiguous = RequestContext::decoded(&json!({
            "nonce":"a","requestHash":"b","timestampMillis":"99999999999999999999"
        }));
        assert_eq!(ambiguous.mode, RequestMode::Unknown);
        assert_eq!(ambiguous.timestamp_ms, None);
        assert_eq!(timestamp(&json!("+1794211200000")), None);
        assert_eq!(
            timestamp(&json!(253_402_300_799_999_u64)),
            Some(253_402_300_799_999)
        );
        assert!(
            RequestContext::reported(&json!({"request":{"mode":"classic","provider":"reused"}}))
                .is_err()
        );
    }
}
