// SPDX-License-Identifier: GPL-3.0-only
// Derived from Play Integrity Fork migrate.sh and native configuration handling.
// Upstream 23ec56c2440c4fd1a5e893a23ef7861d6366a828; modified 2026-10-24:
// bounded parsing, non-destructive migration, preserved custom fields and previews.
use crate::{Engine, files};
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub type Entries = BTreeMap<String, String>;
pub const SYSTEM_PATCH: &str = "ro.build.version.security_patch";
pub const PATCH_MODE: &str = "systemPatchProperty";
const COMMENTED_PATCH_KEYS: [&str; 2] = [SYSTEM_PATCH, "*.security_patch"];
pub fn has_patch_policy(entries: &Entries) -> bool {
    entries.get(PATCH_MODE).is_some_and(|mode| !mode.is_empty())
}

pub const ADVANCED: &[(&str, &str)] = &[
    ("fullInjection", "1"),
    ("spoofBuild", "1"),
    ("spoofProps", "1"),
    ("spoofProvider", "0"),
    ("spoofSignature", "0"),
    ("spoofVendingBuild", ""),
    ("spoofVendingFinger", "0"),
    ("spoofVendingSdk", "0"),
    ("verboseLogs", "0"),
];
const BOOLEAN_FLAGS: &[&str] = &[
    "fullInjection",
    "spoofBuild",
    "spoofProps",
    "spoofProvider",
    "spoofSignature",
    "spoofVendingBuild",
];

pub fn parse(raw: &str, format: &str) -> Result<Entries> {
    if !["auto", "prop", "json"].contains(&format) {
        bail!("unsupported format: {format}");
    }
    if raw.len() > 64 * 1024 {
        bail!("configuration exceeds 64 KiB");
    }
    let mut entries = Entries::new();
    let mut commented_patch = false;
    if format == "json" || raw.trim_start().starts_with('{') {
        // Legacy PIF JSON permits // and /* */ comments, but not inside string values.
        let (clean, commented) = strip_comments(raw)?;
        commented_patch = commented;
        let value: Value = serde_json::from_str(&clean)?;
        let object = value
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("expected JSON object"))?;
        for (key, value) in object {
            let text = match value {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => (*b as u8).to_string(),
                _ => bail!("{key}: expected scalar"),
            };
            entries.insert(key.clone(), text);
        }
    } else if format == "prop" || format == "auto" {
        for (number, line) in raw.lines().enumerate() {
            let line = line.trim();
            if let Some(comment) = line.strip_prefix('#') {
                commented_patch |= comment
                    .split_once('=')
                    .is_some_and(|(key, _)| COMMENTED_PATCH_KEYS.contains(&key.trim()));
                continue;
            }
            if line.is_empty() {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| anyhow::anyhow!("line {}: expected key=value", number + 1))?;
            entries.insert(
                key.trim().into(),
                value.split('#').next().unwrap_or_default().trim().into(),
            );
        }
    } else {
        bail!("unsupported format: {format}");
    }
    if commented_patch && !entries.is_empty() && !entries.contains_key(SYSTEM_PATCH) {
        entries
            .entry(PATCH_MODE.into())
            .or_insert_with(|| "system".into());
    }
    for (key, value) in &mut entries {
        if BOOLEAN_FLAGS.contains(&key.as_str())
            || matches!(
                key.as_str(),
                "spoofVendingFinger" | "spoofVendingSdk" | "DEBUG"
            )
        {
            if value.eq_ignore_ascii_case("true") {
                *value = "1".into();
            } else if value.eq_ignore_ascii_case("false") {
                *value = "0".into();
            }
        }
    }
    validate(&entries)?;
    Ok(entries)
}
fn strip_comments(raw: &str) -> Result<(String, bool)> {
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    let mut string = false;
    let mut escape = false;
    let mut commented_patch = false;
    while let Some(c) = chars.next() {
        if string {
            out.push(c);
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                string = false;
            }
            continue;
        }
        if c == '"' {
            string = true;
            out.push(c);
        } else if c == '/' && chars.peek() == Some(&'/') {
            chars.next();
            let comment: String = chars.by_ref().take_while(|&ch| ch != '\n').collect();
            commented_patch |= comment
                .trim_start()
                .strip_prefix('"')
                .and_then(|field| field.split_once('"'))
                .is_some_and(|(key, rest)| {
                    COMMENTED_PATCH_KEYS.contains(&key) && rest.trim_start().starts_with(':')
                });
            out.push('\n');
        } else if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut closed = false;
            while let Some(ch) = chars.next() {
                if ch == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    closed = true;
                    break;
                }
                if ch == '\n' {
                    out.push('\n');
                }
            }
            if !closed {
                bail!("unterminated JSON comment");
            }
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    Ok((out, commented_patch))
}
pub fn validate(entries: &Entries) -> Result<()> {
    if entries.len() > 512 {
        bail!("too many entries (maximum 512)");
    }
    match entries.get(PATCH_MODE).map(String::as_str).unwrap_or("") {
        "" | "system" | "build" => {}
        "explicit"
            if entries
                .get(SYSTEM_PATCH)
                .is_some_and(|v| crate::rules::valid_patch_date(v)) => {}
        "explicit" => bail!("{SYSTEM_PATCH}: expected YYYY-MM-DD for explicit override"),
        _ => bail!("{PATCH_MODE}: expected system, build, explicit or an empty value"),
    }
    for (key, value) in entries {
        if key.is_empty()
            || key.len() > 128
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._*".contains(&b))
        {
            bail!("invalid field name: {key}");
        }
        if value.len() > 4096 || value.contains(['\0', '\n', '\r']) {
            bail!("invalid value: {key}");
        }
        if matches!(
            key.as_str(),
            "DEVICE_INITIAL_SDK_INT"
                | "SDK_INT"
                | "SDK_INT_FULL"
                | "PREVIEW_SDK_INT"
                | "RESOURCES_SDK_INT"
                | "MEDIA_PERFORMANCE_CLASS"
                | "ro.product.first_api_level"
                | "ro.board.first_api_level"
        ) && !value.is_empty()
            && value.parse::<i32>().ok().is_none_or(|number| number < 0)
        {
            bail!("{key}: expected a non-negative 32-bit integer or an empty value");
        }
        if BOOLEAN_FLAGS.contains(&key.as_str()) && !matches!(value.as_str(), "0" | "1" | "") {
            bail!("{key}: expected 0 or 1");
        }
        if matches!(key.as_str(), "verboseLogs" | "spoofVendingSdk")
            && !value.is_empty()
            && value.parse::<u32>().is_err()
        {
            bail!("{key}: expected non-negative integer");
        }
        if key == "verboseLogs" && !value.is_empty() && value.parse::<u32>()? > 100 {
            bail!("verboseLogs: maximum 100");
        }
        if key == "spoofVendingSdk" && !value.is_empty() && value.parse::<u32>()? > 100 {
            bail!("spoofVendingSdk: maximum 100");
        }
    }
    Ok(())
}
pub fn migrate(entries: &mut Entries, advanced: bool, force: bool) {
    let fingerprint = entries.get("FINGERPRINT").cloned().unwrap_or_default();
    let pieces: Vec<_> = fingerprint.split(['/', ':']).collect();
    if pieces.len() == 8 {
        for (key, value) in [
            "BRAND",
            "PRODUCT",
            "DEVICE",
            "RELEASE",
            "ID",
            "INCREMENTAL",
            "TYPE",
            "TAGS",
        ]
        .into_iter()
        .zip(pieces)
        {
            if force || entries.get(key).is_none_or(String::is_empty) {
                entries.insert(key.into(), value.into());
            }
        }
    }
    if let Some(value) = entries.remove("VERBOSE_LOGS") {
        entries.entry("verboseLogs".into()).or_insert(value);
    }
    if entries.contains_key("spoofVendingBuild")
        && let Some(value) = entries.remove("DEBUG")
    {
        entries
            .entry("verboseLogs".into())
            .or_insert(if value == "1" { "1" } else { "0" }.into());
    }
    for &(field, prop) in crate::rules::BUILD_PROPERTIES {
        if prop == SYSTEM_PATCH && has_patch_policy(entries) {
            continue;
        }
        if let Some(value) = entries.get(field).cloned() {
            entries.entry(prop.into()).or_insert(value);
        }
    }
    if advanced {
        for (key, value) in ADVANCED {
            entries.entry((*key).into()).or_insert((*value).into());
        }
    }
}
pub fn serialize(entries: &Entries, format: &str) -> Result<String> {
    if format == "json" {
        Ok(serde_json::to_string_pretty(entries)? + "\n")
    } else {
        Ok(entries.iter().map(|(k, v)| format!("{k}={v}\n")).collect())
    }
}
fn display(entries: &Entries) -> Result<String> {
    serialize(
        entries,
        if entries.values().any(|v| v.contains('#')) {
            "json"
        } else {
            "prop"
        },
    )
}
pub fn current(engine: &Engine) -> Result<Value> {
    let content = files::read(&engine.data.join("custom.pif.json"))?;
    let entries = parse(&content, if content.is_empty() { "prop" } else { "json" })?;
    Ok(
        json!({"content":display(&entries)?,"json":serialize(&entries,"json")?,"entries":entries,"revision":files::hash(content.as_bytes())}),
    )
}
pub fn preview(engine: &Engine, input: &Value) -> Result<Value> {
    let raw = crate::text(input, "content")?;
    let format = input["format"].as_str().unwrap_or("auto");
    let mut entries = parse(raw, format)?;
    if entries.is_empty() && input["require_entries"] == true {
        bail!("the selected file contains no configuration fields");
    }
    if input["migrate"].as_bool().unwrap_or(false) {
        migrate(
            &mut entries,
            input["advanced"].as_bool().unwrap_or(true),
            input["force"].as_bool().unwrap_or(false),
        );
    }
    validate(&entries)?;
    let old = current(engine)?;
    let before: Entries = serde_json::from_value(old["entries"].clone())?;
    // Preview materializes defaults for a new configuration. Existing files keep
    // their explicit choices and resolve missing values at runtime.
    if before.is_empty() && !entries.is_empty() {
        for (key, value) in ADVANCED {
            entries.entry((*key).into()).or_insert((*value).into());
        }
    }
    validate(&entries)?;
    if serialize(&entries, "json")?.len() > 64 * 1024 {
        bail!("serialized configuration exceeds 64 KiB");
    }
    let mut keys: Vec<_> = before.keys().chain(entries.keys()).collect();
    keys.sort();
    keys.dedup();
    let changes: Vec<_> = keys
        .into_iter()
        .filter(|key| before.get(*key) != entries.get(*key))
        .map(|key| json!({"key":key,"before":before.get(key),"after":entries.get(key)}))
        .collect();
    Ok(
        json!({"content":display(&entries)?,"json":serialize(&entries,"json")?,"entries":entries,"changes":changes,"revision":old["revision"],"warnings":crate::rules::inspect(&entries),"suggested_patch":crate::rules::suggested_patch(&entries)}),
    )
}

/// Preserve applied advanced options and the preview baseline in one write-lock scope.
pub fn identity_preview(engine: &Engine, mut entries: Entries) -> Result<Value> {
    let _lock = files::Lock::acquire(&engine.data)?;
    let previous = current(engine)?;
    retain_advanced(&mut entries, &previous["entries"]);
    let result = preview(
        engine,
        &json!({"content":serialize(&entries,"json")?,"format":"json"}),
    )?;
    if result["revision"] != previous["revision"] {
        bail!("configuration changed while preparing the candidate; preview again");
    }
    Ok(result)
}

pub fn retain_advanced(entries: &mut Entries, previous: &Value) {
    for (key, _) in ADVANCED {
        if let Some(value) = previous[*key].as_str() {
            entries.insert((*key).into(), value.into());
        }
    }
    if let Some(mode) = previous[PATCH_MODE].as_str() {
        entries.insert(PATCH_MODE.into(), mode.into());
        if mode == "explicit"
            && let Some(value) = previous[SYSTEM_PATCH].as_str()
        {
            entries.insert(SYSTEM_PATCH.into(), value.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_preview_preserves_advanced_options_and_uses_the_same_revision() {
        let root = tempfile::tempdir().unwrap();
        let engine = Engine {
            data: root.path().join("data"),
            module: root.path().join("module"),
            sysroot: root.path().join("sys"),
        };
        files::atomic(
            &engine.data.join("custom.pif.json"),
            br#"{"MODEL":"Saved","fullInjection":"0","spoofVendingBuild":"0","spoofProps":"0","spoofProvider":"1"}"#,
        )
        .unwrap();
        let before = current(&engine).unwrap();
        let mut entries = parse("MODEL=Candidate", "prop").unwrap();
        migrate(&mut entries, true, false);
        let result = identity_preview(&engine, entries.clone()).unwrap();
        assert_eq!(result["entries"]["MODEL"], "Candidate");
        assert_eq!(result["entries"]["spoofProps"], "0");
        assert_eq!(result["entries"]["spoofProvider"], "1");
        assert_eq!(result["entries"]["fullInjection"], "0");
        assert_eq!(result["entries"]["spoofVendingBuild"], "0");
        assert_eq!(result["revision"], before["revision"]);
        assert_eq!(current(&engine).unwrap(), before);
        let _lock = files::Lock::acquire(&engine.data).unwrap();
        assert!(identity_preview(&engine, entries).is_err());
    }
    #[test]
    fn legacy_and_unknown_fields_survive_migration() {
        let mut e=parse("{\n// old\n\"FINGERPRINT\":\"google/p/d:16/ID/123:user/release-keys\",\"EXTRA\":\"https://a/b\",\"VERBOSE_LOGS\":\"2\"}","json").unwrap();
        migrate(&mut e, true, false);
        assert_eq!(e["RELEASE"], "16");
        assert_eq!(e["EXTRA"], "https://a/b");
        assert_eq!(e["verboseLogs"], "2");
        assert_eq!(e["ro.build.fingerprint"], e["FINGERPRINT"]);
    }
    #[test]
    fn commented_system_patch_survives_import_and_migration() {
        for raw in [
            "SECURITY_PATCH=2026-10-05\n# ro.build.version.security_patch=2026-10-05",
            "SECURITY_PATCH=2026-10-05\n# *.security_patch=2026-10-05",
            "{\n // \"ro.build.version.security_patch\": \"2026-10-05\",\n \"SECURITY_PATCH\": \"2026-10-05\"\n}",
        ] {
            let mut entries = parse(raw, "auto").unwrap();
            migrate(&mut entries, true, true);
            assert_eq!(entries[PATCH_MODE], "system");
            assert!(!entries.contains_key(SYSTEM_PATCH));
            assert_eq!(crate::rules::suggested_patch(&entries), None);
            assert_eq!(
                parse(&serialize(&entries, "json").unwrap(), "json").unwrap(),
                entries
            );
        }
        let active = parse(
            "# ro.build.version.security_patch=2026-10-05\nro.build.version.security_patch=2026-09-05",
            "prop",
        ).unwrap();
        assert!(!active.contains_key(PATCH_MODE));
        let string = parse(
            r#"{"EXTRA":"// \"ro.build.version.security_patch\": nope"}"#,
            "json",
        )
        .unwrap();
        assert!(!string.contains_key(PATCH_MODE));
        let vendor = parse(
            "MODEL=Phone\n#ro.vendor.build.security_patch=2026-10-05",
            "prop",
        )
        .unwrap();
        assert!(!vendor.contains_key(PATCH_MODE));
        assert!(
            parse("#ro.build.version.security_patch=2026-10-05", "prop")
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn explicit_system_patch_requires_a_calendar_date() {
        assert!(parse("systemPatchProperty=explicit", "prop").is_err());
        for date in ["2026-02-29", "2026-10", "2028-02-29"] {
            let raw = format!("systemPatchProperty=explicit\n{SYSTEM_PATCH}={date}");
            assert_eq!(parse(&raw, "prop").is_ok(), date == "2028-02-29");
        }
    }
    #[test]
    fn only_a_saved_patch_choice_overrides_the_candidate_policy() {
        let mut previous = parse("MODEL=Existing", "prop").unwrap();
        migrate(&mut previous, true, false);
        let mut candidate = parse("MODEL=Candidate\n#*.security_patch=2026-10-05", "prop").unwrap();
        retain_advanced(&mut candidate, &json!(previous));
        assert_eq!(candidate[PATCH_MODE], "system");
        retain_advanced(&mut candidate, &json!({PATCH_MODE:""}));
        assert_eq!(candidate[PATCH_MODE], "");
    }
    #[test]
    fn kow_prop_flags_are_normalized_without_overwriting_explicit_choices() {
        let mut entries = parse(
            "MODEL=Phone\nspoofBuild=true\nspoofProps=false\nspoofVendingBuild=true\nspoofVendingFinger=false\nspoofVendingSdk=true\nDEBUG=false\nfullInjection=1\nEXTRA=true",
            "prop",
        )
        .unwrap();
        migrate(&mut entries, true, false);
        assert_eq!(entries["spoofBuild"], "1");
        assert_eq!(entries["spoofProps"], "0");
        assert_eq!(entries["spoofVendingBuild"], "1");
        assert_eq!(entries["spoofVendingFinger"], "0");
        assert_eq!(entries["spoofVendingSdk"], "1");
        assert_eq!(entries["verboseLogs"], "0");
        assert_eq!(entries["EXTRA"], "true");
        assert!(
            crate::rules::inspect(&entries)
                .iter()
                .any(|item| item["code"] == "vending_build_priority")
        );
    }
    #[test]
    fn prop_last_line_wildcards_and_invalid_values() {
        let e = parse(
            "MODEL=a\r\nMODEL=b # comment\n*.security_patch=2026-10-05",
            "prop",
        )
        .unwrap();
        assert_eq!(e["MODEL"], "b");
        assert!(e.contains_key("*.security_patch"));
        assert!(parse("spoofBuild=abc", "prop").is_err());
        assert!(parse("verboseLogs=101", "prop").is_err());
        assert!(parse("bad-key=x", "prop").is_err());
        assert!(parse("{\"x\":[]}", "json").is_err());
        assert!(parse("DEVICE_INITIAL_SDK_INT=invalid", "prop").is_err());
        assert!(parse("ro.board.first_api_level=2147483648", "prop").is_err());
        assert!(parse("ro.board.first_api_level=202404", "prop").is_ok());
        assert!(parse("{}", "yaml").is_err());
    }
    #[test]
    fn migration_keeps_api_choices_and_never_invents_launch_levels() {
        let mut entries = parse("MODEL=A", "prop").unwrap();
        migrate(&mut entries, true, false);
        assert!(!entries.contains_key("DEVICE_INITIAL_SDK_INT"));
        assert!(!entries.contains_key("ro.board.first_api_level"));
        assert_eq!(entries["spoofProvider"], "0");
        entries.insert("DEVICE_INITIAL_SDK_INT".into(), "36".into());
        entries.insert("ro.board.first_api_level".into(), "35".into());
        entries.insert("spoofProvider".into(), "1".into());
        migrate(&mut entries, true, false);
        assert_eq!(entries["DEVICE_INITIAL_SDK_INT"], "36");
        assert_eq!(entries["ro.product.first_api_level"], "36");
        assert_eq!(entries["ro.board.first_api_level"], "35");
        assert_eq!(entries["spoofProvider"], "1");
    }
}
