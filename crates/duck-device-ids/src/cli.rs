use std::{
    io::{self, Read},
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use duck_core::{
    BoxFuture, ClapFeature, CommandResult, Context as RunContext, FeatureInfo, IntoCommandResult,
    feature::ready,
};

use crate::{DeviceIdsProfile, defaults, error::code_of, ohmykeymint, provision};

pub static FEATURE: ClapFeature<Command> = ClapFeature::new(
    FeatureInfo {
        id: "device-ids",
        summary: "Attestation device ID provisioning (Qualcomm, TrustKernel, OhMyKeymint)",
        contract: 3,
    },
    dispatch,
);

fn dispatch<'a>(command: Command, ctx: &'a RunContext) -> BoxFuture<'a, CommandResult> {
    ready(run(command, ctx))
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Print the identifiers detected from system properties.
    Defaults,
    /// Provision device IDs into the Keymaster trusted app (profile JSON on stdin).
    Provision(ProvisionArgs),
    /// Write the matching identity into an existing OhMyKeymint config (JSON on stdin).
    OhMyKeymint(OhMyKeymintArgs),
    /// Private boundary for vendor code; requests and replies stay in the exchange directory.
    #[command(hide = true)]
    KphCall {
        #[arg(long)]
        exchange: PathBuf,
    },
}

#[derive(Debug, Args, Clone)]
pub struct ProvisionArgs {
    #[arg(long = "stdin-json")]
    pub stdin_json: bool,
}

#[derive(Debug, Args, Clone)]
pub struct OhMyKeymintArgs {
    #[arg(long = "stdin-json")]
    pub stdin_json: bool,
    /// Also add this package to injector.toml's scoop array.
    #[arg(long)]
    pub package: Option<String>,
}

pub fn run(command: Command, ctx: &RunContext) -> CommandResult {
    match command {
        Command::KphCall { exchange } => crate::trustkernel_worker::execute(&exchange)
            .into_command("device-ids.kph-call", code_of),
        Command::Defaults => {
            anyhow::Ok(defaults::detect(&duck_platform::props::all(), &ctx.sysroot))
                .into_command("device-ids.defaults", code_of)
        }
        Command::Provision(args) => {
            provision_from_stdin(ctx, &args).into_command("device-ids.provision", code_of)
        }
        Command::OhMyKeymint(args) => {
            ohmykeymint_from_stdin(ctx, &args).into_command("device-ids.ohmykeymint", code_of)
        }
    }
}

fn ohmykeymint_from_stdin(
    ctx: &RunContext,
    args: &OhMyKeymintArgs,
) -> Result<ohmykeymint::OhMyKeymintResult, duck_core::Failure> {
    let profile = profile_from_stdin(args)?;
    Ok(ohmykeymint::write(
        &ctx.sysroot,
        &profile,
        args.package.as_deref(),
    )?)
}

fn profile_from_stdin(
    args: &impl StdinProfileArgs,
) -> Result<DeviceIdsProfile, duck_core::Failure> {
    if !args.stdin_json() {
        return Err(anyhow::anyhow!("profile input requires `--stdin-json`").into());
    }
    let mut input = String::new();
    io::stdin()
        .read_to_string(&mut input)
        .context("read device ID profile JSON from stdin")?;
    Ok(serde_json::from_str::<DeviceIdsProfile>(&input).context("parse device ID profile JSON")?)
}

trait StdinProfileArgs {
    fn stdin_json(&self) -> bool;
}

impl StdinProfileArgs for ProvisionArgs {
    fn stdin_json(&self) -> bool {
        self.stdin_json
    }
}

impl StdinProfileArgs for OhMyKeymintArgs {
    fn stdin_json(&self) -> bool {
        self.stdin_json
    }
}

fn provision_from_stdin(
    ctx: &RunContext,
    args: &ProvisionArgs,
) -> Result<crate::DeviceIdsProvisionResult, duck_core::Failure> {
    if !args.stdin_json {
        return Err(anyhow::anyhow!("device-ids provision requires `--stdin-json`").into());
    }

    let mut input = String::new();
    io::stdin()
        .read_to_string(&mut input)
        .context("read device ID profile JSON from stdin")?;
    let profile =
        serde_json::from_str::<DeviceIdsProfile>(&input).context("parse device ID profile JSON")?;

    provision(ctx, profile)
}
