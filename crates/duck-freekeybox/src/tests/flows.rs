use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

use prost::Message as _;
use prost_types::Timestamp;

use crate::{
    AuthMode, DevicePollState, FreeKeyboxError, assign_profile, claim_order, device_poll,
    device_start, download_keybox, logout,
    proto::freekeybox::{
        afdian::v1::{ClaimOrderRequest, ClaimOrderResponse},
        client_auth::v1::{Account, CurrentSession, GetCurrentSessionResponse},
        entitlements::v1::{
            GetQuotaResponse, GetRegistrationStatusResponse, ListOwnSubscriptionsResponse,
            OwnSubscription, QuotaSummary, RedeemCardKeyRequest, RedeemCardKeyResponse,
            RegistrationPolicy, SkipRegistrationResponse, SubscriptionStatus,
        },
        inventory::v1::{
            AssignProfileResponse, GetKeyboxAccessResponse, KeyboxAccess, ServiceState,
        },
    },
    redeem_card, set_api_key, set_base_url, skip_registration, status,
    store::secrets_path,
};

use super::{MockReply, fixture_paths, sha256_repr_digest, spawn_server};

#[tokio::test]
async fn api_key_downloads_keybox_and_checks_digest() {
    let xml = "<AndroidAttestation><NumberOfKeyboxes>1</NumberOfKeyboxes></AndroidAttestation>";
    let base_url = spawn_server(move |req| {
        assert_eq!(req.method, "POST");
        assert_eq!(req.path, "/api/v1/paid/keybox");
        assert!(req.headers.contains_key("x-request-id"));
        let auth = req
            .headers
            .get("authorization")
            .cloned()
            .unwrap_or_default();
        if auth == "Bearer fk_key_valid_secret_12345" {
            let bytes = xml.as_bytes().to_vec();
            MockReply {
                status: 200,
                content_type: "application/xml; charset=utf-8".into(),
                headers: vec![
                    ("Repr-Digest".into(), sha256_repr_digest(&bytes)),
                    ("X-Keybox-Cached".into(), "false".into()),
                    ("X-Quota-Remaining".into(), "4".into()),
                ],
                body: bytes,
            }
        } else {
            MockReply::json(
                402,
                serde_json::json!({
                    "type": "tag:eltavine.com,2026:freekeybox:problem:quota_exhausted",
                    "title": "No Keybox uses remain.",
                    "status": 402,
                    "code": "quota_exhausted",
                }),
            )
        }
    })
    .await;

    let paths = fixture_paths("api-key");
    set_base_url(&paths, &base_url).await.unwrap();
    let state = set_api_key(&paths, "fk_key_valid_secret_12345")
        .await
        .unwrap();
    assert_eq!(state.auth_mode, AuthMode::ApiKey);
    assert_eq!(state.api_key_prefix.as_deref(), Some("fk_key_valid"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(secrets_path(&paths))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    let downloaded = download_keybox(&paths).await.unwrap();
    assert_eq!(downloaded.xml, xml);
    assert!(!downloaded.cached);
    assert_eq!(downloaded.quota_remaining, Some(4));

    set_api_key(&paths, "fk_key_empty_quota_12345")
        .await
        .unwrap();
    let err = download_keybox(&paths).await.unwrap_err();
    assert_eq!(crate::code_of(&err), "freekeybox_quota_exhausted");

    let cleared = logout(&paths).await.unwrap();
    assert_eq!(cleared.auth_mode, AuthMode::None);
}

#[tokio::test]
async fn oauth_device_flow_single_refresh_rotation_and_entitlements_round_trip() {
    let poll_calls = Arc::new(AtomicU32::new(0));
    let refresh_calls = Arc::new(AtomicU32::new(0));
    let revoke_calls = Arc::new(AtomicU32::new(0));
    let poll_srv = Arc::clone(&poll_calls);
    let refresh_srv = Arc::clone(&refresh_calls);
    let revoke_srv = Arc::clone(&revoke_calls);
    let xml = "<AndroidAttestation><NumberOfKeyboxes>1</NumberOfKeyboxes></AndroidAttestation>";

    let base_url = spawn_server(move |req| {
        let host = req.headers.get("host").cloned().unwrap_or_default();
        let origin = format!("http://{host}");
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
                    "device_code": "dev-secret-1",
                    "user_code": "ABCD-EFGH",
                    "verification_uri": format!("{origin}/client/device"),
                    "verification_uri_complete": format!("{origin}/client/device?user_code=ABCD-EFGH"),
                    "expires_in": 600,
                    "interval": 2,
                }),
            ),
            ("POST", "/auth/oauth2/token") => {
                let body = String::from_utf8_lossy(&req.body);
                if body.contains("grant_type=refresh_token") {
                    assert!(body.contains("refresh_token=rt-1"));
                    refresh_srv.fetch_add(1, Ordering::SeqCst);
                    MockReply::json(
                        200,
                        serde_json::json!({
                            "access_token": "at-2",
                            "refresh_token": "rt-2",
                            "token_type": "Bearer",
                            "expires_in": 3600,
                            "scope": "offline_access",
                        }),
                    )
                } else {
                    match poll_srv.fetch_add(1, Ordering::SeqCst) {
                        0 => MockReply::json(400, serde_json::json!({ "error": "authorization_pending" })),
                        1 => MockReply::json(400, serde_json::json!({ "error": "slow_down" })),
                        2 => MockReply {
                            status: 429,
                            content_type: "application/json".into(),
                            headers: vec![("Retry-After".into(), "9".into())],
                            body: b"{}".to_vec(),
                        },
                        _ => MockReply::json(
                            200,
                            serde_json::json!({
                                "access_token": "at-1",
                                "refresh_token": "rt-1",
                                "token_type": "Bearer",
                                "expires_in": 3600,
                                "scope": "offline_access",
                            }),
                        ),
                    }
                }
            }
            ("POST", "/auth/oauth2/revoke") => {
                revoke_srv.fetch_add(1, Ordering::SeqCst);
                MockReply::json(200, serde_json::json!({}))
            }
            ("POST", path) if path.starts_with("/rpc/") => {
                assert_eq!(
                    req.headers.get("connect-protocol-version").map(String::as_str),
                    Some("1")
                );
                assert!(req.headers.contains_key("x-request-id"));
                let auth = req.headers.get("authorization").map(String::as_str);
                if auth == Some("Bearer at-1") {
                    return MockReply::json(
                        401,
                        serde_json::json!({ "code": "unauthenticated", "message": "expired" }),
                    );
                }
                assert_eq!(auth, Some("Bearer at-2"));
                match path {
                    "/rpc/freekeybox.client_auth.v1.SessionService/GetCurrentSession" => {
                        MockReply::proto(&GetCurrentSessionResponse {
                            account: Some(Account {
                                id: "acc-1".into(),
                                name: "Duck User".into(),
                                email: "duck@example.com".into(),
                                roles: vec![],
                                administrator: false,
                            }),
                            session: Some(CurrentSession {
                                id: "sess-1".into(),
                                channel: 1,
                                device_id: "dev-1".into(),
                                client_id: "duck-toolbox".into(),
                                device_type: "app".into(),
                                client_name: "FreeKeybox".into(),
                                client_version: "0.2.2".into(),
                                access_expire_time: Some(Timestamp {
                                    seconds: 2_000_000_000,
                                    nanos: 0,
                                }),
                            }),
                        })
                    }
                    "/rpc/freekeybox.entitlements.v1.RegistrationService/GetRegistrationStatus" => {
                        MockReply::proto(&GetRegistrationStatusResponse {
                            policy: RegistrationPolicy::Optional as i32,
                            pending: false,
                        })
                    }
                    "/rpc/freekeybox.entitlements.v1.RegistrationService/SkipRegistration" => {
                        MockReply::proto(&SkipRegistrationResponse {})
                    }
                    "/rpc/freekeybox.inventory.v1.KeyboxService/GetKeyboxAccess" => {
                        MockReply::proto(&GetKeyboxAccessResponse {
                            access: Some(KeyboxAccess {
                                state: ServiceState::Ready as i32,
                                entitled: true,
                                subscription_start_time: None,
                                subscription_expire_time: None,
                                keybox_expire_time: Some(Timestamp {
                                    seconds: 1_800_000_000,
                                    nanos: 0,
                                }),
                                quota_remaining: 3,
                                uses_quota: true,
                            }),
                        })
                    }
                    "/rpc/freekeybox.inventory.v1.KeyboxService/AssignProfile" => {
                        MockReply::proto(&AssignProfileResponse {
                            access: Some(KeyboxAccess {
                                state: ServiceState::Ready as i32,
                                entitled: true,
                                subscription_start_time: None,
                                subscription_expire_time: None,
                                keybox_expire_time: None,
                                quota_remaining: 3,
                                uses_quota: true,
                            }),
                        })
                    }
                    "/rpc/freekeybox.entitlements.v1.QuotaService/GetQuota" => {
                        MockReply::proto(&GetQuotaResponse {
                            balance: Some(QuotaSummary {
                                remaining: 3,
                                granted: 5,
                                used: 2,
                                next_expire_time: None,
                            }),
                        })
                    }
                    "/rpc/freekeybox.entitlements.v1.SubscriptionService/ListOwnSubscriptions" => {
                        MockReply::proto(&ListOwnSubscriptionsResponse {
                            subscriptions: vec![OwnSubscription {
                                id: "sub-1".into(),
                                plan_name: "Pro".into(),
                                status: SubscriptionStatus::Expired as i32,
                                start_time: Some(Timestamp {
                                    seconds: 1_700_000_000,
                                    nanos: 0,
                                }),
                                expire_time: Some(Timestamp {
                                    seconds: 1_710_000_000,
                                    nanos: 0,
                                }),
                            }],
                        })
                    }
                    "/rpc/freekeybox.entitlements.v1.SubscriptionService/RedeemCardKey" => {
                        let decoded = RedeemCardKeyRequest::decode(req.body.as_slice()).unwrap();
                        assert_eq!(decoded.code, "CARD-123");
                        MockReply::proto(&RedeemCardKeyResponse {
                            subscription: None,
                            uses_granted: 5,
                            plan_name: "5 Uses Pack".into(),
                        })
                    }
                    "/rpc/freekeybox.afdian.v1.OrderClaimService/ClaimOrder" => {
                        let decoded = ClaimOrderRequest::decode(req.body.as_slice()).unwrap();
                        assert_eq!(decoded.order_number, "202611270001");
                        MockReply::proto(&ClaimOrderResponse {
                            order_number: decoded.order_number,
                            subscription_id: String::new(),
                            plan_name: "10 Uses Pack".into(),
                            start_time: None,
                            expire_time: None,
                            uses_granted: 10,
                        })
                    }
                    _ => MockReply::json(404, serde_json::json!({ "code": "not_found" })),
                }
            }
            ("POST", "/api/v1/paid/keybox") => {
                assert_eq!(
                    req.headers.get("authorization").map(String::as_str),
                    Some("Bearer at-2")
                );
                let bytes = xml.as_bytes().to_vec();
                MockReply {
                    status: 200,
                    content_type: "application/xml; charset=utf-8".into(),
                    headers: vec![
                        ("Repr-Digest".into(), sha256_repr_digest(&bytes)),
                        ("X-Keybox-Cached".into(), "true".into()),
                        ("X-Quota-Remaining".into(), "3".into()),
                    ],
                    body: bytes,
                }
            }
            _ => MockReply::json(404, serde_json::json!({ "error": "not_found" })),
        }
    })
    .await;

    let paths = fixture_paths("oauth");
    set_base_url(&paths, &base_url).await.unwrap();

    let started = device_start(&paths).await.unwrap();
    assert_eq!(started.user_code, "ABCD-EFGH");

    assert!(matches!(
        device_poll(&paths).await.unwrap().state,
        DevicePollState::Pending
    ));
    let slow = device_poll(&paths).await.unwrap();
    assert!(matches!(slow.state, DevicePollState::SlowDown));
    assert_eq!(slow.interval_seconds, Some(7));
    let throttled = device_poll(&paths).await.unwrap();
    assert!(matches!(throttled.state, DevicePollState::SlowDown));
    assert_eq!(throttled.interval_seconds, Some(9));
    assert!(matches!(
        device_poll(&paths).await.unwrap().state,
        DevicePollState::Authorized
    ));

    // Concurrent `try_join!` RPCs both hit 401 for `at-1`, but refresh MUST run exactly once.
    let live = status(&paths, false).await.unwrap();
    assert_eq!(refresh_calls.load(Ordering::SeqCst), 1);
    assert_eq!(live.auth_mode, AuthMode::Oauth);
    assert_eq!(live.account.as_ref().unwrap().email, "duck@example.com");
    assert_eq!(live.access.as_ref().unwrap().state, "ready");
    assert!(live.access.as_ref().unwrap().uses_quota);
    assert_eq!(live.quota.as_ref().unwrap().remaining, 3);
    assert_eq!(live.subscriptions.len(), 1);

    let assigned = assign_profile(&paths).await.unwrap();
    assert_eq!(assigned.state, "ready");

    let skipped = skip_registration(&paths).await.unwrap();
    assert_eq!(skipped.auth_mode, AuthMode::Oauth);

    let redeemed = redeem_card(&paths, "  CARD-123  ").await.unwrap();
    assert_eq!(redeemed.uses_granted, 5);
    assert_eq!(redeemed.plan_name, "5 Uses Pack");

    let claimed = claim_order(&paths, " 202611270001 ").await.unwrap();
    assert_eq!(claimed.uses_granted, 10);

    let downloaded = download_keybox(&paths).await.unwrap();
    assert!(downloaded.cached);
    assert_eq!(downloaded.quota_remaining, Some(3));

    let after_logout = logout(&paths).await.unwrap();
    assert_eq!(after_logout.auth_mode, AuthMode::None);
    assert_eq!(revoke_calls.load(Ordering::SeqCst), 2);
    assert!(matches!(
        download_keybox(&paths)
            .await
            .unwrap_err()
            .downcast_ref::<FreeKeyboxError>(),
        Some(FreeKeyboxError::NotSignedIn)
    ));
}

#[tokio::test]
async fn two_phase_reserve_confirm_and_release_flow() {
    let xml = b"<?xml version=\"1.0\"?><AndroidAttestation><NumberOfKeyboxes>1</NumberOfKeyboxes><Keybox DeviceID=\"duck-kb-fresh\"/></AndroidAttestation>".to_vec();
    let digest = sha256_repr_digest(&xml);
    let xml_for_server = xml.clone();
    let digest_for_server = digest.clone();

    let base_url = spawn_server(move |req| {
        assert_eq!(
            req.headers.get("authorization").map(String::as_str),
            Some("Bearer fk_key_two_phase_secret")
        );
        match (req.method.as_str(), req.path.as_str()) {
            ("POST", "/api/v1/paid/keybox/reserve") => MockReply::json(
                201,
                serde_json::json!({
                    "reservationId": "res-001",
                    "expiresAt": 1_800_000_600_000u64,
                    "keyboxExpiresAt": 1_900_000_000_000u64,
                    "quotaRemaining": 9
                }),
            ),
            ("POST", "/api/v1/paid/keybox/confirm") => {
                let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
                assert_eq!(body["reservationId"], "res-001");
                MockReply {
                    status: 200,
                    content_type: "application/xml; charset=utf-8".into(),
                    headers: vec![
                        ("Repr-Digest".into(), digest_for_server.clone()),
                        ("X-Keybox-Cached".into(), "false".into()),
                        ("X-Quota-Remaining".into(), "9".into()),
                        ("X-Keybox-Reservation-Id".into(), "res-001".into()),
                    ],
                    body: xml_for_server.clone(),
                }
            }
            ("POST", "/api/v1/paid/keybox/release") => {
                let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
                assert_eq!(body["reservationId"], "res-002");
                MockReply::json(
                    200,
                    serde_json::json!({
                        "released": true,
                        "quotaRemaining": 10
                    }),
                )
            }
            other => panic!("unexpected request: {other:?}"),
        }
    })
    .await;

    let paths = fixture_paths("two-phase");
    set_base_url(&paths, &base_url).await.unwrap();
    set_api_key(&paths, "fk_key_two_phase_secret")
        .await
        .unwrap();

    let reserved = crate::reserve_keybox(&paths).await.unwrap();
    assert_eq!(reserved.reservation_id, "res-001");
    assert_eq!(reserved.expires_at_unix, 1_800_000_600);
    assert_eq!(reserved.keybox_expires_at_unix, 1_900_000_000);
    assert_eq!(reserved.quota_remaining, 9);

    let confirmed = crate::confirm_keybox(&paths, " res-001 ").await.unwrap();
    assert!(!confirmed.cached);
    assert_eq!(confirmed.quota_remaining, Some(9));
    assert_eq!(confirmed.xml.as_bytes(), xml.as_slice());

    let released = crate::release_keybox(&paths, "res-002").await.unwrap();
    assert!(released.released);
    assert_eq!(released.quota_remaining, 10);

    let empty_confirm = crate::confirm_keybox(&paths, "   ").await.unwrap_err();
    assert!(matches!(
        empty_confirm.downcast_ref::<FreeKeyboxError>(),
        Some(FreeKeyboxError::InvalidInput(_))
    ));
}
