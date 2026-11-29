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

#[test]
fn fine_grained_options_and_overrides_apply_and_validate() {
    use crate::{DeriveOptions, IdentityOverrides, derive_with_options};

    let mut options = DeriveOptions::all_enabled();
    options.tac = Some("35998877".into());
    options.mcc_mnc = Some("46000".into());
    options.webview_full_version = Some("142.0.7400.12".into());
    options.spoof_vulkan = false;
    options.spoof_firebase_id = false;
    options.overrides = IdentityOverrides {
        serial: Some("PIXEL9PRO12345".into()),
        imei: Some("490154203237518".into()),
        mac: Some("02:AA:BB:CC:DD:EE".into()),
        advertising_id: Some("12345678-1234-4123-8123-123456789ABC".into()),
        ..IdentityOverrides::default()
    };

    let plan = derive_with_options(
        SEED,
        "google|pixel 7|panther|panther",
        "com.example.app",
        0,
        Family::Pixel,
        device(),
        &options,
    )
    .expect("valid custom options");

    assert_eq!(plan.serial, "PIXEL9PRO12345");
    assert_eq!(plan.tac, "35998877");
    assert_eq!(plan.imei[0], "490154203237518");
    assert!(plan.imei[1].starts_with("35998877") && luhn_valid(&plan.imei[1]));
    assert!(plan.imsi[0].starts_with("46000") && plan.imsi[0].len() == 15);
    assert_eq!(plan.mac, "02:aa:bb:cc:dd:ee");
    assert_eq!(plan.advertising_id, "12345678-1234-4123-8123-123456789abc");
    assert_eq!(plan.firebase_id, "");
    assert_eq!(plan.vulkan_device_uuid, "");
    assert_eq!(plan.webview_full_version, "142.0.7400.12");
    assert!(plan.webview_user_agent.contains("Chrome/142.0.7400.12"));

    // Invalid overrides are rejected explicitly.
    let mut bad = DeriveOptions::all_enabled();
    bad.overrides.imei = Some("490154203237519".into()); // bad Luhn
    assert!(derive_with_options(SEED, "p", "a", 0, Family::Pixel, device(), &bad).is_err());

    bad = DeriveOptions::all_enabled();
    bad.overrides.mac = Some("invalid-mac".into());
    assert!(derive_with_options(SEED, "p", "a", 0, Family::Pixel, device(), &bad).is_err());

    bad = DeriveOptions::all_enabled();
    bad.tac = Some("123".into());
    assert!(derive_with_options(SEED, "p", "a", 0, Family::Pixel, device(), &bad).is_err());

    // Sentinel/placeholder/multicast values are rejected.
    for mut invalid in [
        {
            let mut o = DeriveOptions::all_enabled();
            o.overrides.serial = Some("unknown".into());
            o
        },
        {
            let mut o = DeriveOptions::all_enabled();
            o.overrides.mac = Some("00:00:00:00:00:00".into());
            o
        },
        {
            let mut o = DeriveOptions::all_enabled();
            o.overrides.mac = Some("01:aa:bb:cc:dd:ee".into()); // multicast
            o
        },
        {
            let mut o = DeriveOptions::all_enabled();
            o.overrides.advertising_id = Some("00000000-0000-0000-0000-000000000000".into());
            o
        },
        {
            let mut o = DeriveOptions::all_enabled();
            o.overrides.media_drm = Some("00".repeat(32));
            o
        },
    ] {
        invalid.overrides.imei2 = None;
        assert!(derive_with_options(SEED, "p", "a", 0, Family::Pixel, device(), &invalid).is_err());
    }

    // Disabling WebView clears UA and all metadata fields together.
    let mut no_wv = DeriveOptions::all_enabled();
    no_wv.spoof_webview = false;
    let wv_plan = derive_with_options(SEED, "p", "a", 0, Family::Pixel, device(), &no_wv).unwrap();
    assert_eq!(wv_plan.webview_user_agent, "");
    assert_eq!(wv_plan.webview_model, "");
    assert_eq!(wv_plan.webview_platform_version, "");
    assert_eq!(wv_plan.webview_full_version, "");
    assert!(!wv_plan.preserve_webview_version);
}

#[test]
fn gsf_device_name_boot_and_carrier_preservation_follow_scope() {
    use crate::{DeriveOptions, derive_with_options, suggested_tac};

    let base = plan();
    assert_eq!(base.gsf_id.len(), 19);
    assert!(base.gsf_id.parse::<i64>().is_ok_and(|v| v > 0));
    assert_eq!(base.device_name, "Pixel 7");
    assert!((3..=48).contains(&base.boot_count));
    assert_eq!(base.boot_id.len(), 36);
    assert!(base.preserve_carrier_prefix);
    assert!(base.preserve_webview_version);
    assert!(base.spoof_native_drm);

    // GSF ID is per Android user (shared across packages of the same user).
    let other_pkg = derive(
        SEED,
        "google|pixel 7|panther|panther",
        "com.example.other",
        0,
        Family::Pixel,
        device(),
    )
    .unwrap();
    assert_eq!(base.gsf_id, other_pkg.gsf_id);
    assert_eq!(base.boot_count, other_pkg.boot_count);
    assert_eq!(base.boot_id, other_pkg.boot_id);

    let other_user = derive(
        SEED,
        "google|pixel 7|panther|panther",
        "com.example.app",
        10,
        Family::Pixel,
        device(),
    )
    .unwrap();
    assert_ne!(base.gsf_id, other_user.gsf_id);
    assert_eq!(base.boot_count, other_user.boot_count);

    // Explicit carrier/WebView overrides disable host-prefix preservation.
    let mut custom = DeriveOptions::all_enabled();
    custom.mcc_mnc = Some("46000".into());
    custom.webview_full_version = Some("141.0.7390.10".into());
    custom.spoof_native_drm = false;
    custom.spoof_boot_count = false;
    custom.overrides.gsf_id = Some("3892817462819273612".into());
    custom.overrides.device_name = Some("Pixel 9 Pro".into());
    let plan = derive_with_options(SEED, "p", "a", 0, Family::Pixel, device(), &custom).unwrap();
    assert!(!plan.preserve_carrier_prefix);
    assert!(!plan.preserve_webview_version);
    assert!(!plan.spoof_native_drm);
    assert_eq!(plan.boot_count, 0);
    assert_eq!(plan.gsf_id, "3892817462819273612");
    assert_eq!(plan.device_name, "Pixel 9 Pro");

    // Brand-aware TAC suggestions return valid 8-digit OEM TACs.
    assert_eq!(suggested_tac(Some("google"), Some("Pixel 9")), "35444980");
    assert_eq!(suggested_tac(Some("samsung"), Some("SM-S928B")), "35280911");
    assert_eq!(
        suggested_tac(Some("Xiaomi"), Some("24031PN0DC")),
        "86822706"
    );
    assert_eq!(suggested_tac(Some("OnePlus"), Some("CPH2581")), "86971806");
    assert_eq!(suggested_tac(Some("unknown"), None), "35391805");
}
