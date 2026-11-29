//! Persistent FreeKeybox client configuration and atomic mode-0600 credential storage.

use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, anyhow};
use duck_core::{AppPaths, fs::write_string_atomic};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::{API_KEY_PREFIX, DEFAULT_BASE_URL, error::FreeKeyboxError};

const CONFIG_FILE: &str = "freekeybox.toml";
const SECRETS_FILE: &str = "freekeybox.secrets.toml";
const LOCK_FILE: &str = ".freekeybox.lock";
const STATE_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMode {
    #[default]
    None,
    Oauth,
    ApiKey,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedAccount {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigState {
    #[serde(default = "state_version")]
    pub version: u32,
    #[serde(default = "default_base_url")]
    pub base_url: String,
    #[serde(default)]
    pub auth_mode: AuthMode,
    #[serde(default)]
    pub api_key_prefix: Option<String>,
    #[serde(default)]
    pub account: Option<CachedAccount>,
    #[serde(default)]
    pub access_expire_unix: Option<u64>,
}

impl Default for ConfigState {
    fn default() -> Self {
        Self {
            version: STATE_VERSION,
            base_url: DEFAULT_BASE_URL.to_owned(),
            auth_mode: AuthMode::None,
            api_key_prefix: None,
            account: None,
            access_expire_unix: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct PendingDeviceFlow {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: String,
    pub expires_at_unix: u64,
    pub interval_seconds: u64,
    pub token_endpoint: String,
    #[serde(default)]
    pub revocation_endpoint: Option<String>,
}

impl PendingDeviceFlow {
    pub fn is_expired(&self, now_unix: u64) -> bool {
        now_unix >= self.expires_at_unix
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct SecretState {
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub token_endpoint: Option<String>,
    #[serde(default)]
    pub revocation_endpoint: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub pending_device: Option<PendingDeviceFlow>,
}

pub struct CredentialLock {
    _file: File,
}

pub fn lock_credentials(paths: &AppPaths) -> Result<CredentialLock> {
    paths.ensure_runtime_dirs()?;
    let lock_path = paths.var_dir.join(LOCK_FILE);
    let mut opts = OpenOptions::new();
    opts.create(true).read(true).write(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts
        .open(&lock_path)
        .with_context(|| format!("open {}", lock_path.display()))?;
    file.lock()
        .with_context(|| format!("lock {}", lock_path.display()))?;
    Ok(CredentialLock { _file: file })
}

pub fn config_path(paths: &AppPaths) -> PathBuf {
    paths.var_dir.join(CONFIG_FILE)
}

pub fn secrets_path(paths: &AppPaths) -> PathBuf {
    paths.var_dir.join(SECRETS_FILE)
}

pub fn load_config(paths: &AppPaths) -> Result<ConfigState> {
    let path = config_path(paths);
    let Some(raw) = duck_core::fs::read_optional(&path)? else {
        return Ok(ConfigState::default());
    };
    let mut state: ConfigState =
        toml::from_str(&raw).with_context(|| format!("parse {}", path.display()))?;
    state.version = STATE_VERSION;
    if state.base_url.trim().is_empty() {
        state.base_url = DEFAULT_BASE_URL.to_owned();
    }
    Ok(state)
}

pub fn save_config(paths: &AppPaths, config: &ConfigState) -> Result<()> {
    paths.ensure_runtime_dirs()?;
    let body = toml::to_string_pretty(config).context("serialize BudapestKeybox config")?;
    write_string_atomic(&config_path(paths), &body)
}

pub fn load_secrets(paths: &AppPaths) -> Result<SecretState> {
    let path = secrets_path(paths);
    let Some(mut raw) = duck_core::fs::read_optional(&path)? else {
        return Ok(SecretState::default());
    };
    let parsed = toml::from_str::<SecretState>(&raw);
    raw.zeroize();
    parsed.with_context(|| format!("parse {}", path.display()))
}

/// Atomically writes `freekeybox.secrets.toml` created directly with `0600` mode on Unix so
/// credentials are never exposed with broader permissions before rename.
pub fn save_secrets(paths: &AppPaths, secrets: &SecretState) -> Result<()> {
    paths.ensure_runtime_dirs()?;
    let path = secrets_path(paths);
    let mut body = toml::to_string_pretty(secrets).context("serialize BudapestKeybox secrets")?;
    let write_res = write_secret_atomic(&path, body.as_bytes());
    body.zeroize();
    write_res
}

/// Validates and normalizes a FreeKeybox server origin (`https://host[:port]` or `http://...`).
pub fn normalize_base_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_BASE_URL.to_owned());
    }
    let parsed = Url::parse(trimmed)
        .map_err(|error| FreeKeyboxError::InvalidEndpoint(format!("{trimmed}: {error}")))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(FreeKeyboxError::InvalidEndpoint("must use https:// or http://".into()).into());
    }
    if parsed.host_str().is_none() {
        return Err(FreeKeyboxError::InvalidEndpoint("missing host".into()).into());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(
            FreeKeyboxError::InvalidEndpoint("credentials in URL are not allowed".into()).into(),
        );
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(
            FreeKeyboxError::InvalidEndpoint("query or fragment is not allowed".into()).into(),
        );
    }
    if !matches!(parsed.path(), "" | "/") {
        return Err(FreeKeyboxError::InvalidEndpoint(
            "enter the server origin without a path, e.g. https://keybox.eltavine.com".into(),
        )
        .into());
    }
    Ok(parsed.origin().ascii_serialization())
}

/// Returns true only when `candidate` is an `http(s)` URL with the exact same origin as `base`.
pub fn is_same_origin(base: &Url, candidate: &str) -> bool {
    Url::parse(candidate).ok().is_some_and(|parsed| {
        matches!(parsed.scheme(), "https" | "http") && parsed.origin() == base.origin()
    })
}

/// Validates a personal API key and returns `(trimmed_key, visible_prefix)`.
pub fn validate_api_key(raw: &str) -> Result<(String, String)> {
    let key = raw.trim();
    if !key.starts_with(API_KEY_PREFIX) || key.len() <= API_KEY_PREFIX.len() + 4 {
        return Err(FreeKeyboxError::InvalidApiKey(
            "expected a personal API key starting with `fk_key_`".into(),
        )
        .into());
    }
    if !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(FreeKeyboxError::InvalidApiKey(
            "API key must contain only visible ASCII characters".into(),
        )
        .into());
    }
    let prefix: String = key.chars().take(12).collect();
    Ok((key.to_owned(), prefix))
}

fn write_secret_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow!("{} has no parent directory", path.display()))?;
    fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let mut rand = [0u8; 4];
    let _ = getrandom::fill(&mut rand);
    let temp = parent.join(format!(
        ".freekeybox.secrets.tmp-{nanos:x}-{}-{}",
        process::id(),
        hex::encode(rand)
    ));

    let result = (|| -> Result<()> {
        let mut file = create_secret_file(&temp)?;
        file.write_all(bytes)
            .with_context(|| format!("write {}", temp.display()))?;
        file.sync_all()
            .with_context(|| format!("sync {}", temp.display()))?;
        drop(file);
        fs::rename(&temp, path)
            .with_context(|| format!("rename {} -> {}", temp.display(), path.display()))?;
        #[cfg(unix)]
        if let Ok(dir) = File::open(parent) {
            let _ = dir.sync_all();
        }
        Ok(())
    })();

    if result.is_err() && temp.exists() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(unix)]
fn create_secret_file(path: &Path) -> Result<File> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("create {}", path.display()))?;
    // Enforce 0600 explicitly regardless of process umask.
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .with_context(|| format!("chmod 0600 {}", path.display()))?;
    Ok(file)
}

#[cfg(not(unix))]
fn create_secret_file(path: &Path) -> Result<File> {
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .with_context(|| format!("create {}", path.display()))
}

fn state_version() -> u32 {
    STATE_VERSION
}

fn default_base_url() -> String {
    DEFAULT_BASE_URL.to_owned()
}
