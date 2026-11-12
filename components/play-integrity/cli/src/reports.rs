// SPDX-License-Identifier: GPL-3.0-only
//! Import only an allowlisted summary of a decoded report. No token or account data is retained.
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub(crate) const MAX_REQUEST_PACKAGE_BYTES: usize = 255;

fn valid_request_package(package: &str) -> bool {
    if package == "android" {
        return true;
    }
    package.len() <= MAX_REQUEST_PACKAGE_BYTES
        && package.contains('.')
        && package.split('.').all(|segment| {
            segment
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct RequestContext {
    pub mode: RequestMode,
    pub timestamp_ms: Option<u64>,
    pub provider: ProviderState,
    pub api_error: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    #[serde(skip_serializing_if = "FailureStage::is_unknown")]
    pub failure_stage: FailureStage,
}

#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FailureStage {
    #[default]
    Unknown,
    Provider,
    Token,
    GoogleDecode,
    AppCheck,
    AppBackend,
}

impl FailureStage {
    fn is_unknown(&self) -> bool {
        *self == Self::Unknown
    }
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
            || (context.failure_stage == FailureStage::Provider
                && context.mode != RequestMode::Standard)
            || context
                .http_status
                .is_some_and(|code| !(400..=599).contains(&code))
            || (context.http_status.is_some()
                && (context.api_error.is_some()
                    || !matches!(
                        context.failure_stage,
                        FailureStage::GoogleDecode
                            | FailureStage::AppCheck
                            | FailureStage::AppBackend
                    )))
            || (context.api_error.is_some()
                && !matches!(
                    context.failure_stage,
                    FailureStage::Unknown | FailureStage::Provider | FailureStage::Token
                ))
            || (context.api_error.is_none()
                && context.http_status.is_none()
                && context.failure_stage != FailureStage::Unknown)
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
    let (label_state, labels, other_labels) = match device.get("deviceRecognitionVerdict") {
        None => ("missing", vec![], 0),
        Some(Value::Array(labels)) if labels.len() <= 8 && labels.iter().all(Value::is_string) => {
            let known = labels
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| {
                    [
                        "MEETS_BASIC_INTEGRITY",
                        "MEETS_DEVICE_INTEGRITY",
                        "MEETS_STRONG_INTEGRITY",
                        "MEETS_VIRTUAL_INTEGRITY",
                        "UNKNOWN",
                    ]
                    .contains(s)
                })
                .collect::<Vec<_>>();
            let state = if labels.is_empty() {
                "empty"
            } else {
                "present"
            };
            let other = labels.len() - known.len();
            (state, known, other)
        }
        _ => bail!("invalid deviceRecognitionVerdict"),
    };
    let licensing = payload["accountDetails"]["appLicensingVerdict"]
        .as_str()
        .filter(|s| ["LICENSED", "UNLICENSED", "UNEVALUATED", "UNKNOWN"].contains(s));
    let recognition = payload["appIntegrity"]["appRecognitionVerdict"]
        .as_str()
        .filter(|s| {
            [
                "PLAY_RECOGNIZED",
                "UNRECOGNIZED_VERSION",
                "UNEVALUATED",
                "UNKNOWN",
            ]
            .contains(s)
        });
    let sdk = device["deviceAttributes"]["sdkVersion"]
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| *value != 0);
    let testing_response = payload["testingDetails"]["isTestingResponse"].as_bool();
    Ok(
        json!({"labels":labels,"label_state":label_state,"other_labels":other_labels,"licensing":licensing,"recognition":recognition,"sdk":sdk,"testing_response":testing_response}),
    )
}
pub fn observation(input: &Value) -> Result<Value> {
    let payload = input["report"]
        .get("tokenPayloadExternal")
        .unwrap_or(&input["report"]);
    let details = &payload["requestDetails"];
    let app = details["requestPackageName"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("report is missing its requesting package"))?;
    if !valid_request_package(app) {
        bail!("report has an invalid requesting package name");
    }
    let report = summarize(payload)?;
    let version = &payload["appIntegrity"]["versionCode"];
    let version = version
        .as_str()
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 20
                && value.bytes().all(|byte| byte.is_ascii_digit())
        })
        .and_then(|value| value.parse::<u64>().ok())
        .or_else(|| version.as_u64());
    let mut result = json!({
        "app": app,
        "version": version.map(|value| value.to_string()).unwrap_or_default(),
        "request": RequestContext::decoded(details),
    });
    for key in [
        "revision",
        "installation_source",
        "note",
        "target",
        "profile_type",
        "optional_labels",
    ] {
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
    fn preserves_label_field_shape_and_test_markers_without_storing_unknown_values() {
        for (device, shape, expected, other) in [
            (json!({}), "missing", json!([]), 0),
            (
                json!({"deviceRecognitionVerdict":[]}),
                "empty",
                json!([]),
                0,
            ),
            (
                json!({"deviceRecognitionVerdict":["MEETS_VIRTUAL_INTEGRITY", "UNKNOWN", "unlisted"], "deviceAttributes":{"sdkVersion":36}}),
                "present",
                json!(["MEETS_VIRTUAL_INTEGRITY", "UNKNOWN"]),
                1,
            ),
        ] {
            let value = summarize(&json!({
                "deviceIntegrity": device,
                "testingDetails":{"isTestingResponse":true},
                "accountDetails":{"appLicensingVerdict":"UNLICENSED"},
            }))
            .unwrap();
            assert_eq!(value["label_state"], shape);
            assert_eq!(value["labels"], expected);
            assert_eq!(value["other_labels"], other);
            assert!(!value.to_string().contains("unlisted"));
            assert_eq!(value["testing_response"], true);
            assert_eq!(value["licensing"], "UNLICENSED");
        }
        assert!(summarize(&json!({"deviceIntegrity":{}})).unwrap()["testing_response"].is_null());
    }

    #[test]
    fn import_validates_package_and_normalizes_numeric_metadata() {
        let report = |package: &str, version: Value| {
            observation(&json!({"report":{
                "requestDetails":{"requestPackageName":package},
                "appIntegrity":{"versionCode":version},
                "deviceIntegrity":{"deviceAttributes":{"sdkVersion":101}},
            }}))
        };
        let package = format!("example.{}", "a".repeat(MAX_REQUEST_PACKAGE_BYTES - 8));
        let value = report(&package, json!("000205")).unwrap();
        assert_eq!(value["app"], package);
        assert_eq!(value["version"], "205");
        assert_eq!(value["report"]["sdk"], 101);
        assert_eq!(report("android", Value::Null).unwrap()["app"], "android");
        for package in [
            "example",
            "example..checker",
            "example.1checker",
            " example.checker",
            &format!("{package}a"),
        ] {
            assert_eq!(
                report(package, Value::Null).unwrap_err().to_string(),
                "report has an invalid requesting package name"
            );
        }
        let out_of_range = report("example.checker", json!("18446744073709551616")).unwrap();
        assert_eq!(out_of_range["version"], "");
    }

    #[test]
    fn keeps_http_failures_in_the_reported_backend_stage() {
        for stage in ["google_decode", "app_check", "app_backend"] {
            let context = RequestContext::reported(
                &json!({"request":{"http_status":403,"failure_stage":stage}}),
            )
            .unwrap();
            assert_eq!(context.http_status, Some(403));
            assert!(context.api_error.is_none());
        }
        for request in [
            json!({"http_status":403,"failure_stage":"provider"}),
            json!({"http_status":403,"failure_stage":"app_check","api_error":-19}),
            json!({"http_status":200,"failure_stage":"app_check"}),
        ] {
            assert!(RequestContext::reported(&json!({"request":request})).is_err());
        }
    }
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
