use super::*;

fn fixture() -> (tempfile::TempDir, Paths) {
    let root = tempfile::tempdir().unwrap();
    let paths = Paths {
        root: root.path().into(),
        data: root.path().join("data/adb/duck-device-faker"),
    };
    (root, paths)
}
#[test]
fn previews_preserve_multi_user_priority_and_flag_overlaps() {
    let content = r#"
[templates.first]
packages = ["com.example.app", "com.example.app@999"]
model = "First"
[templates.second]
packages = ["com.example.app"]
model = "Second"
[[apps]]
package = "com.example.app@999"
brand = "Direct"
"#;
    let parsed = crate::config::Config::from_toml(content).unwrap();
    let merged = parsed.get_merged_config("com.example.app@999").unwrap();
    assert_eq!(merged.brand.as_deref(), Some("Direct"));
    assert!(merged.model.is_none());
    assert_eq!(
        parsed
            .get_merged_config("com.example.app")
            .unwrap()
            .model
            .as_deref(),
        Some("First")
    );
    let summary = inspect(content).unwrap();
    assert_eq!(summary["warnings"].as_array().unwrap().len(), 2);
    assert!(!summary["global_effects"].as_bool().unwrap());
}
#[test]
fn keymint_profile_exports_the_derived_device_identifiers() {
    let (_root, paths) = fixture();
    std::fs::create_dir_all(paths.data.join("config")).unwrap();
    let seed = "11".repeat(32);
    std::fs::write(
        paths.data.join("config/config.toml"),
        format!(
            "[[apps]]\npackage='com.example.app'\nbrand='google'\nmodel='Pixel 7'\nrandom_device_id=true\n[identity]\nseed='{seed}'\n"
        ),
    )
    .unwrap();
    let value = keymint_profile(&paths, None).unwrap();
    assert_eq!(value["serial"].as_str().map(str::len), Some(14));
    assert_eq!(value["imei"].as_str().map(str::len), Some(15));
    assert_eq!(value["imei2"].as_str().map(str::len), Some(15));
    assert_eq!(value["meid"].as_str().map(str::len), Some(14));
    assert!(value["supported"].as_str().unwrap().contains("OhMyKeymint"));
}

#[test]
fn validation_rejects_invalid_targets_and_density_and_reports_global_changes() {
    for content in [
        "[[apps]]\nmodel='No package'",
        "[[apps]]\npackage='com.app@x'",
        "[[apps]]\npackage='com.app'\ndpi=1",
        "[[apps]]\npackage='com.app'\nsdk_int=4294967295",
        "[[apps]]\npackage='com.app'\nsdk_int=0",
    ] {
        assert!(inspect(content).is_err());
    }
    assert_eq!(
        inspect("[[apps]]\npackage='com.app'\ncompanion_resetprop=true").unwrap()["global_effects"],
        true
    );
    assert!(inspect(&"x".repeat(MAX_CONFIG + 1)).is_err());
}
#[test]
fn disabling_invalidates_a_stale_enable_without_taking_the_write_lock() {
    let (_root, paths) = fixture();
    let _lock = paths.lock().unwrap();
    write(&paths.file("enabled"), "initial").unwrap();
    assert!(paths.enabled().unwrap());
    let stopped = stop(&paths).unwrap();
    assert_ne!(stopped["stop_revision"], "initial");
    assert!(!paths.enabled().unwrap());
    write(&paths.file("enabled"), "initial").unwrap();
    assert!(!paths.enabled().unwrap());
    write(&paths.file("config/config.toml"), "invalid[").unwrap();
    assert!(snapshot(&paths.content().unwrap())["error"].is_string());
    assert!(stop(&paths).is_ok());
}

#[test]
fn random_device_identity_requires_a_valid_seed() {
    assert!(
        crate::config::Config::from_toml("[[apps]]\npackage='com.app'\nrandom_device_id=true")
            .is_err()
    );
    assert!(
        crate::config::Config::from_toml(&format!(
            "[[apps]]\npackage='com.app'\nrandom_device_id=true\n[identity]\nseed='{}'",
            "0".repeat(64)
        ))
        .is_err()
    );
    assert!(
        crate::config::Config::from_toml(&format!(
            "[[apps]]\npackage='com.app'\nrandom_device_id=true\n[identity]\nseed='{}'",
            "1".repeat(63)
        ))
        .is_err()
    );
    let config = crate::config::Config::from_toml(&format!(
        "[[apps]]\npackage='com.app'\nrandom_device_id=true\n[identity]\nseed='{}'",
        "1".repeat(64)
    ))
    .unwrap();
    assert!(
        config
            .get_merged_config("com.app")
            .expect("merged")
            .random_device_id
    );
    assert!(
        !crate::config::Config::from_toml("[[apps]]\npackage='com.app'\nmodel='Phone'")
            .expect("identity is opt-in")
            .get_merged_config("com.app")
            .expect("merged")
            .random_device_id
    );
}

#[test]
fn custom_properties_follow_android_name_and_mutable_value_constraints() {
    for key in [
        "",
        ".ro.model",
        "ro..model",
        "ro.model.",
        "ro.bad/key",
        "ro.设备",
    ] {
        let content = format!("[templates.unused.custom_props]\n{key:?}='x'\n");
        assert!(crate::config::Config::from_toml(&content).is_err(), "{key}");
    }
    for key in ["persist.demo", "vendor.demo", "sys.demo"] {
        for value in ["x".repeat(92), "中文".repeat(16)] {
            let content = format!("[templates.unused.custom_props]\n{key:?}={value:?}\n");
            assert!(crate::config::Config::from_toml(&content).is_err());
        }
        let content = format!(
            "[templates.unused.custom_props]\n{key:?}={:?}\n",
            "x".repeat(91)
        );
        assert!(crate::config::Config::from_toml(&content).is_ok());
    }
    let content = format!(
        "[templates.unused.custom_props]\n'ro.demo'={:?}\n",
        "中文".repeat(50)
    );
    assert!(crate::config::Config::from_toml(&content).is_ok());
}

#[test]
fn empty_power_tokens_never_report_an_enabled_engine() {
    let (_root, paths) = fixture();
    write(&paths.file("enabled"), "").unwrap();
    write(&paths.file("stop"), "").unwrap();
    assert!(!paths.enabled().unwrap());
    assert_eq!(stop(&paths).unwrap()["enabled"], false);
    assert!(!paths.stop_revision().unwrap().is_empty());
}

#[test]
fn a_staged_backup_tracks_the_configuration_that_reached_disk() {
    let (_root, paths) = fixture();
    let config = paths.file("config/config.toml");
    let before = "debug = false\n";
    let current = "debug = false\n# current\n";
    let next = "debug = false\n# next\n";
    let later = "debug = false\n# later\n";
    write(&config, current).unwrap();
    write(
        &paths.file("backup.json"),
        &json!({"before":before,"after":revision(current)}).to_string(),
    )
    .unwrap();

    let pending = stage_backup(&paths, current, next).unwrap();
    assert_eq!(backup_content(&paths, current).unwrap(), before);
    assert!(pending.is_file());

    write(&config, next).unwrap();
    assert_eq!(backup_content(&paths, next).unwrap(), current);
    stage_backup(&paths, next, later).unwrap();
    assert_eq!(backup_content(&paths, next).unwrap(), current);
    assert_eq!(
        read_backup(&paths.file("backup.json")).unwrap().unwrap()["after"],
        revision(next)
    );
    assert_eq!(paths.content().unwrap(), next);
}
#[test]
fn atomic_config_writes_are_private_and_stale_revisions_fail() {
    let (_root, paths) = fixture();
    write(&paths.file("config/config.toml"), EMPTY).unwrap();
    assert!(matches_revision(&json!({"revision":"stale"}), EMPTY).is_err());
    assert!(matches_revision(&json!({"revision":revision(EMPTY)}), EMPTY).is_ok());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(paths.file("config/config.toml"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}

fn boot_fixture() -> (tempfile::TempDir, Paths) {
    let (root, paths) = fixture();
    write(
        &paths.root.join("proc/sys/kernel/random/boot_id"),
        "boot-test",
    )
    .unwrap();
    write(
        &paths.module("duck-toolbox").join("module.prop"),
        "id=duck-toolbox",
    )
    .unwrap();
    (root, paths)
}
#[test]
fn status_reports_the_installed_toolbox_version_when_available() {
    let (_root, paths) = boot_fixture();
    let installed = paths.module("duck-toolbox").join("module.prop");
    write(
        &paths.module("device_faker").join("module.prop"),
        "version=1.7.0",
    )
    .unwrap();
    let staged = paths
        .root
        .join("data/adb/modules_update/duck-toolbox/module.prop");
    write(&staged, "version=Next").unwrap();
    assert!(status(&paths).unwrap()["installed_module_version"].is_null());
    write(&installed, "id=duck-toolbox\r\nversion=0.2.2-Stable\r\n").unwrap();
    assert_eq!(
        status(&paths).unwrap()["installed_module_version"],
        "0.2.2-Stable"
    );
    write(
        &installed,
        "\u{feff} version = 0.2.3 Canary\n# version=unused\n",
    )
    .unwrap();
    assert_eq!(
        status(&paths).unwrap()["installed_module_version"],
        "0.2.3 Canary"
    );
    write(&installed, "version=one\n version = two\n").unwrap();
    assert!(status(&paths).unwrap()["installed_module_version"].is_null());
}
#[test]
fn boot_publishes_readiness_only_after_the_ordered_pass_and_skips_duplicates() {
    let (_root, paths) = boot_fixture();
    run_boot(&paths, || {
        assert!(!crate::gate::startup_ready_at(&paths.root));
        Ok(())
    })
    .unwrap();
    assert!(crate::gate::startup_ready_at(&paths.root));
    run_boot(&paths, || {
        panic!("must not mutate global props after readiness")
    })
    .unwrap();
}
#[test]
fn failed_boot_replaces_stale_readiness_and_can_be_retried() {
    let (_root, paths) = boot_fixture();
    write(&paths.file("ready"), "old-boot:old-build").unwrap();
    assert!(run_boot(&paths, || anyhow::bail!("property write failed")).is_err());
    assert!(!crate::gate::startup_ready_at(&paths.root));
    assert_eq!(
        read(&paths.file("startup-failed"), 64).unwrap().as_deref(),
        Some("boot-test")
    );
    let failed = status(&paths).unwrap();
    assert_eq!(failed["startup_failed"], true);
    assert_eq!(failed["startup_error"], "property write failed");
    run_boot(&paths, || Ok(())).unwrap();
    assert!(crate::gate::startup_ready_at(&paths.root));
    assert!(!paths.file("startup-failed").exists());
    assert!(!paths.file("startup-error.json").exists());
    assert!(status(&paths).unwrap()["startup_error"].is_null());
}

#[test]
fn startup_diagnostics_are_bounded_and_cannot_change_boot_state() {
    let (_root, paths) = boot_fixture();
    let error = "故障".repeat(4096);
    assert!(run_boot(&paths, || anyhow::bail!(error)).is_err());
    let failed = status(&paths).unwrap();
    assert_eq!(
        failed["startup_error"].as_str().unwrap().chars().count(),
        2048
    );
    for content in [
        "invalid[".to_string(),
        "x".repeat(16 * 1024 + 1),
        json!({"boot":"previous-boot", "message":"stale"}).to_string(),
    ] {
        write(&paths.file("startup-error.json"), &content).unwrap();
        let failed = status(&paths).unwrap();
        assert_eq!(failed["startup_failed"], true);
        assert_eq!(failed["startup_ready"], false);
        assert!(failed["startup_error"].is_null());
    }
    fs::remove_file(paths.file("startup-error.json")).unwrap();
    fs::create_dir(paths.file("startup-error.json")).unwrap();
    run_boot(&paths, || Ok(())).unwrap();
    assert_eq!(status(&paths).unwrap()["startup_ready"], true);
}
#[test]
fn concurrent_boot_does_not_publish_failure_or_run_a_second_pass() {
    let (_root, paths) = boot_fixture();
    private_dir(&paths.data).unwrap();
    let owner = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(paths.file("boot.lock"))
        .unwrap();
    owner.try_lock().unwrap();
    assert_eq!(
        run_boot(&paths, || panic!("another boot owns the pass")).unwrap()["boot_in_progress"],
        true
    );
    assert!(!paths.file("startup-failed").exists());
    assert!(!crate::gate::startup_ready_at(&paths.root));
}

#[test]
fn deletion_wins_over_an_overlapping_set_in_both_property_plans() {
    let config = crate::config::Config::from_toml("[[apps]]\npackage='com.app'\nmodel='Phone'\n[apps.custom_props]\n'ro.product.model'='__DELETE__'\n").unwrap();
    let merged = config.get_merged_config("com.app").unwrap();
    let (properties, _) = crate::config::Config::build_merged_property_map_with_explicit(&merged);
    let deleted = crate::config::Config::build_delete_props_list(&merged);
    assert!(deleted.contains(&"ro.product.model".into()));
    assert!(!properties.contains_key("ro.product.model"));
}
#[test]
fn soc_manufacturer_and_release_aliases_expand_to_public_properties() {
    let config = crate::config::Config::from_toml(
        "[[apps]]\npackage='com.app'\nsoc_manufacturer='Google'\nandroid_version='17'\n",
    )
    .unwrap();
    let merged = config.get_merged_config("com.app").unwrap();
    let (properties, _) = crate::config::Config::build_merged_property_map_with_explicit(&merged);
    assert_eq!(properties["ro.soc.manufacturer"], "Google");
    assert_eq!(properties["ro.build.version.release_or_codename"], "17");
    assert_eq!(properties["ro.build.version.release"], "17");
}

#[test]
fn a_new_boot_clears_only_the_previous_boot_global_failure_marker() {
    let (_root, paths) = boot_fixture();
    write(
        &paths.file("cleanup-failed"),
        "previous-boot:global_cleanup_pending",
    )
    .unwrap();
    run_boot(&paths, || Ok(())).unwrap();
    assert!(!paths.file("cleanup-failed").exists());
    fs::remove_file(paths.file("ready")).unwrap();
    write(
        &paths.file("cleanup-failed"),
        "boot-test:global_cleanup_pending",
    )
    .unwrap();
    run_boot(&paths, || Ok(())).unwrap();
    assert!(paths.file("cleanup-failed").exists());
}

#[cfg(unix)]
#[test]
fn boot_adapter_runs_legacy_then_integrity_then_fallback_before_readiness() {
    use std::os::unix::fs::PermissionsExt;
    let (_root, paths) = boot_fixture();
    let module = paths.module("duck-toolbox");
    write(
        &module.join("prop.sh"),
        "printf 'prop %s\\n' \"$*\" >> \"${0%/*}/order\"\n",
    )
    .unwrap();
    write(
        &module.join("play-integrity/pif-engine"),
        "#!/bin/sh\nprintf 'integrity %s\\n' \"$*\" >> \"$PIF_ENGINE_MODULE/../order\"\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(
        module.join("play-integrity/pif-engine"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    run_boot(&paths, || crate::boot::stages(&module)).unwrap();
    assert!(crate::gate::startup_ready_at(&paths.root));
    assert_eq!(
        fs::read_to_string(module.join("order")).unwrap(),
        "prop \nintegrity stage late\nprop --fallback\n"
    );
    fs::remove_file(paths.file("ready")).unwrap();
    write(&module.join("prop.sh"), "exit 1\n").unwrap();
    let error = run_boot(&paths, || crate::boot::stages(&module)).unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("legacy property pass failed"), "{message}");
    assert!(message.contains("exit status: 1"), "{message}");
    assert_eq!(status(&paths).unwrap()["startup_error"], message);
    assert!(!crate::gate::startup_ready_at(&paths.root));
}

#[cfg(unix)]
#[test]
fn slow_integrity_boot_finishes_before_readiness_without_premature_fallback() {
    use std::os::unix::fs::PermissionsExt;
    let (_root, paths) = boot_fixture();
    let module = paths.module("duck-toolbox");
    write(
        &module.join("prop.sh"),
        "printf 'prop %s\\n' \"$*\" >> \"${0%/*}/order\"\n",
    )
    .unwrap();
    let engine = module.join("play-integrity/pif-engine");
    write(
        &engine,
        "#!/bin/sh\nsleep 5.2\nprintf 'integrity complete\\n' >> \"$PIF_ENGINE_MODULE/../order\"\n",
    )
    .unwrap();
    fs::set_permissions(&engine, fs::Permissions::from_mode(0o755)).unwrap();
    run_boot(&paths, || crate::boot::stages(&module)).unwrap();
    assert!(crate::gate::startup_ready_at(&paths.root));
    assert_eq!(
        fs::read_to_string(module.join("order")).unwrap(),
        "prop \nintegrity complete\n"
    );
}

#[test]
fn nul_characters_are_rejected_before_a_property_plan_can_be_applied() {
    for content in [
        r#"[[apps]]
package='com.app'
model="bad\u0000value"
"#,
        r#"[[apps]]
package='com.app'
[apps.custom_props]
"ro.bad\u0000key"='__DELETE__'
"#,
        r#"[templates.unused]
model="bad\u0000value"
"#,
    ] {
        assert!(
            crate::config::Config::from_toml(content)
                .unwrap_err()
                .is::<crate::config::ConfigValidationError>()
        );
    }
    assert!(
        crate::config::Config::from_toml(
            r#"[[apps]]
package='com.app'
model='literal\u0000text'
"#
        )
        .is_ok()
    );
}

#[test]
fn uninstall_keeps_a_pending_global_cleanup_visible_to_the_shell() {
    let (_root, paths) = fixture();
    write(&paths.file("enabled"), "initial").unwrap();
    write(
        &paths.file("cleanup-failed"),
        "boot-test:global_cleanup_pending",
    )
    .unwrap();
    assert!(uninstall_at(&paths).is_err());
    assert!(!paths.enabled().unwrap());
    assert!(paths.file("cleanup-failed").exists());
    fs::remove_file(paths.file("cleanup-failed")).unwrap();
    assert!(uninstall_at(&paths).is_ok());
}

#[test]
fn startup_cannot_overwrite_a_same_boot_orphan_but_clears_a_previous_boot() {
    let (_root, paths) = boot_fixture();
    let marker = crate::global_marker::path(&paths.root);
    write(&marker, "boot-test\n2000000000\n42\ninitial\n").unwrap();
    assert!(
        run_boot(&paths, || panic!(
            "orphaned globals must not become a new baseline"
        ))
        .is_err()
    );
    assert!(marker.exists());
    assert!(!crate::gate::startup_ready_at(&paths.root));
    write(&marker, "previous-boot\n2000000000\n42\ninitial\n").unwrap();
    run_boot(&paths, || Ok(())).unwrap();
    assert!(!marker.exists());
    assert!(crate::gate::startup_ready_at(&paths.root));
}

#[cfg(unix)]
#[test]
fn completed_transactions_release_locks_inherited_by_a_forked_child() {
    const CHILD: &str = "DEVICE_FAKER_TEST_INHERITED_STATE_LOCKS";
    if std::env::var_os(CHILD).is_none() {
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "state::tests::completed_transactions_release_locks_inherited_by_a_forked_child"
                ])
                .env(CHILD, "1")
                .status()
                .unwrap()
                .success()
        );
        return;
    }
    struct PausedChild(libc::pid_t);
    impl Drop for PausedChild {
        fn drop(&mut self) {
            // SAFETY: this test owns the unreaped child until this guard is dropped.
            unsafe {
                libc::kill(self.0, libc::SIGKILL);
                while libc::waitpid(self.0, std::ptr::null_mut(), 0) < 0 {
                    if std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
                        break;
                    }
                }
            }
        }
    }
    fn fork_paused() -> PausedChild {
        // SAFETY: the isolated child only calls async-signal-safe pause before being reaped.
        let pid = unsafe { libc::fork() };
        assert!(pid >= 0);
        if pid == 0 {
            loop {
                unsafe {
                    libc::pause();
                }
            }
        }
        PausedChild(pid)
    }
    let (_root, paths) = boot_fixture();
    {
        let lock = paths.lock().unwrap();
        let _child = fork_paused();
        assert!(paths.lock().is_err(), "an active writer remains exclusive");
        drop(lock);
        assert!(
            paths.lock().is_ok(),
            "an inherited descriptor must not retain a completed write lock"
        );
    }
    let mut child = None;
    run_boot(&paths, || {
        child = Some(fork_paused());
        Ok(())
    })
    .unwrap();
    let _child = child.unwrap();
    fs::remove_file(paths.file("ready")).unwrap();
    let marker = crate::global_marker::path(&paths.root);
    write(&marker, "previous-boot\n2000000000\n42\ninitial\n").unwrap();
    let mut ran = false;
    let result = run_boot(&paths, || {
        ran = true;
        Ok(())
    })
    .unwrap();
    assert_eq!(result["startup_ready"], true);
    assert!(
        ran,
        "an inherited descriptor must not retain a completed boot lock"
    );
    assert!(!marker.exists());
}
