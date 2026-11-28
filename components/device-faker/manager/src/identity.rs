//! Read-only Random ID derivation previews and KeyMint export projections.
use crate::config::{Config, MergedAppConfig};
use anyhow::{Context as _, Result};
use serde_json::{Value, json};

fn derive_for_package(
    config: &Config,
    seed: &str,
    package: &str,
    profile: &MergedAppConfig,
) -> Result<duck_identity::IdentityPlan> {
    let user_id = package
        .rsplit_once('@')
        .and_then(|(_, value)| value.parse::<u32>().ok())
        .unwrap_or(0);
    let base = package.split('@').next().unwrap_or(package);
    let family =
        duck_identity::Family::for_device(profile.brand.as_deref(), profile.model.as_deref());
    let device = duck_identity::DeviceInfo {
        model: profile.model.as_deref().unwrap_or("Pixel 7"),
        build_id: profile.build_id.as_deref().unwrap_or("CP4A.261105.040.A1"),
        android_version: profile.android_version.as_deref().unwrap_or("17"),
    };
    let mut options = config.identity.options.clone();
    if options
        .tac
        .as_deref()
        .is_none_or(|value| value.trim().is_empty())
        && options
            .overrides
            .imei
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        options.tac = Some(
            duck_identity::suggested_tac(profile.brand.as_deref(), profile.model.as_deref())
                .to_owned(),
        );
    }
    duck_identity::derive_with_options(
        seed,
        &profile.identity_key(),
        base,
        user_id,
        family,
        device,
        &options,
    )
}

fn first_random_target(config: &Config) -> Option<(String, MergedAppConfig)> {
    for template in config.templates.values() {
        if template.random_device_id != Some(true) {
            continue;
        }
        for package in &template.packages {
            if let Some(merged) = config.get_merged_config(package)
                && merged.random_device_id
            {
                return Some((package.clone(), merged));
            }
        }
    }
    for app in &config.apps {
        if app.random_device_id == Some(true)
            && let Some(merged) = config.get_merged_config(&app.package)
            && merged.random_device_id
        {
            return Some((app.package.clone(), merged));
        }
    }
    None
}

fn keymint_projection(
    package: &str,
    profile: &MergedAppConfig,
    plan: &duck_identity::IdentityPlan,
) -> Value {
    json!({
        "brand": profile.brand.clone().unwrap_or_default(),
        "device": profile.device.clone().unwrap_or_default(),
        "product": profile.product.clone().unwrap_or_default(),
        "serial": plan.serial,
        "manufacturer": profile.manufacturer.clone().unwrap_or_default(),
        "model": profile.model.clone().unwrap_or_default(),
        "imei": plan.imei.first().cloned().unwrap_or_default(),
        "imei2": plan.imei.get(1).cloned().unwrap_or_default(),
        "meid": plan.meid.first().cloned().unwrap_or_default(),
        "meid2": plan.meid.get(1).cloned().unwrap_or_default(),
        "dry_run": true,
        "profile": package,
        "supported": "KeyMint ID writes require OhMyKeymint or another provisionable KeyMint/Keymaster TA"
    })
}

pub fn keymint_profile(content: &str, requested_target: Option<&str>) -> Result<Value> {
    let config = Config::from_toml(content)?;
    let seed = config
        .identity
        .seed
        .as_deref()
        .context("random device identity has no seed")?;
    let (package, profile) = match requested_target.map(str::trim).filter(|t| !t.is_empty()) {
        Some(target) => {
            let base = target.split('@').next().unwrap_or(target);
            let merged = config
                .get_merged_config(target)
                .or_else(|| config.get_merged_config(base))
                .with_context(|| format!("configured profile not found for '{target}'"))?;
            anyhow::ensure!(
                merged.random_device_id,
                "profile '{target}' does not have random_device_id enabled"
            );
            (target.to_owned(), merged)
        }
        None => first_random_target(&config).context("no random device profile is configured")?,
    };
    let plan = derive_for_package(&config, seed, &package, &profile)?;
    Ok(keymint_projection(&package, &profile, &plan))
}

pub fn identity_preview(content: &str, requested_target: Option<&str>) -> Result<Value> {
    let summary = crate::document::inspect(content)?;
    let config = Config::from_toml(content)?;
    let mut targets = Vec::new();
    for (name, template) in &config.templates {
        for pkg in &template.packages {
            if !targets.iter().any(|t: &Value| t["package"] == *pkg) {
                let merged = config.get_merged_config(pkg);
                targets.push(json!({
                    "package": pkg,
                    "source": format!("template:{name}"),
                    "random_device_id": merged.as_ref().is_some_and(|m| m.random_device_id),
                    "model": merged.as_ref().and_then(|m| m.model.clone()).unwrap_or_default(),
                }));
            }
        }
    }
    for app in &config.apps {
        let merged = config.get_merged_config(&app.package);
        if let Some(existing) = targets.iter_mut().find(|t| t["package"] == app.package) {
            *existing = json!({
                "package": app.package,
                "source": "app",
                "random_device_id": merged.as_ref().is_some_and(|m| m.random_device_id),
                "model": merged.as_ref().and_then(|m| m.model.clone()).unwrap_or_default(),
            });
        } else {
            targets.push(json!({
                "package": app.package,
                "source": "app",
                "random_device_id": merged.as_ref().is_some_and(|m| m.random_device_id),
                "model": merged.as_ref().and_then(|m| m.model.clone()).unwrap_or_default(),
            }));
        }
    }

    let selected = requested_target
        .filter(|pkg| !pkg.trim().is_empty())
        .and_then(|pkg| config.get_merged_config(pkg).map(|m| (pkg.to_owned(), m)))
        .or_else(|| first_random_target(&config))
        .or_else(|| {
            targets.first().and_then(|item| {
                let pkg = item["package"].as_str()?;
                config.get_merged_config(pkg).map(|m| (pkg.to_owned(), m))
            })
        });

    let (selected_target, plan, keymint) = match (config.identity.seed.as_deref(), selected) {
        (Some(seed), Some((pkg, profile))) => {
            let derived = derive_for_package(&config, seed, &pkg, &profile)?;
            let km = keymint_projection(&pkg, &profile, &derived);
            (Some(pkg), Some(serde_json::to_value(&derived)?), Some(km))
        }
        (_, Some((pkg, _))) => (Some(pkg), None, None),
        _ => (None, None, None),
    };

    Ok(json!({
        "has_seed": config.identity.seed.is_some(),
        "targets": targets,
        "selected_target": selected_target,
        "plan": plan,
        "keymint": keymint,
        "summary": summary,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_preview_applies_custom_options_and_overrides() {
        let seed = "11".repeat(32);
        let toml = format!(
            r#"
[identity]
seed = "{seed}"
tac = "35998877"
mcc_mnc = "46000"
spoof_vulkan = false

[identity.overrides]
serial = "CUSTOMSER12345"
mac = "02:AA:BB:CC:DD:EE"

[[apps]]
package = "com.example.alpha"
model = "Pixel 9"
brand = "google"
random_device_id = true
"#
        );
        let preview = identity_preview(&toml, Some("com.example.alpha")).unwrap();
        assert_eq!(preview["has_seed"], true);
        assert_eq!(preview["selected_target"], "com.example.alpha");
        assert_eq!(preview["plan"]["serial"], "CUSTOMSER12345");
        assert_eq!(preview["plan"]["tac"], "35998877");
        assert_eq!(preview["plan"]["mac"], "02:aa:bb:cc:dd:ee");
        assert_eq!(preview["plan"]["vulkan_device_uuid"], "");
        assert!(
            preview["plan"]["imsi"][0]
                .as_str()
                .unwrap()
                .starts_with("46000")
        );
        assert_eq!(preview["keymint"]["serial"], "CUSTOMSER12345");
    }

    #[test]
    fn first_random_target_skips_packages_overridden_with_random_disabled() {
        let seed = "22".repeat(32);
        let toml = format!(
            r#"
[identity]
seed = "{seed}"

[templates.pixel]
packages = ["com.example.disabled", "com.example.enabled"]
model = "Pixel 9"
random_device_id = true

[[apps]]
package = "com.example.disabled"
model = "Pixel 9"
random_device_id = false
"#
        );
        let km = keymint_profile(&toml, None).unwrap();
        assert_eq!(km["profile"], "com.example.enabled");
    }

    #[test]
    fn keymint_profile_for_selects_explicit_package_and_uses_brand_tac() {
        let seed = "33".repeat(32);
        let toml = format!(
            r#"
[identity]
seed = "{seed}"

[[apps]]
package = "com.example.pixel"
brand = "google"
model = "Pixel 9"
random_device_id = true

[[apps]]
package = "com.example.samsung"
brand = "samsung"
model = "SM-S928B"
random_device_id = true

[[apps]]
package = "com.example.off"
brand = "samsung"
model = "SM-S928B"
random_device_id = false
"#
        );
        let km = keymint_profile(&toml, Some("com.example.samsung")).unwrap();
        assert_eq!(km["profile"], "com.example.samsung");
        assert!(km["imei"].as_str().unwrap().starts_with("35280911"));
        assert!(keymint_profile(&toml, Some("com.example.off")).is_err());
        assert!(keymint_profile(&toml, Some("com.example.missing")).is_err());
    }
}
