// SPDX-License-Identifier: GPL-3.0-only
// Modified 2026-10-24: read-only system/config comparison, without inferring a server verdict.
use crate::{Engine, command, config, files, rules};
use anyhow::Result;
use serde_json::{Value, json};
use std::{collections::BTreeMap, process::Command, time::Duration};

pub(crate) fn properties(raw: &str) -> BTreeMap<String, String> {
    raw.lines()
        .filter_map(|line| {
            let (key, value) = line
                .strip_prefix('[')?
                .strip_suffix(']')?
                .split_once("]: [")?;
            Some((key.into(), value.into()))
        })
        .collect()
}

pub(crate) fn device_evidence(engine: &Engine, system: &BTreeMap<String, String>) -> Value {
    let cmdline = files::read(&engine.device("/proc/cmdline")).unwrap_or_default();
    let bootconfig = files::read(&engine.device("/proc/bootconfig")).unwrap_or_default();
    let boot_value = |key: &str, allowed: &[&str]| {
        let cmd = cmdline
            .split_ascii_whitespace()
            .filter_map(|line| line.split_once('='));
        let config = bootconfig.lines().filter_map(|line| line.split_once('='));
        let values: std::collections::BTreeSet<_> = cmd
            .chain(config)
            .filter(|(name, _)| name.trim() == key)
            .map(|(_, value)| value.trim().trim_matches('"'))
            .collect();
        values
            .first()
            .copied()
            .filter(|value| values.len() == 1 && allowed.contains(value))
    };
    let property = |name: &str| {
        system
            .get(name)
            .map(String::as_str)
            .filter(|value| !value.is_empty() && value.len() <= 64)
    };
    let sdk = |name| {
        property(name)
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|value| *value > 0)
    };
    let boot_states = ["green", "yellow", "orange", "red"];
    let lock_states = ["locked", "unlocked"];
    let rkp_flag = |name| {
        property(name).and_then(|value| {
            if value.eq_ignore_ascii_case("true") {
                Some("true")
            } else if value.eq_ignore_ascii_case("false") {
                Some("false")
            } else if value == "1" {
                Some("1")
            } else if value == "0" {
                Some("0")
            } else {
                None
            }
        })
    };
    json!({
        "system_sdk":sdk("ro.build.version.sdk"),
        "product_first_api":sdk("ro.product.first_api_level"),
        "board_first_api":sdk("ro.board.first_api_level"),
        "vendor_api_level":sdk("ro.vendor.api_level"),
        "tee_rkp_only":rkp_flag("remote_provisioning.tee.rkp_only"),
        "strongbox_rkp_only":rkp_flag("remote_provisioning.strongbox.rkp_only"),
        "kernel_verified_boot":boot_value("androidboot.verifiedbootstate", &boot_states),
        "kernel_lock":boot_value("androidboot.vbmeta.device_state", &lock_states),
        "property_verified_boot":property("ro.boot.verifiedbootstate").filter(|value| boot_states.contains(value)),
        "property_lock":property("ro.boot.vbmeta.device_state").filter(|value| lock_states.contains(value)),
        "system_patch":property("ro.build.version.security_patch"),
        "vendor_patch":property("ro.vendor.build.security_patch"),
        "boot_patch":property("ro.bootimage.build.version.security_patch").or_else(|| property("ro.vendor.boot_security_patch")),
    })
}
pub fn inspect(engine: &Engine) -> Result<Value> {
    let current = config::current(engine)?;
    let runtime = crate::observation::read(engine, crate::text(&current, "revision")?);
    let mut error = None;
    let system = if engine.sysroot == std::path::Path::new("/") {
        match command::run(&mut Command::new("getprop"), Duration::from_secs(2)) {
            Ok(output) if output.status.success() => {
                properties(&String::from_utf8_lossy(&output.stdout))
            }
            _ => {
                error = Some("system_properties_unavailable");
                BTreeMap::new()
            }
        }
    } else {
        BTreeMap::new()
    };
    let rows: Vec<Value> = std::iter::once(&("SDK_INT", "ro.build.version.sdk"))
        .chain(rules::BUILD_PROPERTIES).map(|(field, property)| {
        json!({"field":field,"property":property,"system":system.get(*property),"saved_build":current["entries"].get(*field),"saved_property":current["entries"].get(*property),"observed":null})
    }).collect();
    Ok(
        json!({"rows":rows,"revision":current["revision"],"read_error":error,
            "patch_property_mode":current["entries"][config::PATCH_MODE].as_str().filter(|v|!v.is_empty()).unwrap_or("legacy"),
            "runtime_observed":runtime["processes"].as_array().is_some_and(|p|!p.is_empty()),
            "processes":runtime["processes"],"targets":runtime["targets"],"runtime_error":runtime["read_error"],"device":device_evidence(engine, &system),"verdict_verified":false}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn displays_kernel_and_property_observations_independently() {
        let root = tempfile::tempdir().unwrap();
        let engine = Engine {
            data: root.path().join("data"),
            module: root.path().join("module"),
            sysroot: root.path().join("sys"),
        };
        std::fs::create_dir_all(engine.device("/proc")).unwrap();
        std::fs::write(engine.device("/proc/cmdline"), "androidboot.verifiedbootstate=orange androidboot.vbmeta.device_state=unlocked androidboot.serialno=ignored").unwrap();
        std::fs::write(
            engine.device("/proc/bootconfig"),
            "androidboot.vbmeta.device_state = \"unlocked\"\n",
        )
        .unwrap();
        let system = properties(
            "[ro.build.version.sdk]: [36]\n[ro.product.first_api_level]: [34]\n[ro.vendor.api_level]: [202504]\n[remote_provisioning.tee.rkp_only]: [TRUE]\n[remote_provisioning.strongbox.rkp_only]: [0]\n[ro.boot.verifiedbootstate]: [green]\n[ro.boot.vbmeta.device_state]: [locked]\n[ro.vendor.build.security_patch]: [2026-09-01]\n[ro.vendor.boot_security_patch]: [2026-09-05]\n",
        );
        let value = device_evidence(&engine, &system);
        assert_eq!(value["kernel_verified_boot"], "orange");
        assert_eq!(value["kernel_lock"], "unlocked");
        assert_eq!(value["property_verified_boot"], "green");
        assert_eq!(value["property_lock"], "locked");
        assert_eq!(value["system_sdk"], 36);
        assert_eq!(value["product_first_api"], 34);
        assert_eq!(value["vendor_api_level"], 202504);
        assert_eq!(value["tee_rkp_only"], "true");
        assert_eq!(value["strongbox_rkp_only"], "0");
        assert_eq!(value["vendor_patch"], "2026-09-01");
        assert_eq!(value["boot_patch"], "2026-09-05");
        assert!(!value.to_string().contains("ignored"));
        std::fs::write(
            engine.device("/proc/bootconfig"),
            "androidboot.vbmeta.device_state = \"locked\"\n",
        )
        .unwrap();
        assert!(device_evidence(&engine, &system)["kernel_lock"].is_null());
    }
    #[test]
    fn separates_saved_values_from_observation_and_never_writes() {
        let root = tempfile::tempdir().unwrap();
        let engine = Engine {
            data: root.path().join("data"),
            module: root.path().join("module"),
            sysroot: root.path().join("sys"),
        };
        let result = inspect(&engine).unwrap();
        assert!(!engine.data.exists());
        assert_eq!(result["runtime_observed"], false);
        assert!(
            result["targets"]
                .as_array()
                .unwrap()
                .iter()
                .all(|t| t["state"] == "unknown")
        );
        assert!(
            result["rows"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| r["system"].is_null() && r["observed"].is_null())
        );
        assert_eq!(
            properties("[ro.product.model]: [A]: [B]\ninvalid")["ro.product.model"],
            "A]: [B"
        );
    }
}
