//! FreeKeybox CLI subcommands wired under `duckd tricky-store keybox freekeybox ...`.

use anyhow::Result;
use clap::{Args, Subcommand};
use duck_core::{CommandResult, Context, IntoCommandResult};
use serde::{Deserialize, Serialize};

use crate::{
    cli::{StdinArgs, read_stdin_json},
    error::code_of,
    keybox::{self, KeyboxInstallData},
    service::active_adapter,
};

#[derive(Debug, Subcommand)]
pub enum FreeKeyboxCommand {
    /// Show configured endpoint, sign-in mode and live account/access/quota status.
    Status(StatusArgs),
    /// Save the BudapestKeybox server URL (`{ "base_url": "..." }` on stdin).
    Config(StdinArgs),
    /// Save a personal API key (`{ "api_key": "fk_key_..." }` on stdin).
    ApiKey(StdinArgs),
    /// Start OAuth 2.1 RFC 8628 device authorization.
    DeviceStart,
    /// Poll the active device authorization once.
    DevicePoll,
    /// Cancel a pending device authorization.
    DeviceCancel,
    /// Revoke stored OAuth tokens (best-effort) and clear local credentials.
    Logout,
    /// Pass an optional registration activation gate.
    SkipRegistration,
    /// Pre-bind an entitled account to a Profile before downloading.
    AssignProfile,
    /// Redeem a card key (`{ "code": "..." }` on stdin).
    Redeem(StdinArgs),
    /// Claim an Afdian order number (`{ "order_number": "..." }` on stdin).
    ClaimOrder(StdinArgs),
    /// Download the account's Keybox and install it to the active keystore backend.
    Fetch,
    /// Reserve one fresh Keybox and hold one quota use awaiting explicit confirmation.
    Reserve,
    /// Confirm a pending Keybox reservation (`{ "reservation_id": "..." }` on stdin), spend one use and install it.
    Confirm(StdinArgs),
    /// Release a pending Keybox reservation (`{ "reservation_id": "..." }` on stdin) and refund its held use.
    Release(StdinArgs),
}

#[derive(Debug, Args, Clone)]
pub struct StatusArgs {
    #[arg(long)]
    pub offline: bool,
}

#[derive(Debug, Deserialize)]
struct ConfigRequest {
    base_url: String,
}

#[derive(Debug, Deserialize)]
struct ApiKeyRequest {
    api_key: String,
}

#[derive(Debug, Deserialize)]
struct RedeemRequest {
    code: String,
}

#[derive(Debug, Deserialize)]
struct ClaimOrderRequest {
    order_number: String,
}

#[derive(Debug, Deserialize)]
struct ReservationRequest {
    reservation_id: String,
}

#[derive(Debug, Serialize)]
pub struct FreeKeyboxInstallData {
    #[serde(flatten)]
    pub install: KeyboxInstallData,
    pub cached: bool,
    pub quota_remaining: Option<u32>,
}

pub async fn run(command: FreeKeyboxCommand, ctx: &Context) -> CommandResult {
    match command {
        FreeKeyboxCommand::Status(args) => duck_freekeybox::status(&ctx.paths, args.offline)
            .await
            .into_command("tricky-store.keybox.freekeybox.status", code_of),
        FreeKeyboxCommand::Config(args) => {
            match read_stdin_json::<ConfigRequest>(args.stdin_json) {
                Ok(req) => duck_freekeybox::set_base_url(&ctx.paths, &req.base_url)
                    .await
                    .into_command("tricky-store.keybox.freekeybox.config", code_of),
                Err(error) => Err::<serde_json::Value, _>(error)
                    .into_command("tricky-store.keybox.freekeybox.config", code_of),
            }
        }
        FreeKeyboxCommand::ApiKey(args) => {
            match read_stdin_json::<ApiKeyRequest>(args.stdin_json) {
                Ok(req) => duck_freekeybox::set_api_key(&ctx.paths, &req.api_key)
                    .await
                    .into_command("tricky-store.keybox.freekeybox.api-key", code_of),
                Err(error) => Err::<serde_json::Value, _>(error)
                    .into_command("tricky-store.keybox.freekeybox.api-key", code_of),
            }
        }
        FreeKeyboxCommand::DeviceStart => duck_freekeybox::device_start(&ctx.paths)
            .await
            .into_command("tricky-store.keybox.freekeybox.device-start", code_of),
        FreeKeyboxCommand::DevicePoll => duck_freekeybox::device_poll(&ctx.paths)
            .await
            .into_command("tricky-store.keybox.freekeybox.device-poll", code_of),
        FreeKeyboxCommand::DeviceCancel => duck_freekeybox::device_cancel(&ctx.paths)
            .await
            .map(|()| serde_json::json!({ "cancelled": true }))
            .into_command("tricky-store.keybox.freekeybox.device-cancel", code_of),
        FreeKeyboxCommand::Logout => duck_freekeybox::logout(&ctx.paths)
            .await
            .into_command("tricky-store.keybox.freekeybox.logout", code_of),
        FreeKeyboxCommand::SkipRegistration => duck_freekeybox::skip_registration(&ctx.paths)
            .await
            .into_command("tricky-store.keybox.freekeybox.skip-registration", code_of),
        FreeKeyboxCommand::AssignProfile => duck_freekeybox::assign_profile(&ctx.paths)
            .await
            .into_command("tricky-store.keybox.freekeybox.assign-profile", code_of),
        FreeKeyboxCommand::Redeem(args) => {
            match read_stdin_json::<RedeemRequest>(args.stdin_json) {
                Ok(req) => duck_freekeybox::redeem_card(&ctx.paths, &req.code)
                    .await
                    .into_command("tricky-store.keybox.freekeybox.redeem", code_of),
                Err(error) => Err::<serde_json::Value, _>(error)
                    .into_command("tricky-store.keybox.freekeybox.redeem", code_of),
            }
        }
        FreeKeyboxCommand::ClaimOrder(args) => {
            match read_stdin_json::<ClaimOrderRequest>(args.stdin_json) {
                Ok(req) => duck_freekeybox::claim_order(&ctx.paths, &req.order_number)
                    .await
                    .into_command("tricky-store.keybox.freekeybox.claim-order", code_of),
                Err(error) => Err::<serde_json::Value, _>(error)
                    .into_command("tricky-store.keybox.freekeybox.claim-order", code_of),
            }
        }
        FreeKeyboxCommand::Fetch => fetch_and_install(ctx)
            .await
            .into_command("tricky-store.keybox.freekeybox.fetch", code_of),
        FreeKeyboxCommand::Reserve => reserve_for_install(ctx)
            .await
            .into_command("tricky-store.keybox.freekeybox.reserve", code_of),
        FreeKeyboxCommand::Confirm(args) => {
            match read_stdin_json::<ReservationRequest>(args.stdin_json) {
                Ok(req) => confirm_and_install(ctx, &req.reservation_id)
                    .await
                    .into_command("tricky-store.keybox.freekeybox.confirm", code_of),
                Err(error) => Err::<serde_json::Value, _>(error)
                    .into_command("tricky-store.keybox.freekeybox.confirm", code_of),
            }
        }
        FreeKeyboxCommand::Release(args) => {
            match read_stdin_json::<ReservationRequest>(args.stdin_json) {
                Ok(req) => duck_freekeybox::release_keybox(&ctx.paths, &req.reservation_id)
                    .await
                    .into_command("tricky-store.keybox.freekeybox.release", code_of),
                Err(error) => Err::<serde_json::Value, _>(error)
                    .into_command("tricky-store.keybox.freekeybox.release", code_of),
            }
        }
    }
}

async fn fetch_and_install(ctx: &Context) -> Result<FreeKeyboxInstallData> {
    // Ensure a keystore module exists before calling the server so we never spend a quota use
    // when installation cannot proceed locally.
    let _ = active_adapter(&ctx.sysroot)?;
    let downloaded = duck_freekeybox::download_keybox(&ctx.paths).await?;
    let install = keybox::install(ctx, &downloaded.xml, "freekeybox")?;
    Ok(FreeKeyboxInstallData {
        install,
        cached: downloaded.cached,
        quota_remaining: downloaded.quota_remaining,
    })
}

async fn reserve_for_install(ctx: &Context) -> Result<duck_freekeybox::KeyboxReservation> {
    // Ensure a keystore module exists before holding a Keybox or quota use on the server.
    let _ = active_adapter(&ctx.sysroot)?;
    duck_freekeybox::reserve_keybox(&ctx.paths).await
}

async fn confirm_and_install(ctx: &Context, reservation_id: &str) -> Result<FreeKeyboxInstallData> {
    let _ = active_adapter(&ctx.sysroot)?;
    let downloaded = duck_freekeybox::confirm_keybox(&ctx.paths, reservation_id).await?;
    let install = keybox::install(ctx, &downloaded.xml, "freekeybox")?;
    Ok(FreeKeyboxInstallData {
        install,
        cached: downloaded.cached,
        quota_remaining: downloaded.quota_remaining,
    })
}

#[cfg(test)]
mod tests {
    use duck_core::{AppPaths, Context, Sysroot};

    use super::{confirm_and_install, fetch_and_install, reserve_for_install};
    use crate::error::code_of;

    #[tokio::test]
    async fn fetch_checks_backend_before_calling_server() {
        let root =
            std::env::temp_dir().join(format!("duck-ts-fkb-nobackend-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let ctx = Context {
            paths: AppPaths::for_root(&root, &root),
            sysroot: Sysroot::new(root.join("sys")),
        };
        // Even with an API key set against an unreachable server, no_backend fails first.
        duck_freekeybox::set_base_url(&ctx.paths, "http://127.0.0.1:1")
            .await
            .unwrap();
        duck_freekeybox::set_api_key(&ctx.paths, "fk_key_never_spent_12345")
            .await
            .unwrap();
        let err = fetch_and_install(&ctx).await.unwrap_err();
        assert_eq!(code_of(&err), "no_backend");
        let reserve_err = reserve_for_install(&ctx).await.unwrap_err();
        assert_eq!(code_of(&reserve_err), "no_backend");
        let confirm_err = confirm_and_install(&ctx, "res-1").await.unwrap_err();
        assert_eq!(code_of(&confirm_err), "no_backend");
    }
}
