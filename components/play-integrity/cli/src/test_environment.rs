// SPDX-License-Identifier: GPL-3.0-only
//! Small read-only context attached to a reported test; missing readings remain unknown.
use crate::{Engine, command};
use serde_json::{Value, json};
use std::{
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
fn output(engine: &Engine, cmd: &mut Command) -> Option<String> {
    if engine.sysroot != std::path::Path::new("/") {
        return None;
    }
    let value = command::run(cmd, Duration::from_secs(1)).ok()?;
    value
        .status
        .success()
        .then(|| String::from_utf8_lossy(&value.stdout).trim().to_owned())
}
fn version(engine: &Engine, package: &str) -> Option<String> {
    let raw = output(
        engine,
        Command::new("cmd").args(["package", "list", "packages", "--show-versioncode", package]),
    )?;
    package_version(&raw, package)
}
fn package_version(raw: &str, package: &str) -> Option<String> {
    let mut found = None;
    for (name, value) in raw
        .lines()
        .filter_map(|line| line.split_once(" versionCode:"))
    {
        if name.strip_prefix("package:") != Some(package) {
            continue;
        }
        let code = value.parse::<u64>().ok()?;
        if !value.bytes().all(|byte| byte.is_ascii_digit())
            || found.is_some_and(|previous| previous != code)
        {
            return None;
        }
        found = Some(code);
    }
    found.map(|code| code.to_string())
}
fn process_readbacks(runtime: &Value) -> Vec<Value> {
    let Some(processes) = runtime["processes"].as_array() else {
        return Vec::new();
    };
    crate::observation::TARGETS
        .into_iter()
        .flat_map(|target| {
            let mut matches: Vec<_> = processes
                .iter()
                .filter(|process| process["process"] == target)
                .collect();
            matches.sort_by_key(|process| {
                std::cmp::Reverse((
                    process["start"]
                        .as_str()
                        .and_then(|value| value.parse::<u64>().ok()),
                    process["observed_at"].as_u64(),
                    process["pid"].as_u64(),
                ))
            });
            matches.into_iter().take(2)
        })
        .map(|process| {
            json!({
                "process":process["process"],
                "pid":process["pid"],
                "sdk":process["build"]["SDK_INT"],
                "release":process["build"]["RELEASE"],
                "fingerprint":process["build"]["FINGERPRINT"],
                "first_api":process["first_api_direct"],
                "first_api_callback":process["properties"]["ro.product.first_api_level"],
                "property_path":process["property_path"],
                "observed_at":process["observed_at"],
                "revision":process["revision"],
            })
        })
        .collect()
}

pub fn capture(engine: &Engine, revision: &str) -> Value {
    let system = output(engine, &mut Command::new("getprop"))
        .map(|raw| crate::inspection::properties(&raw))
        .unwrap_or_default();
    let device = crate::inspection::device_evidence(engine, &system);
    let runtime = crate::observation::read(engine, revision);
    let mut snapshot = json!({"activation":crate::activation::pending(engine).ok(),"system_sdk":device["system_sdk"],"device":device,
        "gms_version":version(engine,"com.google.android.gms"),"store_version":version(engine,"com.android.vending"),
        "processes":process_readbacks(&runtime)});
    snapshot["captured_at"] = json!(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|duration| duration.as_secs())
    );
    snapshot
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_records_an_unambiguous_exact_package_version() {
        let package = "com.example.app";
        let valid = "package:com.example.app versionCode:4294967297";
        let similar = "package:com.example.app.extra versionCode:7";
        assert_eq!(
            package_version(&format!("{similar}\r\n{valid}\r\n{valid}"), package).as_deref(),
            Some("4294967297")
        );
        assert_eq!(package_version(similar, package), None);
        for conflict in ["12", "-1", "+4294967297", "18446744073709551616"] {
            let raw = format!("{valid}\npackage:{package} versionCode:{conflict}");
            assert_eq!(package_version(&raw, package), None);
        }
    }

    #[test]
    fn each_target_keeps_the_newest_processes_even_if_pids_wrap() {
        let processes: Vec<_> = [
            (1, "100", 2),
            (2, "100", 1),
            (3, "99", 1),
            (4, "98", 1),
            (5, "100", 1),
        ]
        .into_iter()
        .map(|(pid, start, observed_at)| {
            json!({
                "pid":pid,"process":crate::observation::TARGETS[usize::from(pid == 5)],
                "build":{"SDK_INT":"36","EXTRA":"ignored"},
                "properties":{"ro.product.first_api_level":"34"},
                "first_api_direct":"33","start":start,"observed_at":observed_at
            })
        })
        .collect();
        let readbacks = process_readbacks(&json!({"processes":processes}));
        assert_eq!(
            readbacks
                .iter()
                .map(|p| p["pid"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            [1, 2, 5]
        );
        assert_eq!(readbacks[0]["sdk"], "36");
        assert_eq!(readbacks[0]["first_api"], "33");
        assert_eq!(readbacks[0]["first_api_callback"], "34");
        assert!(readbacks[0].get("build").is_none() && readbacks[0].get("start").is_none());
    }
}
