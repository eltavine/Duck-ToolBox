// SPDX-License-Identifier: GPL-3.0-only
// Modified 2026-11-28: non-mutating configuration consistency and 2026 Strong Integrity diagnostics.
use crate::config::{PATCH_MODE, SYSTEM_PATCH};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};

pub const BUILD_PROPERTIES: &[(&str, &str)] = &[
    ("BRAND", "ro.product.brand"),
    ("MANUFACTURER", "ro.product.manufacturer"),
    ("MODEL", "ro.product.model"),
    ("DEVICE", "ro.product.device"),
    ("PRODUCT", "ro.product.name"),
    ("FINGERPRINT", "ro.build.fingerprint"),
    ("ID", "ro.build.id"),
    ("RELEASE", "ro.build.version.release"),
    ("INCREMENTAL", "ro.build.version.incremental"),
    ("TYPE", "ro.build.type"),
    ("TAGS", "ro.build.tags"),
    ("SECURITY_PATCH", "ro.build.version.security_patch"),
    ("DEVICE_INITIAL_SDK_INT", "ro.product.first_api_level"),
];

// Match PropertyHook's exact-key precedence and ordered leading-* suffix rules.
fn property<'a>(entries: &'a BTreeMap<String, String>, name: &str) -> Option<(&'a str, &'a str)> {
    if name == SYSTEM_PATCH {
        match entries.get(PATCH_MODE).map(String::as_str) {
            Some("system") => return None,
            Some("build") => {
                return entries
                    .get("SECURITY_PATCH")
                    .filter(|value| !value.is_empty())
                    .map(|value| ("SECURITY_PATCH", value.as_str()));
            }
            _ => {}
        }
    }
    entries
        .get_key_value(name)
        .filter(|(_, value)| !value.is_empty())
        .or_else(|| {
            entries.iter().find(|(key, value)| {
                !value.is_empty()
                    && key
                        .strip_prefix('*')
                        .is_some_and(|suffix| name.ends_with(suffix))
            })
        })
        .map(|(key, value)| (key.as_str(), value.as_str()))
}

fn system_patch(entries: &BTreeMap<String, String>) -> Option<&str> {
    if entries.get(PATCH_MODE).is_some_and(|mode| mode == "system") {
        return None;
    }
    let build = (entries.get("spoofBuild").is_none_or(|v| v != "0"))
        .then(|| entries.get("SECURITY_PATCH").map(String::as_str))
        .flatten();
    let prop = (entries.get("spoofProps").is_none_or(|v| v != "0"))
        .then(|| property(entries, "ro.build.version.security_patch").map(|(_, value)| value))
        .flatten();
    if matches!((build, prop), (Some(a), Some(b)) if a != b) {
        return None;
    }
    build.or(prop).filter(|value| valid_patch_date(value))
}

const PARTITION_PATCH_PROPS: [&str; 3] = [
    "ro.vendor.build.security_patch",
    "ro.vendor.boot_security_patch",
    "ro.bootimage.build.version.security_patch",
];

fn partition_conflicts<'a>(entries: &'a BTreeMap<String, String>, date: &str) -> Vec<&'a str> {
    if entries.get("spoofProps").is_some_and(|value| value == "0") {
        return Vec::new();
    }
    // OMK and TEESimulator resolve vendor/boot patch properties independently from the system patch.
    PARTITION_PATCH_PROPS
        .into_iter()
        .filter_map(|name| property(entries, name))
        .filter(|(_, value)| *value != date)
        .map(|(key, _)| key)
        .collect()
}

pub fn suggested_patch(entries: &BTreeMap<String, String>) -> Option<&str> {
    system_patch(entries).filter(|date| partition_conflicts(entries, date).is_empty())
}

fn parse_patch_date(value: &str) -> Option<(i64, u32, u32)> {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
    {
        return None;
    }
    let year: u32 = value[..4].parse().ok()?;
    let month: u32 = value[5..7].parse().ok()?;
    let day: u32 = value[8..].parse().ok()?;
    let days = match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    };
    (year > 0 && day > 0 && day <= days).then_some((i64::from(year), month, day))
}

pub fn valid_patch_date(value: &str) -> bool {
    parse_patch_date(value).is_some()
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn current_utc_days() -> Option<i64> {
    let days = (SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() / 86_400) as i64;
    // Ignore implausible pre-2024 device clocks rather than emitting false staleness warnings.
    (days >= days_from_civil(2024, 1, 1)).then_some(days)
}

pub fn inspect(entries: &BTreeMap<String, String>) -> Vec<Value> {
    inspect_at(entries, current_utc_days())
}

pub(crate) fn inspect_at(
    entries: &BTreeMap<String, String>,
    today_days: Option<i64>,
) -> Vec<Value> {
    let mut warnings = Vec::new();
    let full_injection = entries
        .get("fullInjection")
        .is_none_or(|value| value != "0");
    let spoof_build = entries.get("spoofBuild").is_none_or(|value| value != "0");
    let spoof_props = entries.get("spoofProps").is_none_or(|value| value != "0");
    let vending_sdk = entries
        .get("spoofVendingSdk")
        .and_then(|s| s.parse::<u32>().ok())
        .is_some_and(|s| s > 0);
    let vending_fingerprint = entries
        .get("spoofVendingFinger")
        .is_some_and(|s| !s.is_empty() && s != "0");
    let vending_build_priority =
        full_injection && entries.get("spoofVendingBuild").is_some_and(|s| s == "1");
    if vending_build_priority {
        if vending_sdk || vending_fingerprint {
            warnings.push(json!({"code":"vending_build_priority","fields":["spoofVendingBuild"]}));
        }
    } else if vending_sdk && vending_fingerprint {
        warnings.push(
            json!({"code":"vending_priority","fields":["spoofVendingSdk","spoofVendingFinger"]}),
        );
    }
    if vending_sdk && !vending_build_priority {
        warnings.push(json!({"code":"vending_sdk_side_effects","fields":["spoofVendingSdk"]}));
    }
    let has_build_identity = BUILD_PROPERTIES
        .iter()
        .map(|&(field, _)| field)
        .chain(std::iter::once("SDK_INT"))
        .any(|field| entries.get(field).is_some_and(|value| !value.is_empty()));
    if has_build_identity && spoof_build && !spoof_props {
        warnings.push(json!({"code":"props_disabled","fields":["spoofProps"]}));
    }
    if let Some(date) = system_patch(entries) {
        let mut fields = partition_conflicts(entries, date);
        fields.sort_unstable();
        fields.dedup();
        if !fields.is_empty() {
            warnings.push(json!({"code":"patch_scope", "fields":fields}));
        }
    }
    let mut invalid_patches = Vec::new();
    let mut stale_patches = Vec::new();
    let mut check_patch = |field: &str, value: &str| {
        if value.is_empty() {
            return;
        }
        match parse_patch_date(value) {
            None => invalid_patches.push(field.to_owned()),
            Some((year, month, day)) => {
                if let Some(today) = today_days
                    && today - days_from_civil(year, month, day) > 365
                {
                    stale_patches.push(field.to_owned());
                }
            }
        }
    };
    if spoof_build && let Some(value) = entries.get("SECURITY_PATCH") {
        check_patch("SECURITY_PATCH", value);
    }
    if spoof_props {
        for name in std::iter::once(SYSTEM_PATCH).chain(PARTITION_PATCH_PROPS) {
            if let Some((key, value)) = property(entries, name) {
                check_patch(key, value);
            }
        }
    }
    invalid_patches.sort_unstable();
    invalid_patches.dedup();
    if !invalid_patches.is_empty() {
        warnings.push(json!({"code":"invalid_patch","fields":invalid_patches}));
    }
    stale_patches.sort_unstable();
    stale_patches.dedup();
    if !stale_patches.is_empty() {
        warnings.push(json!({"code":"patch_stale","fields":stale_patches}));
    }
    let mut rkp_api_fields = Vec::new();
    if spoof_build
        && entries
            .get("DEVICE_INITIAL_SDK_INT")
            .and_then(|value| value.parse::<u32>().ok())
            .is_some_and(|api| (36..=100).contains(&api))
    {
        rkp_api_fields.push("DEVICE_INITIAL_SDK_INT".to_owned());
    }
    if spoof_props {
        for name in ["ro.product.first_api_level", "ro.board.first_api_level"] {
            if let Some((key, value)) = property(entries, name)
                && value
                    .parse::<u32>()
                    .ok()
                    .is_some_and(|api| (36..=100).contains(&api))
            {
                rkp_api_fields.push(key.to_owned());
            }
        }
    }
    rkp_api_fields.sort_unstable();
    rkp_api_fields.dedup();
    if !rkp_api_fields.is_empty() {
        warnings.push(json!({"code":"rkp_first_api","fields":rkp_api_fields}));
    }
    for key in ["DEVICE_INITIAL_SDK_INT", "ro.board.first_api_level"] {
        if entries.get(key).is_none_or(String::is_empty) {
            warnings.push(json!({"code":"missing_api","fields":[key]}));
        }
    }
    // Build.java reads these properties into separate static fields. A process-local
    // field override does not also replace a later SystemProperties read.
    for &(field, property) in BUILD_PROPERTIES {
        if !spoof_build || !spoof_props {
            continue;
        }
        if let (Some(a), Some((key, b))) = (entries.get(field), self::property(entries, property))
            && !b.is_empty()
            && a != b
        {
            warnings.push(json!({"code":"mismatch","fields":[field,key]}));
        }
    }
    if match entries.get("spoofProvider").map(String::as_str) {
        None | Some("") => !full_injection,
        Some(value) => value == "1",
    } {
        warnings.push(json!({"code":"provider","fields":["spoofProvider"]}));
    }
    for key in entries.keys().filter(|key| key.contains('*')) {
        if !key.starts_with('*') || key[1..].contains('*') {
            warnings.push(json!({"code":"wildcard","fields":[key]}));
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diagnostics_do_not_rewrite_expert_configuration() {
        let entries = crate::config::parse(
            "MODEL=A\nro.product.model=B\nro.*.name=x\nspoofProvider=1",
            "prop",
        )
        .unwrap();
        let before = entries.clone();
        let warnings = inspect(&entries);
        for code in ["missing_api", "mismatch", "provider", "wildcard"] {
            assert!(warnings.iter().any(|item| item["code"] == code));
        }
        assert_eq!(entries, before);
    }

    #[test]
    fn patch_link_uses_only_enabled_unambiguous_calendar_dates() {
        for (config, expected) in [
            ("SECURITY_PATCH=2026-10-05", Some("2026-10-05")),
            (
                "SECURITY_PATCH=2026-10-05\n*.security_patch=2026-09-05",
                None,
            ),
            (
                "SECURITY_PATCH=2026-10-05\n*.security_patch=2026-09-05\nro.build.version.security_patch=2026-10-05",
                None,
            ),
            ("SECURITY_PATCH=2026-10-05\nspoofBuild=0", None),
            ("*.security_patch=2026-09-05\nspoofProps=0", None),
            (
                "SECURITY_PATCH=2026-10-05\nspoofBuild=0\n*.security_patch=2026-09-05",
                Some("2026-09-05"),
            ),
            ("SECURITY_PATCH=2026-02-29", None),
            ("SECURITY_PATCH=2024-02-29", Some("2024-02-29")),
            ("SECURITY_PATCH=unknown", None),
            (
                "SECURITY_PATCH=\nro.build.version.security_patch=2026-10-05",
                None,
            ),
        ] {
            let entries = crate::config::parse(config, "prop").unwrap();
            assert_eq!(suggested_patch(&entries), expected, "{config}");
        }
    }
    #[test]
    fn patch_link_respects_the_property_policy_and_partition_boundaries() {
        let raw = "SECURITY_PATCH=2026-10-05\nro.build.version.security_patch=2026-09-05";
        for (mode, expected) in [
            ("system", None),
            ("explicit", None),
            ("build", Some("2026-10-05")),
        ] {
            let mut entries =
                crate::config::parse(&format!("{raw}\n{PATCH_MODE}={mode}"), "prop").unwrap();
            assert_eq!(suggested_patch(&entries), expected);
            entries.insert("ro.vendor.build.security_patch".into(), "2026-08-05".into());
            assert_eq!(suggested_patch(&entries), None);
        }
    }

    #[test]
    fn consistency_checks_follow_property_hook_precedence_and_switches() {
        let mut entries = crate::config::parse(
            "SECURITY_PATCH=2026-10-05\n*.security_patch=2026-09-05",
            "prop",
        )
        .unwrap();
        assert!(inspect(&entries).iter().any(|w| w["code"] == "mismatch"));
        entries.insert(
            "ro.build.version.security_patch".into(),
            "2026-10-05".into(),
        );
        assert!(!inspect(&entries).iter().any(|w| w["code"] == "mismatch"));
        entries.insert("spoofProps".into(), "0".into());
        entries.remove("ro.build.version.security_patch");
        assert!(!inspect(&entries).iter().any(|w| w["code"] == "mismatch"));
    }
    #[test]
    fn partition_specific_patch_overrides_are_not_replaced_by_a_single_date() {
        for property in [
            "ro.vendor.build.security_patch",
            "ro.vendor.boot_security_patch",
            "*security_patch",
        ] {
            let config = format!(
                "SECURITY_PATCH=2026-10-05\nro.build.version.security_patch=2026-10-05\n{property}=2026-09-05"
            );
            let mut entries = crate::config::parse(&config, "prop").unwrap();
            let before = entries.clone();
            assert_eq!(suggested_patch(&entries), None, "{property}");
            assert!(
                inspect(&entries)
                    .iter()
                    .any(|warning| warning["code"] == "patch_scope")
            );
            assert_eq!(entries, before);
            entries.insert("spoofProps".into(), "0".into());
            assert_eq!(suggested_patch(&entries), Some("2026-10-05"));
        }
        let entries = crate::config::parse("SECURITY_PATCH=2026-10-05\n*security_patch=2026-09-05\nro.build.version.security_patch=2026-10-05\nro.vendor.build.security_patch=2026-10-05\nro.vendor.boot_security_patch=2026-10-05\nro.bootimage.build.version.security_patch=2026-10-05", "prop").unwrap();
        assert_eq!(suggested_patch(&entries), Some("2026-10-05"));
    }

    #[test]
    fn strong_integrity_2026_diagnostics_cover_rkp_props_vending_and_patch_freshness() {
        let today = Some(days_from_civil(2026, 11, 28));
        let entries = crate::config::parse(
            "MODEL=Pixel 10\nDEVICE_INITIAL_SDK_INT=36\nro.product.first_api_level=36\nSECURITY_PATCH=2025-10-05\nro.vendor.build.security_patch=2025-01-05\nro.bootimage.build.version.security_patch=not-a-date\nspoofVendingSdk=1\nspoofVendingBuild=0",
            "prop",
        )
        .unwrap();
        let warnings = inspect_at(&entries, today);
        let find = |code: &str| warnings.iter().find(|item| item["code"] == code);
        assert_eq!(
            find("rkp_first_api").unwrap()["fields"],
            json!(["DEVICE_INITIAL_SDK_INT", "ro.product.first_api_level"])
        );
        assert_eq!(
            find("patch_stale").unwrap()["fields"],
            json!(["SECURITY_PATCH", "ro.vendor.build.security_patch"])
        );
        assert_eq!(
            find("invalid_patch").unwrap()["fields"],
            json!(["ro.bootimage.build.version.security_patch"])
        );
        assert_eq!(
            find("vending_sdk_side_effects").unwrap()["fields"],
            json!(["spoofVendingSdk"])
        );
        assert!(find("props_disabled").is_none());

        // Vending build injection takes priority over spoofVendingSdk, suppressing SDK side-effect warning.
        let mut shadowed = entries.clone();
        shadowed.insert("spoofVendingBuild".into(), "1".into());
        let shadowed_warnings = inspect_at(&shadowed, today);
        assert!(
            !shadowed_warnings
                .iter()
                .any(|item| item["code"] == "vending_sdk_side_effects")
        );

        // Fresh 2026 patches within 365 days and API <= 35 produce neither stale nor RKP warnings.
        let fresh = crate::config::parse(
            "MODEL=Pixel 6a\nDEVICE_INITIAL_SDK_INT=32\nro.product.first_api_level=32\nro.board.first_api_level=32\nSECURITY_PATCH=2026-10-05\nro.build.version.security_patch=2026-10-05\nspoofProps=0",
            "prop",
        )
        .unwrap();
        let fresh_warnings = inspect_at(&fresh, today);
        assert!(
            !fresh_warnings
                .iter()
                .any(|item| item["code"] == "patch_stale")
        );
        assert!(
            !fresh_warnings
                .iter()
                .any(|item| item["code"] == "rkp_first_api")
        );
        assert!(
            fresh_warnings
                .iter()
                .any(|item| item["code"] == "props_disabled")
        );

        // Implausible device clock (None) never emits false patch_stale warnings.
        assert!(
            !inspect_at(&entries, None)
                .iter()
                .any(|item| item["code"] == "patch_stale")
        );

        // Flag-only config without Build identity does not falsely warn props_disabled.
        let flags_only = crate::config::parse("spoofProps=0\nspoofVendingSdk=1", "prop").unwrap();
        assert!(
            !inspect_at(&flags_only, today)
                .iter()
                .any(|item| item["code"] == "props_disabled")
        );

        // systemPatchProperty=system ignores leftover ro.build.version.security_patch staleness.
        let kept_system = crate::config::parse(
            "SECURITY_PATCH=2026-10-05\nro.build.version.security_patch=2020-01-05\nsystemPatchProperty=system",
            "prop",
        )
        .unwrap();
        assert!(
            !inspect_at(&kept_system, today)
                .iter()
                .any(|item| item["code"] == "patch_stale")
        );

        // YYYYMM vendor-style numbers do not trigger rkp_first_api, while board API 36..=100 does.
        let yyyymm = crate::config::parse(
            "ro.product.first_api_level=202504\nro.board.first_api_level=202504",
            "prop",
        )
        .unwrap();
        assert!(
            !inspect_at(&yyyymm, today)
                .iter()
                .any(|item| item["code"] == "rkp_first_api")
        );
        let board_rkp = crate::config::parse("ro.board.first_api_level=36", "prop").unwrap();
        assert_eq!(
            inspect_at(&board_rkp, today)
                .iter()
                .find(|item| item["code"] == "rkp_first_api")
                .unwrap()["fields"],
            json!(["ro.board.first_api_level"])
        );
    }
}
