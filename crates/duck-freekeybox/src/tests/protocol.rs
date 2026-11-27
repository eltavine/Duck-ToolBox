use std::collections::HashMap;

use base64ct::{Base64Unpadded, Encoding};
use prost::Message as _;

use crate::{
    AuthMode, DevicePollState, claim_order, device_poll, device_start,
    download::verify_repr_digest,
    error,
    proto::{
        freekeybox::{
            client_auth::v1::{Account, GetCurrentSessionResponse},
            entitlements::v1::{GetRegistrationStatusResponse, RegistrationPolicy},
        },
        google::rpc::{BadRequest, ErrorInfo, RetryInfo, bad_request::FieldViolation},
    },
    redeem_card, set_base_url, status,
    store::{normalize_base_url, validate_api_key},
};

use super::{MockReply, fixture_paths, sha256_repr_digest, spawn_server};

#[test]
fn validates_urls_and_api_keys() {
    assert_eq!(
        normalize_base_url(" https://keybox.eltavine.com/ ").unwrap(),
        "https://keybox.eltavine.com"
    );
    assert_eq!(
        normalize_base_url("https://keybox.eltavine.com:443/").unwrap(),
        "https://keybox.eltavine.com"
    );
    assert_eq!(
        normalize_base_url("http://127.0.0.1:80").unwrap(),
        "http://127.0.0.1"
    );
    assert_eq!(
        normalize_base_url("").unwrap(),
        "https://keybox.eltavine.com"
    );
    assert!(normalize_base_url("https://keybox.eltavine.com/portal").is_err());
    assert!(normalize_base_url("ftp://example.com").is_err());
    assert!(normalize_base_url("https://example.com?a=1").is_err());
    assert!(normalize_base_url("https://user:pass@example.com").is_err());

    let (key, prefix) = validate_api_key("  fk_key_1234567890abcdef  ").unwrap();
    assert_eq!(key, "fk_key_1234567890abcdef");
    assert_eq!(prefix, "fk_key_12345");
    assert!(validate_api_key("not-a-key").is_err());
    assert!(validate_api_key("fk_key_has space").is_err());
    assert!(validate_api_key("fk_key_ctrl\x07char").is_err());
    assert!(validate_api_key("fk_key_非ASCII字符").is_err());
}

#[test]
fn verifies_repr_digest_and_decodes_connect_error_info() {
    let xml = b"<AndroidAttestation/>";
    let good = sha256_repr_digest(xml);
    verify_repr_digest(&good, xml).unwrap();
    verify_repr_digest(&good.replace('=', ""), xml).unwrap();
    verify_repr_digest(&format!("sha-512=:AAAA:, {good};foo=bar"), xml).unwrap();
    assert!(verify_repr_digest(&sha256_repr_digest(b"other"), xml).is_err());
    assert!(verify_repr_digest(&format!("{good}garbage"), xml).is_err());
    assert!(verify_repr_digest("sha-256=:notbase64!:", xml).is_err());

    let info = ErrorInfo {
        reason: "CLAIM_RATE_LIMITED".into(),
        domain: "freekeybox.afdian.v1".into(),
        metadata: HashMap::from([("detail".into(), "hourly cap".into())]),
    };
    let retry = RetryInfo {
        retry_delay: Some(prost_types::Duration {
            seconds: 120,
            nanos: 0,
        }),
    };
    let body = serde_json::to_vec(&serde_json::json!({
        "code": "resource_exhausted",
        "message": "Too many attempts",
        "details": [
            {
                "type": "google.rpc.ErrorInfo",
                "value": Base64Unpadded::encode_string(&info.encode_to_vec()),
            },
            {
                "type": "google.rpc.RetryInfo",
                "value": Base64Unpadded::encode_string(&retry.encode_to_vec()),
            }
        ]
    }))
    .unwrap();
    let err = error::from_connect_error(429, &body, None);
    assert_eq!(err.code(), "freekeybox_claim_rate_limited");
    assert!(err.to_string().contains("hourly cap"));

    let problem = serde_json::to_vec(&serde_json::json!({
        "type": "tag:eltavine.com,2026:freekeybox:problem:quota_exhausted",
        "title": "No Keybox uses remain.",
        "status": 402,
        "code": "quota_exhausted"
    }))
    .unwrap();
    let parsed = error::from_problem_details(402, &problem, None);
    assert_eq!(parsed.code(), "freekeybox_quota_exhausted");

    // Also accepts full enum names with ERROR_REASON_ prefix defensively.
    let prefixed = serde_json::to_vec(&serde_json::json!({
        "title": "Out of uses",
        "status": 402,
        "code": "ERROR_REASON_QUOTA_EXHAUSTED"
    }))
    .unwrap();
    assert_eq!(
        error::from_problem_details(402, &prefixed, None).code(),
        "freekeybox_quota_exhausted"
    );

    // Connect InvalidArgument with google.rpc.BadRequest maps to freekeybox_invalid_input.
    let bad_req = BadRequest {
        field_violations: vec![FieldViolation {
            field: "code".into(),
            description: "value length must be at most 512 characters".into(),
            reason: String::new(),
            localized_message: None,
        }],
    };
    let bad_req_body = serde_json::to_vec(&serde_json::json!({
        "code": "invalid_argument",
        "message": "validation failed",
        "details": [{
            "type": "google.rpc.BadRequest",
            "value": Base64Unpadded::encode_string(&bad_req.encode_to_vec()),
        }]
    }))
    .unwrap();
    let invalid = error::from_connect_error(400, &bad_req_body, None);
    assert_eq!(invalid.code(), "freekeybox_invalid_input");
    assert!(
        invalid
            .to_string()
            .contains("code: value length must be at most 512 characters")
    );

    // Empty message fields fall back to HTTP status rather than trailing empty text.
    let blank = error::from_connect_error(401, br#"{"code":"unauthenticated"}"#, None);
    assert!(blank.to_string().contains("HTTP 401"));
}

#[tokio::test]
async fn rejects_captive_portal_html_on_connect_rpc_and_keybox_download() {
    let base_url = spawn_server(|_req| MockReply {
        status: 200,
        content_type: "text/html; charset=utf-8".into(),
        headers: Vec::new(),
        body: b"<html><body>Captive portal login</body></html>".to_vec(),
    })
    .await;

    let paths = fixture_paths("captive-portal");
    set_base_url(&paths, &base_url).await.unwrap();
    crate::set_api_key(&paths, "fk_key_captive_secret_12345")
        .await
        .unwrap();
    let dl_err = crate::download_keybox(&paths).await.unwrap_err();
    assert_eq!(crate::code_of(&dl_err), "freekeybox_network_error");
    assert!(dl_err.to_string().contains("text/html"));

    let rpc_err = crate::connect::invoke_once::<
        crate::proto::freekeybox::inventory::v1::GetKeyboxAccessRequest,
        crate::proto::freekeybox::inventory::v1::GetKeyboxAccessResponse,
    >(
        &base_url,
        "freekeybox.inventory.v1.KeyboxService",
        "GetKeyboxAccess",
        &crate::proto::freekeybox::inventory::v1::GetKeyboxAccessRequest {},
        Some("at-1"),
    )
    .await
    .unwrap_err();
    assert_eq!(crate::code_of(&rpc_err), "freekeybox_network_error");
    assert!(rpc_err.to_string().contains("Content-Type"));
}

#[tokio::test]
async fn stale_device_poll_does_not_clobber_api_key_switch() {
    let base_url = spawn_server(|req| {
        let origin = format!("http://{}", req.headers.get("host").unwrap());
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/.well-known/oauth-authorization-server/auth") => MockReply::json(
                200,
                serde_json::json!({
                    "issuer": format!("{origin}/auth"),
                    "device_authorization_endpoint": format!("{origin}/auth/device/code"),
                    "token_endpoint": format!("{origin}/auth/oauth2/token"),
                    "revocation_endpoint": format!("{origin}/auth/oauth2/revoke"),
                }),
            ),
            ("POST", "/auth/device/code") => MockReply::json(
                200,
                serde_json::json!({
                    "device_code": "dev-race-1",
                    "user_code": "RACE-1234",
                    "verification_uri": format!("{origin}/client/device"),
                    "expires_in": 600,
                    "interval": 2,
                }),
            ),
            ("POST", "/auth/oauth2/token") => {
                // Simulate user switching to API key while token poll is in flight.
                std::thread::sleep(std::time::Duration::from_millis(80));
                MockReply::json(
                    200,
                    serde_json::json!({
                        "access_token": "at-stale",
                        "refresh_token": "rt-stale",
                        "expires_in": 3600,
                    }),
                )
            }
            ("POST", "/auth/oauth2/revoke") => MockReply::json(200, serde_json::json!({})),
            _ => MockReply::json(404, serde_json::json!({})),
        }
    })
    .await;

    let paths = fixture_paths("device-race");
    set_base_url(&paths, &base_url).await.unwrap();
    device_start(&paths).await.unwrap();

    let poll_paths = paths.clone();
    let poll_handle = tokio::spawn(async move { device_poll(&poll_paths).await });
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    crate::set_api_key(&paths, "fk_key_winner_secret_12345")
        .await
        .unwrap();

    let poll_err = poll_handle.await.unwrap().unwrap_err();
    assert_eq!(crate::code_of(&poll_err), "freekeybox_no_pending_device");

    let final_status = status(&paths, true).await.unwrap();
    assert_eq!(final_status.auth_mode, AuthMode::ApiKey);
    assert_eq!(final_status.api_key_prefix.as_deref(), Some("fk_key_winne"));
}

#[tokio::test]
async fn rejects_disabled_device_flow_and_cross_origin_verification_uri() {
    let disabled_url = spawn_server(|req| {
        let origin = format!("http://{}", req.headers.get("host").unwrap());
        if req.path == "/.well-known/oauth-authorization-server/auth" {
            MockReply::json(
                200,
                serde_json::json!({
                    "issuer": format!("{origin}/auth"),
                    "token_endpoint": format!("{origin}/auth/oauth2/token"),
                    "grant_types_supported": ["authorization_code", "refresh_token"],
                }),
            )
        } else {
            MockReply::json(404, serde_json::json!({ "error": "not_found" }))
        }
    })
    .await;

    let paths = fixture_paths("device-disabled");
    set_base_url(&paths, &disabled_url).await.unwrap();
    let err = device_start(&paths).await.unwrap_err();
    assert_eq!(crate::code_of(&err), "freekeybox_device_flow_disabled");

    let phishing_url = spawn_server(|req| {
        let origin = format!("http://{}", req.headers.get("host").unwrap());
        match req.path.as_str() {
            "/.well-known/oauth-authorization-server/auth" => MockReply::json(
                200,
                serde_json::json!({
                    "issuer": format!("{origin}/auth"),
                    "device_authorization_endpoint": format!("{origin}/auth/device/code"),
                    "token_endpoint": format!("{origin}/auth/oauth2/token"),
                }),
            ),
            "/auth/device/code" => MockReply::json(
                200,
                serde_json::json!({
                    "device_code": "dev-phish",
                    "user_code": "EVIL-1234",
                    "verification_uri": "https://evil.example/phish",
                    "verification_uri_complete": "https://evil.example/phish?user_code=EVIL-1234",
                    "expires_in": 600,
                    "interval": 5,
                }),
            ),
            _ => MockReply::json(404, serde_json::json!({})),
        }
    })
    .await;
    set_base_url(&paths, &phishing_url).await.unwrap();
    let err = device_start(&paths).await.unwrap_err();
    assert_eq!(crate::code_of(&err), "freekeybox_invalid_endpoint");
}

#[tokio::test]
async fn handles_required_registration_gate_and_expired_refresh_grant() {
    let base_url = spawn_server(|req| {
        let origin = format!("http://{}", req.headers.get("host").unwrap());
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/.well-known/oauth-authorization-server/auth") => MockReply::json(
                200,
                serde_json::json!({
                    "issuer": format!("{origin}/auth"),
                    "device_authorization_endpoint": format!("{origin}/auth/device/code"),
                    "token_endpoint": format!("{origin}/auth/oauth2/token"),
                }),
            ),
            ("POST", "/auth/device/code") => MockReply::json(
                200,
                serde_json::json!({
                    "device_code": "dev-gate",
                    "user_code": "GATE-1234",
                    "verification_uri": format!("{origin}/client/device"),
                    "expires_in": 600,
                    "interval": 2,
                }),
            ),
            ("POST", "/auth/oauth2/token") => {
                let body = String::from_utf8_lossy(&req.body);
                if body.contains("grant_type=refresh_token") {
                    MockReply::json(400, serde_json::json!({ "error": "invalid_grant" }))
                } else if body.contains("device_code=dev-denied") {
                    MockReply::json(400, serde_json::json!({ "error": "access_denied" }))
                } else {
                    MockReply::json(
                        200,
                        serde_json::json!({
                            "access_token": "at-gated",
                            "refresh_token": "rt-dead",
                            "expires_in": 3600,
                        }),
                    )
                }
            }
            ("POST", "/rpc/freekeybox.client_auth.v1.SessionService/GetCurrentSession") => {
                if req.headers.get("authorization").map(String::as_str) == Some("Bearer at-gated") {
                    MockReply::proto(&GetCurrentSessionResponse {
                        account: Some(Account {
                            id: "acc-gate".into(),
                            name: "Gate User".into(),
                            email: "gate@example.com".into(),
                            roles: vec![],
                            administrator: false,
                        }),
                        session: None,
                    })
                } else {
                    MockReply::json(401, serde_json::json!({ "code": "unauthenticated" }))
                }
            }
            (
                "POST",
                "/rpc/freekeybox.entitlements.v1.RegistrationService/GetRegistrationStatus",
            ) => {
                if req.headers.get("authorization").map(String::as_str) == Some("Bearer at-gated") {
                    MockReply::proto(&GetRegistrationStatusResponse {
                        policy: RegistrationPolicy::Required as i32,
                        pending: true,
                    })
                } else {
                    MockReply::json(401, serde_json::json!({ "code": "unauthenticated" }))
                }
            }
            _ => panic!(
                "unexpected call under required registration gate: {}",
                req.path
            ),
        }
    })
    .await;

    let paths = fixture_paths("gate-and-expire");
    set_base_url(&paths, &base_url).await.unwrap();
    device_start(&paths).await.unwrap();
    assert!(matches!(
        device_poll(&paths).await.unwrap().state,
        DevicePollState::Authorized
    ));

    // Must not call GetKeyboxAccess/GetQuota/ListOwnSubscriptions while held at required gate.
    let gated = status(&paths, false).await.unwrap();
    assert_eq!(gated.registration.as_ref().unwrap().policy, "required");
    assert!(gated.registration.as_ref().unwrap().pending);
    assert!(gated.access.is_none());

    // Client-side character bounds reject oversized card codes / order numbers before RPC.
    assert_eq!(
        crate::code_of(&redeem_card(&paths, &"测".repeat(513)).await.unwrap_err()),
        "freekeybox_invalid_input"
    );
    assert_eq!(
        crate::code_of(&claim_order(&paths, &"测".repeat(65)).await.unwrap_err()),
        "freekeybox_invalid_input"
    );

    // Expire the access token so refresh runs and receives `invalid_grant`.
    let mut secrets = crate::store::load_secrets(&paths).unwrap();
    secrets.access_token = Some("at-revoked".into());
    crate::store::save_secrets(&paths, &secrets).unwrap();

    let expired = status(&paths, false).await.unwrap();
    assert_eq!(expired.auth_mode, AuthMode::None);
    assert_eq!(
        expired.remote_error_code.as_deref(),
        Some("freekeybox_token_expired")
    );
}

#[tokio::test]
async fn expired_local_pending_device_returns_expired_and_cleans_disk() {
    let paths = fixture_paths("local-device-expired");
    let mut secrets = crate::store::SecretState::default();
    secrets.pending_device = Some(crate::store::PendingDeviceFlow {
        device_code: "dev-old".into(),
        user_code: "OLD1-2345".into(),
        verification_uri: "https://keybox.eltavine.com/client/device".into(),
        verification_uri_complete: "https://keybox.eltavine.com/client/device?user_code=OLD1-2345"
            .into(),
        expires_at_unix: 1,
        interval_seconds: 5,
        token_endpoint: "https://keybox.eltavine.com/auth/oauth2/token".into(),
        revocation_endpoint: None,
    });
    crate::store::save_secrets(&paths, &secrets).unwrap();

    // `status` hides expired pending device, while `device_poll` reports `expired` and cleans disk.
    assert!(status(&paths, true).await.unwrap().pending_device.is_none());
    let poll = device_poll(&paths).await.unwrap();
    assert!(matches!(poll.state, DevicePollState::Expired));
    assert!(
        crate::store::load_secrets(&paths)
            .unwrap()
            .pending_device
            .is_none()
    );

    // Async `device_cancel` clears an active pending device flow cleanly.
    secrets.pending_device.as_mut().unwrap().expires_at_unix = u64::MAX / 2;
    crate::store::save_secrets(&paths, &secrets).unwrap();
    crate::device_cancel(&paths).await.unwrap();
    assert!(
        crate::store::load_secrets(&paths)
            .unwrap()
            .pending_device
            .is_none()
    );

    // Corrupted secrets TOML surfaces a recoverable status view and heals via `logout`.
    std::fs::write(crate::store::secrets_path(&paths), b"not = [valid toml").unwrap();
    let corrupt_view = status(&paths, true).await.unwrap();
    assert_eq!(corrupt_view.auth_mode, AuthMode::None);
    assert_eq!(
        corrupt_view.remote_error_code.as_deref(),
        Some("freekeybox_unauthenticated")
    );
    let recovered = crate::logout(&paths).await.unwrap();
    assert_eq!(recovered.auth_mode, AuthMode::None);
    assert!(
        crate::store::load_secrets(&paths)
            .unwrap()
            .api_key
            .is_none()
    );

    // Missing secrets file when config says `api_key` reconciles to signed-out status.
    crate::set_api_key(&paths, "fk_key_deleted_secret_12345")
        .await
        .unwrap();
    std::fs::remove_file(crate::store::secrets_path(&paths)).unwrap();
    let missing_view = status(&paths, true).await.unwrap();
    assert_eq!(missing_view.auth_mode, AuthMode::None);
    assert_eq!(
        missing_view.remote_error_code.as_deref(),
        Some("freekeybox_not_signed_in")
    );
}

#[tokio::test]
async fn enforces_streaming_chunked_limit_and_multi_header_repr_digest() {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    // 1. Multi-header Repr-Digest (RFC 9110 §5.3) and non-XML rejection.
    let xml = "<AndroidAttestation><NumberOfKeyboxes>1</NumberOfKeyboxes></AndroidAttestation>";
    let base_url = spawn_server(move |req| {
        let auth = req.headers.get("authorization").map(String::as_str);
        if auth == Some("Bearer fk_key_plain_text_12345") {
            MockReply {
                status: 200,
                content_type: "text/plain".into(),
                headers: Vec::new(),
                body: b"not xml at all".to_vec(),
            }
        } else {
            let bytes = xml.as_bytes().to_vec();
            MockReply {
                status: 200,
                content_type: "application/xml".into(),
                headers: vec![
                    ("Repr-Digest".into(), "sha-512=:AAAA:".into()),
                    ("Repr-Digest".into(), sha256_repr_digest(&bytes)),
                ],
                body: bytes,
            }
        }
    })
    .await;

    let paths = fixture_paths("multi-digest");
    set_base_url(&paths, &base_url).await.unwrap();
    crate::set_api_key(&paths, "fk_key_multi_digest_12345")
        .await
        .unwrap();
    let ok = crate::download_keybox(&paths).await.unwrap();
    assert_eq!(ok.xml, xml);

    crate::set_api_key(&paths, "fk_key_plain_text_12345")
        .await
        .unwrap();
    let plain_err = crate::download_keybox(&paths).await.unwrap_err();
    assert_eq!(crate::code_of(&plain_err), "freekeybox_network_error");
    assert!(plain_err.to_string().contains("not XML"));

    // 2. Oversized chunked response without Content-Length is aborted during streaming.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        if let Ok((mut stream, _)) = listener.accept().await {
            let mut req_buf = [0u8; 1024];
            let _ = stream.read(&mut req_buf).await;
            let head = "HTTP/1.1 200 OK\r\nContent-Type: application/xml\r\nTransfer-Encoding: chunked\r\n\r\n";
            let _ = stream.write_all(head.as_bytes()).await;
            let chunk = vec![b'A'; 64 * 1024];
            let chunk_header = format!("{:x}\r\n", chunk.len());
            for _ in 0..20 {
                if stream.write_all(chunk_header.as_bytes()).await.is_err()
                    || stream.write_all(&chunk).await.is_err()
                    || stream.write_all(b"\r\n").await.is_err()
                {
                    break;
                }
            }
            let _ = stream.write_all(b"0\r\n\r\n").await;
        }
    });

    set_base_url(&paths, &format!("http://127.0.0.1:{port}"))
        .await
        .unwrap();
    crate::set_api_key(&paths, "fk_key_chunked_big_12345")
        .await
        .unwrap();
    let chunk_err = crate::download_keybox(&paths).await.unwrap_err();
    assert_eq!(crate::code_of(&chunk_err), "freekeybox_network_error");
    assert!(chunk_err.to_string().contains("exceeds"));

    // 3. Sub-second RetryInfo rounds up to 1s.
    let subsec = RetryInfo {
        retry_delay: Some(prost_types::Duration {
            seconds: 0,
            nanos: 500_000_000,
        }),
    };
    let subsec_body = serde_json::to_vec(&serde_json::json!({
        "code": "unavailable",
        "message": "Busy",
        "details": [{
            "type": "google.rpc.RetryInfo",
            "value": Base64Unpadded::encode_string(&subsec.encode_to_vec()),
        }]
    }))
    .unwrap();
    assert!(
        error::from_connect_error(503, &subsec_body, None)
            .to_string()
            .contains("retry after 1s")
    );
}
