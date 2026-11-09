use std::path::PathBuf;

use clap::Subcommand;
use duck_core::{BoxFuture, ClapFeature, CommandResult, Context, FeatureInfo, IntoCommandResult};

use crate::{error::code_of, issuance::Protocol, service, status, worker};

pub static FEATURE: ClapFeature<Command> = ClapFeature::new(
    FeatureInfo {
        id: "rkp-device",
        summary: "Device-backed RKP issuance on compatible Qualcomm or MediaTek firmware",
        contract: 7,
    },
    dispatch,
);

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Check prerequisites and read registered AIDL HAL metadata without generating a CSR.
    Status,
    /// Issue one RKP ECDSA keybox using this device's KeyMint TA (compatible firmware only).
    Provision {
        /// Auto tries V2, AIDL V1, then native V1 until one completes successfully.
        #[arg(long, value_enum, default_value = "auto")]
        protocol: Protocol,
        /// Acknowledge that only some devices work and that only RKP certificates are issued.
        #[arg(long)]
        acknowledge_limitations: bool,
        /// Build fingerprint used for this issuance instead of the device's own.
        #[arg(long)]
        fingerprint: Option<String>,
        /// Include the effective build fingerprint in the signing CSR.
        #[arg(long, action = clap::ArgAction::Set, default_value = "false")]
        include_fingerprint: bool,
        /// RKP server base URL (for example a local proxy during development).
        #[arg(long)]
        server_url: Option<String>,
        /// Also write `keybox.xml` here. The run directory keeps the private key and the CSR.
        #[arg(long)]
        output: Option<String>,
    },
    /// Private subprocess boundary for vendor code, with its output isolated from JSON stdout.
    #[command(hide = true)]
    TaCsr {
        #[arg(long)]
        exchange: PathBuf,
    },
}

fn dispatch<'a>(command: Command, ctx: &'a Context) -> BoxFuture<'a, CommandResult> {
    Box::pin(async move {
        match command {
            Command::Status => {
                let mut status = status::detect(ctx);
                if status.android_arm64 && ctx.sysroot.root() == std::path::Path::new("/") {
                    let apk = status
                        .aidl_apk
                        .as_deref()
                        .filter(|_| status.root && status.v1_available)
                        .map(std::path::Path::new);
                    status.aidl_capabilities = Some(crate::v1::probe(&ctx.paths, apk));
                }
                Ok::<_, anyhow::Error>(status).into_command("rkp-device.status", code_of)
            }
            Command::Provision {
                protocol,
                acknowledge_limitations,
                fingerprint,
                include_fingerprint,
                server_url,
                output,
            } => {
                let options = service::Options {
                    protocol,
                    fingerprint,
                    include_fingerprint,
                    output: output.map(|path| ctx.paths.resolve_in_root(&path)),
                };
                let server = service::Google::new(server_url);
                match server {
                    Ok(server) => service::provision(
                        ctx,
                        acknowledge_limitations,
                        options,
                        &service::RandomKeys,
                        &service::Device {
                            paths: &ctx.paths,
                            sysroot: &ctx.sysroot,
                        },
                        &server,
                        &service::DeviceEnvironment,
                    )
                    .await
                    .into_command("rkp-device.provision", code_of),
                    Err(error) => {
                        let failed: anyhow::Result<service::ProvisionData> = Err(error);
                        failed.into_command("rkp-device.provision", code_of)
                    }
                }
            }
            Command::TaCsr { exchange } => {
                worker::execute(&exchange).into_command("rkp-device.ta-csr", code_of)
            }
        }
    })
}
