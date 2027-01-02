//! `duckd`: every feature crate registered in [`FEATURES`] becomes `duckd <id> ...`, and every
//! API invocation prints exactly one JSON envelope on stdout. Foreground terminals and
//! internal namespace/import workers run before the asynchronous runtime starts.

mod builtin;
#[cfg(feature = "play-integrity")]
mod integrity_transaction;
#[cfg(feature = "rkp-renewal")]
mod rkp_renewal;

use clap::{Arg, ArgAction, error::ErrorKind};
use duck_core::{
    Context, Feature, Sysroot,
    command::{CommandFailure, CommandResult},
    envelope,
};

static FEATURES: &[&dyn Feature] = &[
    #[cfg(feature = "play-integrity")]
    &integrity_transaction::FEATURE,
    #[cfg(feature = "rkp")]
    &duck_rkp::FEATURE,
    #[cfg(feature = "rkp-device")]
    &duck_rkp_device::FEATURE,
    #[cfg(feature = "rkp-renewal")]
    &rkp_renewal::FEATURE,
    #[cfg(feature = "tee-attestation")]
    &duck_tee_attestation::FEATURE,
    #[cfg(feature = "device-ids")]
    &duck_device_ids::FEATURE,
    #[cfg(feature = "tricky-store")]
    &duck_tricky_store::FEATURE,
    #[cfg(feature = "play-integrity")]
    &duck_play_integrity::FEATURE,
    #[cfg(feature = "device-faker")]
    &duck_device_faker::FEATURE,
    #[cfg(feature = "system")]
    &duck_system::FEATURE,
    #[cfg(feature = "kernel-modules")]
    &duck_kernel_modules::FEATURE,
    #[cfg(feature = "zram")]
    &duck_zram::FEATURE,
    #[cfg(feature = "linux-env")]
    &duck_linux_env::FEATURE,
    #[cfg(feature = "misc")]
    &duck_misc::FEATURE,
];

fn cli() -> clap::Command {
    let description = if cfg!(feature = "lite") && FEATURES.len() == 4 {
        "Duck ToolBox Lite backend. API subcommands print one JSON envelope."
    } else {
        "Duck ToolBox backend. API subcommands print one JSON envelope; linux-env shell opens an interactive terminal."
    };
    clap::Command::new("duckd")
        .version(env!("CARGO_PKG_VERSION"))
        .about(description)
        .arg(
            Arg::new("json")
                .long("json")
                .global(true)
                .action(ArgAction::SetTrue)
                .help("Accepted for compatibility; API output is JSON"),
        )
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommands(builtin::subcommands())
        .subcommands(FEATURES.iter().map(|feature| feature.command()))
}

fn main() {
    let matches = match cli().try_get_matches() {
        Ok(matches) => matches,
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) =>
        {
            error.exit()
        }
        Err(error) => {
            let failure = CommandFailure::new(
                "bootstrap",
                "usage_error",
                &anyhow::anyhow!(error.render().to_string()),
                None,
            );
            envelope::emit(&envelope::failure(&failure));
            std::process::exit(2);
        }
    };

    let paths = match duck_core::AppPaths::discover() {
        Ok(paths) => paths,
        Err(error) => {
            let failure = CommandFailure::new("bootstrap", "bootstrap_error", &error, None);
            envelope::emit(&envelope::failure(&failure));
            std::process::exit(1);
        }
    };
    let ctx = Context {
        paths,
        sysroot: Sysroot::from_env(),
    };

    if let Some((id, sub)) = matches.subcommand()
        && let Some(feature) = FEATURES.iter().find(|f| f.info().id == id)
        && let Some(code) = feature.foreground(sub, &ctx)
    {
        std::process::exit(code);
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("create async runtime");
    let result = runtime.block_on(async {
        match matches.subcommand() {
            Some((builtin::MANIFEST, _)) => builtin::manifest(FEATURES),
            Some((builtin::DESCRIBE, _)) => builtin::describe(FEATURES, &ctx),
            Some((id, sub)) => match FEATURES.iter().find(|feature| feature.info().id == id) {
                Some(feature) => feature.run(sub, &ctx).await,
                None => unreachable!("clap only accepts registered subcommands"),
            },
            None => unreachable!("a subcommand is required"),
        }
    });
    emit(&ctx, result);
}

fn emit(ctx: &Context, result: CommandResult) {
    let (value, failed) = match result {
        Ok(output) => (envelope::success(&output), false),
        Err(failure) => (envelope::failure(&failure), true),
    };

    // History reads and background polling must not spam or mutate operation history,
    // and periodic renewal checks that changed nothing would otherwise fill the log.
    let quiet = matches!(
        value["command"].as_str(),
        Some(
            "system.log"
                | "kernel-modules.worker"
                | "zram.worker"
                | "linux-env.status"
                | "tricky-store.keybox.freekeybox.device-poll"
        )
    ) || quiet_renewal_check(&value);
    if !quiet {
        duck_core::log::append(&ctx.paths, &value);
    }
    envelope::emit(&value);

    if failed {
        std::process::exit(1);
    }
}

#[cfg(feature = "rkp-renewal")]
fn quiet_renewal_check(envelope: &serde_json::Value) -> bool {
    envelope["ok"] == true
        && envelope["command"] == "rkp-renewal.tick"
        && rkp_renewal::quiet(&envelope["data"])
}

#[cfg(not(feature = "rkp-renewal"))]
fn quiet_renewal_check(_envelope: &serde_json::Value) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::{FEATURES, builtin, cli};

    #[test]
    fn cli_is_consistent() {
        cli().debug_assert();
    }

    #[test]
    fn feature_ids_are_unique_and_do_not_shadow_builtins() {
        let mut ids: Vec<_> = FEATURES.iter().map(|feature| feature.info().id).collect();
        ids.extend([builtin::MANIFEST, builtin::DESCRIBE]);
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), before);
    }
}
