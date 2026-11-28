import { z } from "zod"
import { duckd } from "@/core/duckd"

const summarySchema = z.object({
  templates: z.array(z.string()),
  targets: z.array(z.string()),
  warnings: z.array(
    z.object({
      code: z.enum(["overlap", "delete_requires_global", "pi_priority", "mapping_hide_ignored"]),
      target: z.string().optional(),
      count: z.number().optional(),
    }),
  ),
  global_effects: z.boolean(),
})
const configSchema = z.object({
  content: z.string(),
  revision: z.string(),
  summary: summarySchema.nullable(),
  error: z.string().nullable(),
})
const previewSchema = z.object({
  content: z.string(),
  revision: z.string(),
  summary: summarySchema,
})
const powerSchema = z.object({ enabled: z.boolean(), stop_revision: z.string() })
const statusSchema = powerSchema.extend({
  parent_active: z.boolean(),
  startup_ready: z.boolean(),
  startup_failed: z.boolean(),
  startup_error: z.string().nullable().default(null),
  cleanup_pending: z.boolean(),
  global_recovery_requires_reboot: z.boolean().default(false),
  payload_installed: z.boolean(),
  payload_active: z.boolean(),
  payload_pending: z.boolean(),
  conflict: z.boolean(),
  injection_verified: z.literal(false),
  legacy_available: z.boolean(),
  installed_module_version: z.string().nullable().default(null),
  config: configSchema,
  upstream_revision: z.string(),
})
const identityPlanSchema = z.object({
  version: z.number(),
  profile: z.string(),
  package_name: z.string(),
  user_id: z.number(),
  ssaid_key: z.string(),
  serial: z.string(),
  imei: z.array(z.string()),
  meid: z.array(z.string()),
  imsi: z.array(z.string()),
  iccid: z.array(z.string()),
  media_drm: z.string(),
  advertising_id: z.string(),
  appset_id: z.string(),
  tac: z.string(),
  firebase_id: z.string(),
  mac: z.string(),
  bluetooth_mac: z.string(),
  vulkan_device_uuid: z.string(),
  vulkan_driver_uuid: z.string(),
  vulkan_pipeline_uuid: z.string(),
  webview_user_agent: z.string(),
  webview_model: z.string(),
  webview_platform_version: z.string(),
  webview_full_version: z.string(),
  media_store_generation: z.number(),
  eid: z.string(),
})
const identityPreviewSchema = z.object({
  has_seed: z.boolean(),
  targets: z.array(
    z.object({
      package: z.string(),
      source: z.string(),
      random_device_id: z.boolean(),
      model: z.string(),
    }),
  ),
  selected_target: z.string().nullable(),
  plan: identityPlanSchema.nullable(),
  keymint: z.record(z.string(), z.unknown()).nullable(),
  summary: summarySchema,
})
export type Preview = z.infer<typeof previewSchema>
export type IdentityPreview = z.infer<typeof identityPreviewSchema>
export const fakerApi = {
  status: () => duckd(["device-faker", "status"], { schema: statusSchema }),
  config: () => duckd(["device-faker", "config"], { schema: configSchema }),
  preview: (content: string) =>
    duckd(["device-faker", "preview"], { input: { content }, schema: previewSchema }),
  identityPreview: (content: string, pkg?: string) =>
    duckd(["device-faker", "identity-preview"], {
      input: pkg ? { content, package: pkg } : { content },
      schema: identityPreviewSchema,
    }),
  importPreview: () => duckd(["device-faker", "import-preview"], { schema: previewSchema }),
  apply: (preview: Preview, acknowledgeGlobal: boolean) =>
    duckd(["device-faker", "apply"], {
      input: {
        content: preview.content,
        revision: preview.revision,
        acknowledge_global: acknowledgeGlobal,
      },
      schema: configSchema,
    }),
  restorePreview: () => duckd(["device-faker", "restore-preview"], { schema: previewSchema }),
  restore: (revision: string, acknowledgeGlobal = false) =>
    duckd(["device-faker", "restore"], {
      input: { revision, acknowledge_global: acknowledgeGlobal },
      schema: configSchema,
    }),
  enable: (revision: string, stopRevision: string) =>
    duckd(["device-faker", "enable"], {
      input: { revision, stop_revision: stopRevision },
      schema: powerSchema,
    }),
  disable: () => duckd(["device-faker", "disable"], { schema: powerSchema }),
}
