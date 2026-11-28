import type { MockModule } from "@/core/mock"
import { MockFailure } from "@/core/mock"
import { listProfilesFromToml, parseIdentityFromToml, generateOverrideValue } from "./identity-toml"

const parameters = new URLSearchParams(location.search)
let content = parameters.has("faker-enabled")
  ? '[[apps]]\npackage = "com.example.app"\nmodel = "Phone"\n'
  : "debug = false\n\n[templates]\n"
if (parameters.has("faker-invalid-config")) content = "invalid["
let revision = "initial"
let backup = content
let backupAfter = ""
let enabled = parameters.has("faker-enabled")
let stopRevision = "initial"
const summary = (value: string) => ({
  templates: [...value.matchAll(/^\[templates\.([^\]]+)\]/gm)].map((m) => m[1]!),
  targets: [...new Set([...value.matchAll(/"(com\.[\w.@]+)"/g)].map((m) => m[1]!))],
  warnings: [],
  global_effects: /companion_resetprop\s*=\s*true|dpi\s*=/.test(value),
})
const config = () => ({
  content,
  revision,
  summary: content.includes("invalid[") ? null : summary(content),
  error: content.includes("invalid[")
    ? "TOML parse error at line 1, column 8: invalid table header"
    : null,
})
function input(value: unknown) {
  return value as Record<string, string | boolean>
}
function check(value: unknown) {
  if (input(value).revision !== revision)
    throw new MockFailure("engine_error", "Configuration changed")
}
const mock: MockModule = {
  feature: { id: "device-faker", contract: 2 },
  handlers: {
    "device-faker.status": () => ({
      enabled,
      stop_revision: stopRevision,
      parent_active: !parameters.has("faker-parent-disabled"),
      startup_ready: !new URLSearchParams(location.search).has("faker-startup-pending"),
      startup_failed: new URLSearchParams(location.search).has("faker-startup-failed"),
      startup_error: new URLSearchParams(location.search).has("faker-startup-failed")
        ? "legacy property pass failed: platform command failed with exit status: 1"
        : null,
      cleanup_pending:
        parameters.has("faker-cleanup-pending") || parameters.has("faker-orphaned-global"),
      global_recovery_requires_reboot: parameters.has("faker-orphaned-global"),
      payload_installed: true,
      payload_active: !parameters.has("faker-parent-disabled"),
      payload_pending: false,
      conflict: parameters.has("faker-conflict"),
      injection_verified: false,
      legacy_available: true,
      installed_module_version: parameters.has("faker-version-missing") ? null : "0.2.2-Stable",
      config: config(),
      upstream_revision: "71e778404a8b1ded3271aa09f936f688141d6b31",
    }),
    "device-faker.config": config,
    "device-faker.preview": (_a, _f, value) => {
      const draft = String(input(value).content)
      if (draft.includes("invalid["))
        throw new MockFailure("engine_error", "Invalid TOML", { code: "invalid_config" })
      return { content: draft, revision, summary: summary(draft) }
    },
    "device-faker.identity-preview": (_a, _f, value) => {
      const raw = input(value)
      const draft = typeof raw.content === "string" ? raw.content : content
      if (draft.includes("invalid["))
        throw new MockFailure("engine_error", "Invalid TOML", { code: "invalid_config" })
      const parsed = parseIdentityFromToml(draft)
      const profiles = listProfilesFromToml(draft)
      const targets = profiles.flatMap((p) =>
        p.packages.map((pkg) => ({
          package: pkg,
          source: p.kind === "template" ? `template:${p.name}` : "app",
          random_device_id: p.randomDeviceId,
          model: p.model || "Pixel 7",
        })),
      )
      const requested = typeof raw.package === "string" ? raw.package : ""
      const selected =
        targets.find((item) => item.package === requested) ??
        targets.find((item) => item.random_device_id) ??
        targets[0] ??
        null
      const hasSeed = /^[0-9a-fA-F]{64}$/.test(parsed.seed) && !/^0+$/.test(parsed.seed)
      const opts = {
        tac: parsed.tac || "35444980",
        mccMnc: parsed.mcc_mnc || "310260",
        webviewVersion: parsed.webview_full_version || "140.0.7339.207",
      }
      const plan =
        hasSeed && selected
          ? {
              version: 1,
              profile: selected.model.toLowerCase(),
              package_name: selected.package.split("@")[0]!,
              user_id: Number(selected.package.split("@")[1] ?? 0) || 0,
              ssaid_key: parsed.seed.toLowerCase(),
              serial: parsed.overrides.serial || "1A2B3C4D5E6F7G",
              imei: [
                parsed.overrides.imei || generateOverrideValue("imei", opts),
                parsed.overrides.imei2 || generateOverrideValue("imei2", opts),
              ],
              meid: [
                parsed.overrides.meid || "A1B2C3D4E5F601",
                parsed.overrides.meid2 || "A1B2C3D4E5F602",
              ],
              imsi: [
                parsed.overrides.imsi || `${opts.mccMnc}123456789`.slice(0, 15),
                parsed.overrides.imsi2 || `${opts.mccMnc}987654321`.slice(0, 15),
              ],
              iccid: [
                parsed.overrides.iccid || "89012601234567890127",
                parsed.overrides.iccid2 || "89012609876543210124",
              ],
              media_drm: parsed.overrides.media_drm || "ab".repeat(32),
              advertising_id: parsed.surfaces.spoof_advertising_id
                ? parsed.overrides.advertising_id || "11111111-2222-4333-8444-555555555555"
                : "",
              appset_id: parsed.surfaces.spoof_appset_id
                ? parsed.overrides.appset_id || "66666666-7777-4888-9999-aaaaaaaaaaaa"
                : "",
              tac: opts.tac,
              firebase_id: parsed.surfaces.spoof_firebase_id
                ? parsed.overrides.firebase_id || "AbCdEfGhIjKlMnOpQrStUv"
                : "",
              mac: parsed.overrides.mac || "02:aa:bb:cc:dd:ee",
              bluetooth_mac: parsed.surfaces.spoof_bluetooth_mac
                ? parsed.overrides.bluetooth_mac || "02:11:22:33:44:55"
                : "",
              vulkan_device_uuid: parsed.surfaces.spoof_vulkan
                ? parsed.overrides.vulkan_device_uuid || "12".repeat(16)
                : "",
              vulkan_driver_uuid: parsed.surfaces.spoof_vulkan
                ? parsed.overrides.vulkan_driver_uuid || "34".repeat(16)
                : "",
              vulkan_pipeline_uuid: parsed.surfaces.spoof_vulkan
                ? parsed.overrides.vulkan_pipeline_uuid || "56".repeat(16)
                : "",
              webview_user_agent: parsed.surfaces.spoof_webview
                ? parsed.overrides.webview_user_agent ||
                  generateOverrideValue("webview_user_agent", opts)
                : "",
              webview_model: parsed.surfaces.spoof_webview ? selected.model || "Pixel 7" : "",
              webview_platform_version: parsed.surfaces.spoof_webview ? "17.0.0" : "",
              webview_full_version: parsed.surfaces.spoof_webview ? opts.webviewVersion : "",
              media_store_generation: 42,
              eid: parsed.surfaces.spoof_eid ? parsed.overrides.eid || "89".repeat(16) : "",
            }
          : null
      return {
        has_seed: hasSeed,
        targets,
        selected_target: selected?.package ?? null,
        plan,
        keymint: plan
          ? {
              model: selected?.model ?? "",
              serial: plan.serial,
              imei: plan.imei[0],
              imei2: plan.imei[1],
              meid: plan.meid[0],
              meid2: plan.meid[1],
              dry_run: true,
              profile: selected?.package ?? "",
            }
          : null,
        summary: summary(draft),
      }
    },
    "device-faker.import-preview": () => {
      const draft = '[[apps]]\npackage = "com.example.legacy@999"\nmodel = "Legacy"\n'
      return { content: draft, revision, summary: summary(draft) }
    },
    "device-faker.apply": (_a, _f, value) => {
      check(value)
      const next = String(input(value).content)
      if (next === content) return config()
      backup = content
      content = next
      backupAfter = revision = `${Date.now()}`
      return config()
    },
    "device-faker.restore-preview": () => {
      if (backupAfter !== revision) throw new MockFailure("engine_error", "Backup is stale")
      return { content: backup, revision, summary: summary(backup) }
    },
    "device-faker.restore": (_a, _f, value) => {
      check(value)
      if (backupAfter !== revision) throw new MockFailure("engine_error", "Backup is stale")
      content = backup
      revision = `${Date.now()}`
      return config()
    },
    "device-faker.enable": (_a, _f, value) => {
      check(value)
      if (input(value).stop_revision !== stopRevision || !summary(content).targets.length) {
        throw new MockFailure("engine_error", "Refresh or configure targets first")
      }
      enabled = true
      return { enabled, stop_revision: stopRevision }
    },
    "device-faker.disable": () => {
      enabled = false
      stopRevision = `${Date.now()}`
      return { enabled, stop_revision: stopRevision }
    },
  },
}
export default mock
