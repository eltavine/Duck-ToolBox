//! Writes the matching identity into OhMyKeymint's `config.toml`.
//!
//! OhMyKeymint 1.2+ keeps the attestation identity in `[device]`. The file also
//! holds private `[crypto]` material, so this module edits only documented
//! identity keys and never returns the rendered file or its secrets.

use anyhow::{Context, Result, bail};
use duck_core::Sysroot;
use serde::Serialize;
use toml_edit::{DocumentMut, Item, Table, value};

use crate::DeviceIdsProfile;

const CONFIG_PATH: &str = "data/misc/keystore/omk/config.toml";
const INJECTOR_PATH: &str = "data/misc/keystore/omk/injector.toml";

#[derive(Debug, Clone, Serialize)]
pub struct OhMyKeymintResult {
    pub path: String,
    pub dry_run: bool,
    pub restart_required: bool,
    pub changed: Vec<String>,
    pub scoop_updated: bool,
    pub supported: bool,
}

/// Applies a profile to an existing OhMyKeymint configuration.
///
/// A missing configuration is reported as unsupported rather than created:
/// OhMyKeymint seeds required cryptographic material itself, and inventing it
/// would produce an unusable configuration.
pub fn write(
    sysroot: &Sysroot,
    profile: &DeviceIdsProfile,
    package: Option<&str>,
) -> Result<OhMyKeymintResult> {
    let path = sysroot.path(CONFIG_PATH);
    let raw = duck_core::fs::read_optional(&path)?.with_context(|| {
        "OhMyKeymint config.toml not found; only supported when OhMyKeymint is installed and initialised"
    })?;
    let mut document: DocumentMut = raw.parse().context("parse OhMyKeymint config.toml")?;
    if document.get("version").and_then(Item::as_integer) != Some(3) {
        bail!("unsupported OhMyKeymint config version; only version 3 is supported");
    }

    let device = document
        .entry("device")
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
        .context("OhMyKeymint [device] is not a table")?;
    let changed = apply(device, profile);
    let scoop_updated =
        package.is_some_and(|name| add_scoop(sysroot, name, profile.dry_run).unwrap_or(false));

    if profile.dry_run {
        return Ok(OhMyKeymintResult {
            path: path.display().to_string(),
            dry_run: true,
            restart_required: false,
            changed,
            scoop_updated,
            supported: true,
        });
    }

    duck_core::fs::write_bytes_preserving(&path, document.to_string().as_bytes())?;
    if let Some(name) = package {
        add_scoop(sysroot, name, false)?;
    }
    Ok(OhMyKeymintResult {
        path: path.display().to_string(),
        dry_run: false,
        restart_required: true,
        changed,
        scoop_updated,
        supported: true,
    })
}

fn add_scoop(sysroot: &Sysroot, package: &str, dry_run: bool) -> Result<bool> {
    if package.is_empty() {
        bail!("package name must not be empty");
    }
    let path = sysroot.path(INJECTOR_PATH);
    let raw = duck_core::fs::read_optional(&path)?.with_context(|| {
        "OhMyKeymint injector.toml not found; only supported when OhMyKeymint is installed and initialised"
    })?;
    let mut document: DocumentMut = raw.parse().context("parse OhMyKeymint injector.toml")?;
    let scoop = document
        .entry("scoop")
        .or_insert_with(|| toml_edit::Item::Value(toml_edit::Value::Array(toml_edit::Array::new())))
        .as_array_mut()
        .context("OhMyKeymint injector.toml scoop is not an array")?;
    if scoop.iter().any(|entry| entry.as_str() == Some(package)) {
        return Ok(false);
    }
    if !dry_run {
        scoop.push(package);
        duck_core::fs::write_bytes_preserving(&path, document.to_string().as_bytes())?;
    }
    Ok(true)
}

fn apply(device: &mut Table, profile: &DeviceIdsProfile) -> Vec<String> {
    let mut changed = Vec::new();
    for (key, value_text) in [
        ("brand", profile.brand.as_str()),
        ("device", profile.device.as_str()),
        ("product", profile.product.as_str()),
        ("manufacturer", profile.manufacturer.as_str()),
        ("model", profile.model.as_str()),
        ("serial", profile.serial.as_str()),
        ("imei", profile.imei.as_str()),
        ("imei2", profile.imei2.as_str()),
        ("meid", profile.meid.as_str()),
    ] {
        if set_string(device, key, value_text) {
            changed.push(key.to_owned());
        }
    }
    // The configured values must win over telephony discovery for the primary
    // and optional second identifiers to match the exported profile.
    if set_bool(device, "overrideTelephonyProperties", true) {
        changed.push("overrideTelephonyProperties".to_owned());
    }
    changed
}

fn set_string(table: &mut Table, key: &str, text: &str) -> bool {
    set_value(table, key, |item| item.as_str() == Some(text), value(text))
}

fn set_bool(table: &mut Table, key: &str, flag: bool) -> bool {
    set_value(table, key, |item| item.as_bool() == Some(flag), value(flag))
}

fn set_value(table: &mut Table, key: &str, same: impl Fn(&Item) -> bool, mut next: Item) -> bool {
    match table.get_mut(key) {
        Some(item) if same(item) => false,
        Some(item) => {
            if let Some(existing) = item.as_value() {
                *next.as_value_mut().expect("new value").decor_mut() = existing.decor().clone();
            }
            *item = next;
            true
        }
        None => {
            table.insert(key, next);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{apply, set_string};
    use crate::DeviceIdsProfile;
    use toml_edit::DocumentMut;

    #[test]
    fn edits_only_identity_fields_and_preserves_crypto() {
        let raw = r#"version = 3
[crypto]
root_kek_seed = "secret"
[device]
brand = "old"
imei = ""
"#;
        let mut document: DocumentMut = raw.parse().unwrap();
        let device = document["device"].as_table_mut().unwrap();
        let profile = DeviceIdsProfile {
            brand: "google".into(),
            device: "panther".into(),
            product: "panther".into(),
            manufacturer: "Google".into(),
            model: "Pixel 7".into(),
            serial: "ABC123".into(),
            imei: "111111111111111".into(),
            ..DeviceIdsProfile::default()
        };
        let changed = apply(device, &profile);
        assert!(changed.contains(&"brand".to_owned()));
        assert!(changed.contains(&"overrideTelephonyProperties".to_owned()));
        assert_eq!(document["device"]["serial"].as_str(), Some("ABC123"));
        assert_eq!(document["crypto"]["root_kek_seed"].as_str(), Some("secret"));
        assert_eq!(document["device"]["imei2"].as_str(), Some(""));
    }

    #[test]
    fn scoop_is_added_only_on_apply() {
        let root = tempfile::tempdir().unwrap();
        let sysroot = duck_core::Sysroot::new(root.path());
        let dir = sysroot.path("data/misc/keystore/omk");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("config.toml"),
            "version = 3\n[crypto]\nroot_kek_seed = \"secret\"\n[device]\nbrand = \"old\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("injector.toml"),
            "scoop = [\"com.existing\"]\n[main]\nenabled = true\n",
        )
        .unwrap();
        let mut profile = DeviceIdsProfile {
            brand: "google".into(),
            serial: "ABC123".into(),
            dry_run: true,
            ..DeviceIdsProfile::default()
        };
        let preview = super::write(&sysroot, &profile, Some("com.example.app")).unwrap();
        assert!(preview.dry_run);
        assert!(preview.scoop_updated);
        let injector = std::fs::read_to_string(dir.join("injector.toml")).unwrap();
        assert!(!injector.contains("com.example.app"));

        profile.dry_run = false;
        let applied = super::write(&sysroot, &profile, Some("com.example.app")).unwrap();
        assert!(!applied.dry_run);
        assert!(applied.restart_required);
        assert!(applied.scoop_updated);
        let injector = std::fs::read_to_string(dir.join("injector.toml")).unwrap();
        assert!(injector.contains("com.example.app"));
    }

    #[test]
    fn unchanged_value_is_not_reported() {
        let mut document: DocumentMut = "[device]\nbrand = \"google\"\n".parse().unwrap();
        let table = document["device"].as_table_mut().unwrap();
        assert!(!set_string(table, "brand", "google"));
    }
}
