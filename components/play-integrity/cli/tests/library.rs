// SPDX-License-Identifier: GPL-3.0-only
// Independent process tests for snapshots, manual observations and read-only comparison.
use serde_json::{Value, json};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn request(root: &Path, operation: &str, input: Value) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pif-engine"))
        .args(["request", operation])
        .env("PIF_ENGINE_DATA", root.join("data"))
        .env("PIF_ENGINE_SYSROOT", root.join("system"))
        .env("PIF_ENGINE_MODULE", root.join("module"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap()
}
#[test]
fn snapshots_remain_independent_of_applied_config_and_power() {
    let root = tempfile::tempdir().unwrap();
    request(root.path(), "disable", json!({}));
    let saved = request(
        root.path(),
        "profile-save",
        json!({"name":"自定义","content":"MODEL=Candidate\ncustom.flag=keep\nspoofProvider=1"}),
    );
    assert_eq!(saved["ok"], true, "{saved}");
    let id = &saved["data"]["profiles"][0]["id"];
    assert!(!root.path().join("data/custom.pif.json").exists());
    assert_eq!(
        request(root.path(), "power", json!({}))["data"]["enabled"],
        false
    );
    let preview = request(root.path(), "profile-preview", json!({"id":id}));
    assert_eq!(preview["data"]["entries"]["custom.flag"], "keep");
    assert_eq!(preview["data"]["entries"]["spoofProvider"], "1");
    assert_eq!(preview["data"]["changes"][0]["before"], Value::Null);
    let before = request(root.path(), "config", json!({}));
    request(
        root.path(),
        "apply",
        json!({"content":"MODEL=Other","revision":before["data"]["revision"]}),
    );
    let fresh = request(root.path(), "profile-preview", json!({"id":id}));
    assert_eq!(
        fresh["data"]["revision"],
        request(root.path(), "config", json!({}))["data"]["revision"]
    );
    assert_ne!(fresh["data"]["revision"], preview["data"]["revision"]);
    assert_eq!(
        request(root.path(), "profile-delete", json!({"id":"../custom.pif"}))["ok"],
        false
    );
    assert_eq!(
        request(root.path(), "profile-delete", json!({"id":id}))["data"]["profiles"],
        json!([])
    );
    assert_eq!(
        request(root.path(), "config", json!({}))["data"]["entries"]["MODEL"],
        "Other"
    );
}
#[test]
fn profile_inputs_and_capacity_are_bounded_without_overwriting() {
    let root = tempfile::tempdir().unwrap();
    for input in [
        json!({"name":"","content":"MODEL=A"}),
        json!({"name":"bad\nname","content":"MODEL=A"}),
        json!({"name":"x","content":"invalid"}),
        json!({"name":12,"content":"MODEL=A"}),
    ] {
        assert_eq!(request(root.path(), "profile-save", input)["ok"], false);
    }
    for i in 0..12 {
        assert_eq!(
            request(
                root.path(),
                "profile-save",
                json!({"name":format!("Snapshot {i}"),"content":"MODEL=A"})
            )["ok"],
            true
        );
    }
    assert_eq!(
        request(
            root.path(),
            "profile-save",
            json!({"name":"Overflow","content":"MODEL=B"})
        )["ok"],
        false
    );
    assert_eq!(
        request(root.path(), "profile-list", json!({}))["data"]["profiles"]
            .as_array()
            .unwrap()
            .len(),
        12
    );
}
#[test]
fn manual_tests_keep_revision_and_mode_and_never_claim_verification() {
    let root = tempfile::tempdir().unwrap();
    let config = request(root.path(), "config", json!({}))["data"].clone();
    let mut record = json!({"app":"Play Store","version":"1","note":"manual","basic":"pass","device":"unknown","strong":"fail","revision":config["revision"]});
    record["revision"] = json!("stale");
    assert_eq!(
        request(root.path(), "record-save", record.clone())["ok"],
        false
    );
    record["revision"] = config["revision"].clone();
    record["strong"] = json!("guaranteed");
    assert_eq!(
        request(root.path(), "record-save", record.clone())["ok"],
        false
    );
    record["strong"] = json!("fail");
    request(root.path(), "disable", json!({}));
    for i in 0..26 {
        record["version"] = json!(i.to_string());
        assert_eq!(
            request(root.path(), "record-save", record.clone())["ok"],
            true
        );
    }
    let saved = request(root.path(), "record-list", json!({}))["data"].clone();
    assert_eq!(saved["user_reported"], true);
    assert_eq!(saved["verdict_verified"], false);
    assert_eq!(saved["records"].as_array().unwrap().len(), 24);
    assert_eq!(saved["records"][0]["version"], "25");
    assert_eq!(saved["records"][0]["enabled"], false);
    assert_eq!(saved["records"][0]["revision"], config["revision"]);
    assert_eq!(
        request(root.path(), "record-clear", json!({}))["data"]["records"],
        json!([])
    );
    assert_eq!(request(root.path(), "config", json!({}))["data"], config);
}

#[test]
fn api_error_records_keep_older_history_and_reject_conflicting_labels() {
    let root = tempfile::tempdir().unwrap();
    let revision = request(root.path(), "config", json!({}))["data"]["revision"].clone();
    let mut record = json!({
        "app":"example.checker","basic":"pass","device":"unknown","strong":"unknown",
        "revision":revision,
    });
    let saved = request(root.path(), "record-save", record.clone());
    assert_eq!(saved["ok"], true, "{saved}");
    let mut legacy = saved["data"]["records"].clone();
    legacy[0].as_object_mut().unwrap().remove("request");
    legacy[0]["environment"]
        .as_object_mut()
        .unwrap()
        .remove("captured_at");
    let history = root.path().join("data/test-records.json");
    std::fs::write(&history, legacy.to_string()).unwrap();

    record["request"] = json!({"mode":"standard","provider":"reused","api_error":-12});
    assert_eq!(
        request(root.path(), "record-save", record.clone())["ok"],
        false
    );
    assert_eq!(
        std::fs::read_to_string(&history).unwrap(),
        legacy.to_string()
    );
    record["basic"] = json!("unknown");
    let saved = request(root.path(), "record-save", record);
    assert_eq!(saved["ok"], true, "{saved}");
    let records = &saved["data"]["records"];
    assert_eq!(records[0]["request"]["api_error"], -12);
    assert_eq!(records[1]["request"]["mode"], "unknown");
    assert_eq!(records[1]["results"][0], "pass");
    assert!(records[0]["environment"]["captured_at"].is_u64());
    assert!(records[1]["environment"]["captured_at"].is_null());
}

#[test]
fn imported_report_survives_unavailable_local_activation_evidence() {
    let root = tempfile::tempdir().unwrap();
    let revision = request(root.path(), "config", json!({}))["data"]["revision"].clone();
    let data = root.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("activation.json"), "{").unwrap();
    let package = format!("example.{}", "checker".repeat(14));
    let result = request(
        root.path(),
        "record-import",
        json!({
            "revision":revision, "target":"other", "profile_type":"work",
            "report":{"requestDetails":{"requestPackageName":package,"timestampMillis":"1794211200000"},"appIntegrity":{"versionCode":205},"deviceIntegrity":{}},
        }),
    );
    assert_eq!(result["ok"], true, "{result}");
    let record = &result["data"]["records"][0];
    assert_eq!(record["app"], package);
    assert_eq!(record["source"], "decoded");
    assert_eq!(record["target"], "other");
    assert_eq!(record["profile_type"], "work");
    assert_eq!(record["version"], "205");
    assert_eq!(record["request"]["timestamp_ms"], 1_794_211_200_000_u64);
    assert!(record["environment"]["captured_at"].is_u64());
    assert!(record["environment"]["activation"].is_null());
    assert_eq!(
        std::fs::read_to_string(data.join("activation.json")).unwrap(),
        "{"
    );
}

#[test]
fn a_corrupt_snapshot_does_not_hide_valid_snapshots_or_evade_capacity() {
    let root = tempfile::tempdir().unwrap();
    let first = request(
        root.path(),
        "profile-save",
        json!({"name":"Corrupt","content":"MODEL=A"}),
    );
    let id = first["data"]["profiles"][0]["id"].as_str().unwrap();
    let path = root.path().join("data/profiles").join(format!("{id}.json"));
    std::fs::write(&path, "{broken").unwrap();
    let unrelated = path.with_file_name("notes.json");
    std::fs::write(&unrelated, "{}").unwrap();
    for i in 0..11 {
        assert_eq!(
            request(
                root.path(),
                "profile-save",
                json!({"name":format!("Valid {i}"),"content":"MODEL=B"})
            )["ok"],
            true
        );
    }
    let listed = request(root.path(), "profile-list", json!({}));
    assert_eq!(listed["data"]["profiles"].as_array().unwrap().len(), 11);
    assert_eq!(listed["data"]["invalid_profiles"][0]["id"], id);
    assert_eq!(
        request(root.path(), "profile-preview", json!({"id":id}))["ok"],
        false
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), "{broken");
    assert_eq!(
        request(
            root.path(),
            "profile-save",
            json!({"name":"Overflow","content":"MODEL=C"})
        )["ok"],
        false
    );
    assert_eq!(
        request(root.path(), "profile-delete", json!({"id":id}))["ok"],
        true
    );
    assert_eq!(
        request(root.path(), "profile-delete", json!({"id":id}))["ok"],
        true
    );
    assert!(unrelated.is_file());
    assert_eq!(
        request(root.path(), "profile-list", json!({}))["data"]["invalid_profiles"],
        json!([])
    );
}

#[test]
fn an_over_capacity_library_can_be_listed_and_pruned() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("data/profiles");
    std::fs::create_dir_all(&directory).unwrap();
    for i in 1..=15 {
        std::fs::write(directory.join(format!("{i:064x}.json")), "{}").unwrap();
    }
    let mut list = request(root.path(), "profile-list", json!({}));
    assert_eq!(list["ok"], true);
    assert_eq!(list["data"]["overflow"], true);
    assert_eq!(
        list["data"]["invalid_profiles"].as_array().unwrap().len(),
        12
    );
    assert_eq!(
        request(
            root.path(),
            "profile-save",
            json!({"name":"Too many","content":"MODEL=A"})
        )["ok"],
        false
    );
    for remaining in (12..15).rev() {
        let id = list["data"]["invalid_profiles"][0]["id"].clone();
        list = request(root.path(), "profile-delete", json!({"id":id}));
        assert_eq!(list["ok"], true);
        assert_eq!(list["data"]["overflow"], remaining > 12);
    }
    assert_eq!(std::fs::read_dir(directory).unwrap().count(), 12);
}

#[cfg(unix)]
#[test]
fn linked_snapshot_is_recoverable_without_reading_or_removing_its_target() {
    let root = tempfile::tempdir().unwrap();
    let id = "a".repeat(64);
    let target = root.path().join("external.json");
    std::fs::write(&target, "{}").unwrap();
    let profiles = root.path().join("data/profiles");
    std::fs::create_dir_all(&profiles).unwrap();
    std::os::unix::fs::symlink(&target, profiles.join(format!("{id}.json"))).unwrap();

    let list = request(root.path(), "profile-list", json!({}));
    assert_eq!(list["data"]["invalid_profiles"][0]["id"], id);
    assert_eq!(
        list["data"]["invalid_profiles"][0]["error"],
        "not a regular file"
    );
    assert_eq!(
        request(root.path(), "profile-preview", json!({"id":id}))["ok"],
        false
    );
    assert_eq!(
        request(root.path(), "profile-delete", json!({"id":id}))["data"]["invalid_profiles"],
        json!([])
    );
    assert_eq!(std::fs::read_to_string(target).unwrap(), "{}");
}
