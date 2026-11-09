use super::{APP_PROCESS, Request, Response, wire};
use crate::{error::DeviceRkpError, process, protocol::BUFFER_SIZE};
use anyhow::{Context, Result, ensure};
use duck_core::AppPaths;
use serde::Serialize;
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command, time::Duration};

#[cfg(all(target_os = "android", target_arch = "aarch64"))]
const BRIDGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rkp-v1.jar"));
#[cfg(not(all(target_os = "android", target_arch = "aarch64")))]
const BRIDGE: &[u8] = &[];

pub(crate) fn sign(paths: &AppPaths, apk: &Path, request: &Request) -> Result<Response> {
    if BRIDGE.is_empty() {
        return Err(DeviceRkpError::UnsupportedDevice("V1 requires Android arm64".into()).into());
    }
    run(paths, apk, request).map_err(|error| {
        if error.chain().any(|cause| cause.is::<DeviceRkpError>()) {
            error
        } else {
            DeviceRkpError::Transport(format!("V1 bridge failed: {error:#}")).into()
        }
    })
}

#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct AidlCapabilities {
    default: AidlInstance,
    strongbox: AidlInstance,
}

#[derive(Debug, Clone, Default, Serialize)]
struct AidlInstance {
    hardware_version: Option<u32>,
    legacy_csr: Option<bool>,
    csr_v2: Option<bool>,
}

impl AidlInstance {
    fn reported(version: i32) -> Self {
        let Ok(version) = u32::try_from(version) else {
            return Self::default();
        };
        if version == 0 {
            return Self::default();
        }
        Self {
            hardware_version: Some(version),
            legacy_csr: Some(version < 3),
            csr_v2: (version >= 3).then_some(true),
        }
    }
}

pub(crate) fn probe(paths: &AppPaths, apk: Option<&Path>) -> AidlCapabilities {
    let Some(apk) = apk.filter(|_| !BRIDGE.is_empty()) else {
        return AidlCapabilities::default();
    };
    run_exchange(paths, apk, None, Duration::from_secs(2), 8)
        .and_then(|reply| decode_probe(&reply))
        .unwrap_or_default()
}

fn decode_probe(reply: &[u8]) -> Result<AidlCapabilities> {
    ensure!(reply.len() == 8, "invalid AIDL hardware-info reply");
    Ok(AidlCapabilities {
        default: AidlInstance::reported(i32::from_be_bytes(reply[..4].try_into()?)),
        strongbox: AidlInstance::reported(i32::from_be_bytes(reply[4..].try_into()?)),
    })
}

fn run_exchange(
    paths: &AppPaths,
    apk: &Path,
    input: Option<&[u8]>,
    timeout: Duration,
    max_reply: usize,
) -> Result<Vec<u8>> {
    fs::create_dir_all(&paths.tmp_dir).context("create V1 temporary directory")?;
    let exchange = tempfile::Builder::new()
        .prefix("rkp-v1-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(&paths.tmp_dir)?;
    let jar = exchange.path().join("bridge.jar");
    fs::write(&jar, BRIDGE)?;
    // ART on newer releases requires dynamically loaded code to be read-only.
    fs::set_permissions(&jar, fs::Permissions::from_mode(0o400))?;
    let mut command = Command::new(APP_PROCESS);
    command
        .env("CLASSPATH", format!("{}:{}", jar.display(), apk.display()))
        .args(["/system/bin", "duck.rkp.RkpV1Bridge"])
        .arg(exchange.path());
    if let Some(input) = input {
        fs::write(exchange.path().join("request.bin"), input)?;
    } else {
        command.arg("probe");
    }
    let status = process::run(&mut command, timeout)?;
    if !status.success() {
        return Err(DeviceRkpError::Transport(format!("V1 bridge exited with {status}")).into());
    }
    process::read_exchange_file(&exchange.path().join("reply.bin"), max_reply)
}

fn run(paths: &AppPaths, apk: &Path, request: &Request) -> Result<Response> {
    let input = wire::encode_request(request)?;
    let bytes = run_exchange(
        paths,
        apk,
        Some(&input),
        Duration::from_secs(30),
        BUFFER_SIZE * 3 + 16,
    )?;
    wire::decode_response(&bytes).map_err(|error| {
        if error.chain().any(|cause| cause.is::<DeviceRkpError>()) {
            error
        } else {
            DeviceRkpError::InvalidResponse(format!("V1 bridge: {error:#}")).into()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_probe_keeps_instances_independent_and_unknown_versions_unknown() {
        let both = decode_probe(&[0, 0, 0, 2, 0, 0, 0, 3]).unwrap();
        assert_eq!(both.default.legacy_csr, Some(true));
        assert_eq!(both.default.csr_v2, None);
        assert_eq!(both.strongbox.legacy_csr, Some(false));
        assert_eq!(both.strongbox.csr_v2, Some(true));
        let missing = decode_probe(&[0, 0, 0, 0, 255, 255, 255, 255]).unwrap();
        assert_eq!(missing.default.hardware_version, None);
        assert_eq!(missing.strongbox.hardware_version, None);
        assert!(decode_probe(&[0; 7]).is_err());
        assert!(decode_probe(&[0; 9]).is_err());
    }
}
