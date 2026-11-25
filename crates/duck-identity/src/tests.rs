use crate::derive::{DeviceInfo, Family, derive, ssaid};
use crate::format::{luhn_check_digit, luhn_valid};
use crate::{CONTRACT, IdentityPlan};

const SEED: &str = "1111111111111111111111111111111111111111111111111111111111111111";

fn device() -> DeviceInfo<'static> {
    DeviceInfo {
        model: "Pixel 7",
        build_id: "CP4A.261105.040.A1",
        android_version: "17",
    }
}

fn plan() -> IdentityPlan {
    derive(
        SEED,
        "google|pixel 7|panther|panther",
        "com.example.app",
        0,
        Family::Pixel,
        device(),
    )
    .expect("valid plan")
}

#[test]
fn derivation_is_stable_and_domain_separated() {
    let first = plan();
    let second = plan();
    assert_eq!(first, second);
    assert_eq!(first.version, CONTRACT);

    let other_profile = derive(
        SEED,
        "google|pixel 8|shiba|shiba",
        "com.example.app",
        0,
        Family::Pixel,
        device(),
    )
    .expect("valid plan");
    assert_ne!(first.ssaid_key, other_profile.ssaid_key);
    assert_ne!(first.serial, other_profile.serial);
    assert_ne!(first.imei, other_profile.imei);

    let other_user = derive(
        SEED,
        "google|pixel 7|panther|panther",
        "com.example.app",
        10,
        Family::Pixel,
        device(),
    )
    .expect("valid plan");
    assert_ne!(first.ssaid_key, other_user.ssaid_key);
    // Hardware identifiers are device-wide and must not change with the user.
    assert_eq!(first.imei, other_user.imei);
    assert_eq!(first.meid, other_user.meid);
    assert_eq!(first.serial, other_user.serial);
    // DRM identities are observed per Android user, so they must not repeat.
    assert_ne!(first.media_drm, other_user.media_drm);

    let other_package = derive(
        SEED,
        "google|pixel 7|panther|panther",
        "com.example.other",
        0,
        Family::Pixel,
        device(),
    )
    .expect("valid plan");
    assert_eq!(first.ssaid_key, other_package.ssaid_key);
    assert_ne!(first.media_drm, other_package.media_drm);
    assert_ne!(first.advertising_id, other_package.advertising_id);
    assert_eq!(first.mac, other_package.mac);
    assert_eq!(first.vulkan_device_uuid, other_package.vulkan_device_uuid);
    assert_ne!(first.sensor_key, other_package.sensor_key);
    assert_eq!(first.storage_key, other_package.storage_key);
    assert_eq!(first.eid, other_package.eid);
    assert_ne!(first.firebase_id, other_package.firebase_id);
    assert_ne!(first.media_store_key, other_package.media_store_key);
    assert_eq!(
        first.media_store_generation,
        other_package.media_store_generation
    );

    let other_seed = derive(
        &"22".repeat(32),
        "google|pixel 7|panther|panther",
        "com.example.app",
        0,
        Family::Pixel,
        device(),
    )
    .expect("valid plan");
    assert_ne!(first.ssaid_key, other_seed.ssaid_key);
}

#[test]
fn identifiers_follow_platform_formats() {
    let plan = plan();
    assert_eq!(plan.ssaid_key.len(), 64);
    assert!(
        plan.ssaid_key
            .chars()
            .all(|value| value.is_ascii_hexdigit())
    );
    assert_eq!(plan.serial.len(), 14);
    assert!(
        plan.serial
            .starts_with(|value: char| value.is_ascii_digit())
    );
    assert!(
        plan.serial
            .chars()
            .all(|value| value.is_ascii_uppercase() || value.is_ascii_digit())
    );

    assert_eq!(plan.imei.len(), 2);
    for imei in &plan.imei {
        assert_eq!(imei.len(), 15);
        assert!(imei.starts_with("35444980"));
        assert!(imei.bytes().all(|value| value.is_ascii_digit()));
        assert!(luhn_valid(imei));
        assert_eq!(luhn_check_digit(&imei[..14]).to_string(), &imei[14..]);
    }
    assert_ne!(plan.imei[0], plan.imei[1]);

    for meid in &plan.meid {
        assert_eq!(meid.len(), 14);
        assert!(
            meid.chars()
                .all(|value| value.is_ascii_hexdigit() && !value.is_ascii_lowercase())
        );
    }
    for imsi in &plan.imsi {
        assert_eq!(imsi.len(), 15);
        assert!(imsi.starts_with("310260"));
    }
    for iccid in &plan.iccid {
        assert_eq!(iccid.len(), 20);
        assert!(iccid.starts_with("89"));
        assert!(luhn_valid(iccid));
    }

    assert_eq!(plan.media_drm.len(), 64);
    assert!(
        plan.media_drm
            .chars()
            .all(|value| value.is_ascii_hexdigit())
    );
    for value in [&plan.advertising_id, &plan.appset_id] {
        assert_eq!(value.len(), 36);
        assert_eq!(value.as_bytes()[14], b'4');
        assert!(matches!(value.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
    }
    assert_eq!(plan.tac, "35444980");
    assert_eq!(plan.package_name, "com.example.app");
    assert_eq!(plan.user_id, 0);

    // The additional fingerprint surfaces stay format-correct and scoped.
    assert_eq!(plan.firebase_id.len(), 22);
    assert!(
        plan.firebase_id
            .chars()
            .all(|value| value.is_ascii_alphanumeric() || value == '-' || value == '_')
    );
    assert_eq!(plan.mac.len(), 17);
    let first_mac_octet = u8::from_str_radix(&plan.mac[..2], 16).expect("MAC octet");
    assert_eq!(first_mac_octet & 0x03, 0x02);
    assert_eq!(plan.bluetooth_mac.len(), 17);
    assert_ne!(plan.mac, plan.bluetooth_mac);
    for key in [&plan.mac_key, &plan.sensor_key, &plan.storage_key] {
        assert_eq!(key.len(), 64);
        assert!(key.chars().all(|value| value.is_ascii_hexdigit()));
    }
    for uuid in [
        &plan.vulkan_device_uuid,
        &plan.vulkan_driver_uuid,
        &plan.vulkan_pipeline_uuid,
    ] {
        assert_eq!(uuid.len(), 32);
    }
    assert!(plan.webview_user_agent.contains("Android 17"));
    assert!(plan.webview_user_agent.contains("Pixel 7"));
    assert!(plan.webview_user_agent.contains("Build/CP4A.261105.040.A1"));
    assert_eq!(plan.webview_model, "Pixel 7");
    assert_eq!(plan.webview_platform_version, "17.0.0");
    assert_eq!(plan.webview_full_version, "140.0.7339.207");
    assert_eq!(plan.media_store_key.len(), 64);
    assert_eq!(plan.eid.len(), 32);
    assert!(plan.eid.chars().all(|value| value.is_ascii_digit()));
    assert!(plan.media_store_generation > 0);
}

#[test]
fn wire_formats_round_trip() {
    let plan = plan();
    let bytes = plan.to_bytes();
    assert_eq!(IdentityPlan::from_bytes(&bytes).expect("protobuf"), plan);
    let json = plan.to_json().expect("json");
    let parsed: IdentityPlan = serde_json::from_str(&json).expect("json parse");
    assert_eq!(parsed, plan);
}

#[test]
fn rejects_invalid_seeds() {
    for value in [
        "",
        "00",
        &"0".repeat(64),
        &"gg".repeat(32),
        &"11".repeat(31),
        &"11".repeat(33),
    ] {
        assert!(
            derive(
                value,
                "profile",
                "com.example.app",
                0,
                Family::Generic,
                device()
            )
            .is_err()
        );
    }
}

#[test]
fn family_only_changes_visible_number_ranges() {
    let pixel = derive(
        SEED,
        "profile",
        "com.example.app",
        0,
        Family::Pixel,
        device(),
    )
    .expect("pixel");
    let generic = derive(
        SEED,
        "profile",
        "com.example.app",
        0,
        Family::Generic,
        device(),
    )
    .expect("generic");
    assert_eq!(pixel.serial, generic.serial);
    assert_eq!(pixel.ssaid_key, generic.ssaid_key);
    assert_ne!(pixel.imei, generic.imei);
    assert_eq!(pixel.imei[0][..8], *"35444980");
    assert_eq!(generic.imei[0][..8], *"35391805");
    assert_eq!(Family::for_device(Some("google"), None), Family::Pixel);
    assert_eq!(Family::for_device(None, Some("Pixel 9")), Family::Pixel);
    assert_eq!(
        Family::for_device(Some("samsung"), Some("SM-S928B")),
        Family::Generic
    );
}

#[test]
fn luhn_helpers_match_known_values() {
    // 490154203237518 is a commonly published Luhn-valid sample.
    assert!(luhn_valid("490154203237518"));
    assert!(!luhn_valid("490154203237519"));
    assert_eq!(luhn_check_digit("49015420323751"), 8);
    assert!(!luhn_valid("12a4"));
}

#[test]
fn ssaid_matches_cross_language_contract() {
    let key = "22".repeat(32);
    assert_eq!(ssaid(&key, b"test").expect("ssaid"), "17173469606fbfe7");
    assert_eq!(ssaid(&key, &[]).expect("ssaid"), "a6079e86584f39a6");
}

#[test]
fn json_projection_keeps_the_java_contract_keys() {
    let value = serde_json::to_value(plan()).expect("json value");
    for key in [
        "version",
        "profile",
        "package_name",
        "user_id",
        "ssaid_key",
        "serial",
        "imei",
        "meid",
        "imsi",
        "iccid",
        "media_drm",
        "advertising_id",
        "appset_id",
        "tac",
    ] {
        assert!(value.get(key).is_some(), "missing {key}");
    }
    assert_eq!(value["imei"].as_array().map(Vec::len), Some(2));
    assert_eq!(value["media_drm"].as_str().map(str::len), Some(64));
}
