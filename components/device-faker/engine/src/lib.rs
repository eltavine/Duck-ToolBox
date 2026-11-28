mod activation;
mod bounded;
mod companion;
mod config;
mod cow_props;
mod density;
#[cfg(target_os = "android")]
mod fg_observer;
#[cfg(target_os = "android")]
mod file_logger;
mod focus;
#[path = "toolbox.rs"]
mod gate;
mod global_marker;
mod hooks;
mod jni_policy;
mod log_buffer;
#[cfg(target_os = "android")]
mod private_properties;
mod process_identity;
mod prop_backend;

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use base64::Engine as _;

use activation::Activation;
use companion::{SessionTarget, handle_companion_request, spoof_system_props_via_companion};
use config::Config;
use hooks::hook_build_fields;
use jni::EnvUnowned;
use log::{LevelFilter, error, info, warn};
use zygisk_api::{
    ZygiskModule,
    api::{V4, ZygiskApi, v4::ZygiskOption},
    raw::ZygiskRaw,
};

#[derive(Default)]
struct MyModule;

/// Identity payload resolved in `pre_app_specialize` and consumed after ART is
/// ready. Each application process resolves exactly one target.
static IDENTITY: Mutex<Option<(String, Vec<u8>)>> = Mutex::new(None);

#[cfg(target_os = "android")]
unsafe extern "C" {
    fn duck_identity_install(
        env: *mut jni::sys::JNIEnv,
        plan: *const std::ffi::c_char,
        plan_len: usize,
        dex: *const u8,
        dex_len: usize,
    ) -> std::ffi::c_int;
}

impl ZygiskModule for MyModule {
    type Api = V4;

    fn on_load(&self, _api: ZygiskApi<V4>, _env: EnvUnowned) {
        #[cfg(target_os = "android")]
        file_logger::init_buffer_only();
    }

    fn pre_app_specialize(
        &self,
        mut api: ZygiskApi<V4>,
        mut env: EnvUnowned,
        args: &mut <V4 as ZygiskRaw>::AppSpecializeArgs,
    ) {
        let pending = env
            .with_env(|env| Ok::<_, jni::errors::Error>(env.exception_check()))
            .resolve::<crate::jni_policy::ClearAndDefault>();
        if pending {
            api.set_option(ZygiskOption::DlCloseModuleLibrary);
            return;
        }
        if let Err(err) = self.handle_app_specialize(&mut api, &mut env, args) {
            error!("pre_app_specialize failed: {err:?}");
        }

        // Include callback failures in the final flush before the child unloads the module.
        // A flush failure must not generate another buffered message without a consumer.
        let _ = flush_log_buffer_to_companion(&mut api);
    }

    fn post_app_specialize(
        &self,
        mut api: ZygiskApi<V4>,
        mut env: EnvUnowned,
        _args: &<V4 as ZygiskRaw>::AppSpecializeArgs,
    ) {
        #[cfg(target_os = "android")]
        {
            let payload = IDENTITY.lock().ok().and_then(|mut slot| slot.take());
            let resident = payload
                .as_ref()
                .is_some_and(|(plan, dex)| MyModule::install_identity(&mut env, plan, dex));
            // Installing hooks leaves LSPlant/ShadowHook patches in ART, so the
            // shared object must stay mapped for the process lifetime.
            if !resident {
                api.set_option(ZygiskOption::DlCloseModuleLibrary);
            }
        }
        #[cfg(not(target_os = "android"))]
        api.set_option(ZygiskOption::DlCloseModuleLibrary);
    }

    fn pre_server_specialize(
        &self,
        mut api: ZygiskApi<V4>,
        _env: EnvUnowned,
        _args: &mut <V4 as ZygiskRaw>::ServerSpecializeArgs,
    ) {
        api.set_option(ZygiskOption::DlCloseModuleLibrary);
    }
}

impl MyModule {
    fn handle_app_specialize(
        &self,
        api: &mut ZygiskApi<V4>,
        env: &mut EnvUnowned,
        args: &mut <V4 as ZygiskRaw>::AppSpecializeArgs,
    ) -> anyhow::Result<()> {
        // A process resolves one target. Clear any residue before any decision
        // so an early return cannot leave a previously resolved identity active.
        if let Ok(mut slot) = IDENTITY.lock() {
            *slot = None;
        }
        let package_name = Self::extract_package_name(env, args)?;
        let user_id = Self::extract_android_user_id(args);
        let package_with_user = format!("{package_name}@{user_id}");
        // companion 侧现在自己管理会话状态和恢复逻辑；
        // Zygisk 模块侧不再需要跨应用恢复（ACTIVE_RESET_SESSION 已移除）。

        let Activation {
            generation,
            profile: mut merged,
            debug,
            warnings,
            identity,
        } = match load_profile(api, &package_with_user) {
            Ok(Some(snapshot)) => snapshot,
            Ok(None) => {
                api.set_option(ZygiskOption::DlCloseModuleLibrary);
                return Ok(());
            }
            Err(err) => {
                error!("Failed to load config: {err:#}");
                api.set_option(ZygiskOption::DlCloseModuleLibrary);
                return Ok(());
            }
        };
        let target = SessionTarget {
            package: &package_with_user,
            generation: &generation,
        };

        configure_log_level(debug);
        for warning in warnings {
            warn!("{warning}");
        }

        let mut identity_payload = None;
        let mut identity_serial = None;
        if let Some(payload) = &identity {
            match base64::engine::general_purpose::STANDARD.decode(&payload.dex) {
                Ok(dex) if !dex.is_empty() => {
                    identity_serial = Some(payload.serial.clone());
                    identity_payload = Some((payload.plan.clone(), dex));
                }
                _ => warn!("Random device IDs were skipped: the module DEX payload is invalid"),
            }
        }

        // Configuration and package resolution must not revive an older enable generation.
        if companion::send_companion_command(
            api,
            &companion::CompanionRequest::CheckGeneration(generation.clone()),
        )?
        .status
            != 0
        {
            api.set_option(ZygiskOption::DlCloseModuleLibrary);
            return Ok(());
        }

        if merged.force_denylist_unmount {
            api.set_option(ZygiskOption::ForceDenylistUnmount);
            if debug {
                info!("Force denylist unmount enabled for {package_name}");
            }
        }

        // ── 统一执行流（按需调度）──────────────────────────────────────────
        // JNI and property adapters consume the same final plan, including explicit overrides.
        let (mut prop_map, explicit_props) =
            Config::build_merged_property_map_with_explicit(&merged);
        if let Some(serial) = &identity_serial {
            // Build.SERIAL, `getprop ro.serialno`, `ro.boot.serialno` and
            // Build.getSerial() must agree. The derived serial wins over an
            // explicit profile property so the surfaces cannot disagree.
            // `ro.boot.serialno` and OEM RIL aliases are gated by
            // `is_patch_only_key` so absent keys never become ghost properties.
            for key in [
                "ro.serialno",
                "ro.boot.serialno",
                "ro.ril.oem.sno",
                "ril.serialnumber",
            ] {
                prop_map.insert(key.to_owned(), serial.clone());
            }
        }
        hook_build_fields(env, &prop_map)?;
        if debug {
            info!("Build fields faked successfully");
        }

        // ①-bis 清除 /proc/self/maps 中匹配模式的属性映射（anti-detection）
        if !merged.hide_maps.is_empty() {
            warn!("hide_maps ignored: bionic retains property-area pointers");
            merged.hide_maps.clear();
        }

        // Prepare process-local properties before any foreground-only global session.
        if debug {
            info!(
                "Property map: {} entries ({} explicit custom_props)",
                prop_map.len(),
                explicit_props.len()
            );
        }

        if merged.companion_resetprop {
            // 全属性走 companion resetprop（getprop 和进程内读取一致）。
            //
            // 同时在进程内做一遍 COW（hybrid）：
            //   1. 消除 D1 冷启动窗口 —— 全局 properties 要等 `FG == 包名` 事件才 apply，
            //      在这之前 app 早期读取会看到真值；进程内 patch 发生在
            //      `pre_app_specialize`，早于任何 app 代码。
            //   2. 修复「app 域不可读的属性区」（如 HyperOS 的 vendor_default_prop）：
            //      companion 写得进文件但 app 读不到，只有进程内私有副本可见。
            //   3. COW 克隆会把被克隆节点的 `context_` 改写成 app 可读 context
            //      （见 `PropBackend::repoint_area_and_relabel`），否则 bionic 在
            //      specialize 后的 SELinux 复查会 munmap 掉克隆（真机实测）。
            // 全局与进程内写的是同一批值，getprop 与进程内读取仍然一致。
            if let Err(error) = cow_props::apply_cow_spoof(&prop_map, &explicit_props) {
                error!("Hybrid COW spoof failed: {error:#}");
            }

            let mut delete_props = Config::build_delete_props_list(&merged);
            if identity_serial.is_some() {
                delete_props.retain(|key| {
                    !matches!(
                        key.as_str(),
                        "ro.serialno" | "ro.boot.serialno" | "ro.ril.oem.sno" | "ril.serialnumber"
                    )
                });
            }
            if !prop_map.is_empty() || !delete_props.is_empty() || merged.dpi.is_some() {
                if let Err(e) = spoof_system_props_via_companion(
                    api,
                    &prop_map,
                    &explicit_props,
                    &delete_props,
                    target,
                    merged.dpi,
                    debug,
                ) {
                    error!("Companion resetprop (full) failed: {e:?}");
                } else if debug {
                    info!(
                        "Companion resetprop (full): {} set + {} delete for {package_name}",
                        prop_map.len(),
                        delete_props.len()
                    );
                }
            }
        } else {
            // 严格 COW：COW 无法处理的属性不再降级为全局 resetprop——
            // 自动 fallback 会修改全局属性（getprop/其他 app 可见），破坏
            // COW 模式的 per-process 隔离承诺。需要全局生效（getprop 子进程
            // 可见、__DELETE__ 删除属性）时显式开启 companion_resetprop。
            let unfound_props = match cow_props::apply_cow_spoof(&prop_map, &explicit_props) {
                Ok(unfound) => unfound,
                Err(e) => {
                    error!("COW spoof failed: {e:?}");
                    Vec::new()
                }
            };

            for (key, value) in &unfound_props {
                warn!(
                    "Strict COW cannot apply '{key}' ({} bytes) for {package_name}; \
                     enable companion_resetprop for global fallback",
                    value.len()
                );
            }

            let mut delete_props = Config::build_delete_props_list(&merged);
            if identity_serial.is_some() {
                delete_props.retain(|key| {
                    !matches!(
                        key.as_str(),
                        "ro.serialno" | "ro.boot.serialno" | "ro.ril.oem.sno" | "ril.serialnumber"
                    )
                });
            }
            for key in &delete_props {
                warn!(
                    "Strict COW cannot delete '{key}' for {package_name}; \
                     enable companion_resetprop to use __DELETE__"
                );
            }

            // dpi 与属性伪装无关（companion 经 wm density 修改全局 settings），
            // 配置了仍走 companion。
            if merged.dpi.is_some() {
                let empty: HashMap<String, String> = HashMap::new();
                let no_explicit: HashSet<String> = HashSet::new();
                if let Err(e) = spoof_system_props_via_companion(
                    api,
                    &empty,
                    &no_explicit,
                    &[],
                    target,
                    merged.dpi,
                    debug,
                ) {
                    error!("Companion dpi failed: {e:?}");
                } else if debug {
                    info!("Companion dpi applied for {package_name}");
                }
            }
        }

        // ②-bis 不可读 context 的进程内合成（S4）
        //   有些属性区对 app 域不可读（如 HyperOS 的 vendor_default_prop）：companion
        //   全局 resetprop 写得进文件但 app 读不到，严格 COW 也会因「路由区未映射」
        //   跳过。这里对 custom_props 里**显式**写出的这类 key，在进程内合成匿名
        //   属性区并挂到对应 context 节点，使 SystemProperties.get 在本进程可见。
        //   两种模式都执行：它只补「本进程永远读不到」的缺口，不改任何真实映射。
        if let Err(e) =
            cow_props::apply_unreadable_ctx_synth(&prop_map, &explicit_props, &merged.hide_maps)
        {
            warn!("Unreadable-context property synth failed: {e:#}");
        }

        // Publish identity only after every gated property step succeeded, so a
        // failed generation or property pass cannot install hooks behind a
        // stopped or superseded configuration.
        let identity_ready = match identity_payload {
            Some(payload) => IDENTITY
                .lock()
                .map(|mut slot| {
                    *slot = Some(payload);
                })
                .is_ok(),
            None => false,
        };

        // ③ DlClose：身份 hook 需要 LSPlant/ShadowHook 保持映射到进程结束。
        if !identity_ready {
            api.set_option(ZygiskOption::DlCloseModuleLibrary);
        }
        Ok(())
    }

    #[cfg(target_os = "android")]
    fn install_identity(env: &mut EnvUnowned, plan: &str, dex: &[u8]) -> bool {
        let Ok(plan) = std::ffi::CString::new(plan) else {
            return false;
        };
        let length = plan.as_bytes().len();
        env.with_env(|jenv| {
            let code = unsafe {
                duck_identity_install(
                    jenv.get_raw(),
                    plan.as_ptr(),
                    length,
                    dex.as_ptr(),
                    dex.len(),
                )
            };
            Ok::<_, jni::errors::Error>(code >= 1)
        })
        .resolve::<crate::jni_policy::ClearAndDefault>()
    }

    fn extract_android_user_id(args: &<V4 as ZygiskRaw>::AppSpecializeArgs) -> u32 {
        // Android 的 app UID = userId * 100000 + appId
        // 这里的 userId 对应 /data/user/<userId>/... 里的数字
        const AID_USER_OFFSET: u32 = 100_000;
        let uid = *args.uid;
        if uid <= 0 {
            return 0;
        }
        (uid as u32) / AID_USER_OFFSET
    }

    fn extract_package_name(
        env: &mut EnvUnowned,
        args: &<V4 as ZygiskRaw>::AppSpecializeArgs,
    ) -> anyhow::Result<String> {
        let result: String = env
            .with_env(|_jenv| -> Result<String, jni::errors::Error> {
                // A required jstring argument can still contain a null Java reference.
                // Formatting it would yield "<NULL>" rather than triggering the fallback.
                if !args.app_data_dir.is_null() {
                    let app_data_dir = args.app_data_dir.to_string();
                    if let Some(package) = app_data_dir.rsplit('/').next()
                        && !package.is_empty()
                    {
                        return Ok(package.to_string());
                    }
                }
                if args.nice_name.is_null() {
                    return Ok(String::new());
                }
                let nice_name = args.nice_name.to_string();

                let mut nice_name: String = nice_name;
                if let Some(idx) = nice_name.find(':') {
                    nice_name.truncate(idx);
                }

                Ok(nice_name)
            })
            .resolve::<crate::jni_policy::ClearAndDefault>();
        Ok(result)
    }
}

fn load_profile(api: &mut ZygiskApi<V4>, package: &str) -> anyhow::Result<Option<Activation>> {
    // Private root state is intentionally inaccessible in the zygote SELinux domain.
    let response = companion::send_companion_command(
        api,
        &companion::CompanionRequest::ResolveProfile(package.to_owned()),
    )?;
    anyhow::ensure!(
        response.status == 0,
        "{}",
        response.message.unwrap_or_default()
    );
    Ok(response.activation)
}

fn configure_log_level(debug_enabled: bool) {
    let level = if debug_enabled {
        LevelFilter::Info
    } else {
        // 非 debug 不打印任何日志（Error 也不落盘）。
        LevelFilter::Off
    };
    log::set_max_level(level);
}

fn flush_log_buffer_to_companion(api: &mut ZygiskApi<V4>) -> anyhow::Result<()> {
    let lines = file_logger::drain_lines();
    if lines.is_empty() {
        return Ok(());
    }

    let request = companion::CompanionRequest::WriteLog(companion::WriteLogRequest { lines });
    let response = companion::send_companion_command(api, &request)?;
    if response.status != 0 {
        anyhow::bail!(
            response
                .message
                .unwrap_or_else(|| "companion write log failed".to_string())
        );
    }
    Ok(())
}

// Note: The register_module macro should handle the EnvUnowned properly
// The unwrap_unchecked issue is a macro expansion problem in jni 0.22
// We'll let the macro handle this internally
zygisk_api::register_module!(MyModule);
zygisk_api::register_companion!(handle_companion_request);
