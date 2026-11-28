import { z } from "zod"
import { duckd } from "@/core/duckd"
import { previewSchema } from "./api"
const provenanceSchema = previewSchema.shape.provenance

const profilesSchema = z.object({
  overflow: z.boolean().default(false),
  invalid_profiles: z.array(z.object({ id: z.string(), error: z.string() })).default([]),
  profiles: z.array(
    z.object({
      id: z.string(),
      name: z.string(),
      created: z.number(),
      revision: z.string(),
      provenance: provenanceSchema.nullable(),
    }),
  ),
})
const resultSchema = z.enum(["unknown", "pass", "fail", "omitted"])
const propertyPathSchema = z.enum([
  "disabled",
  "private",
  "already_matches",
  "callback",
  "no_rules",
  "unavailable",
])
const requestSchema = z.object({
  mode: z.enum(["unknown", "classic", "standard"]),
  timestamp_ms: z.number().int().positive().max(253402300799999).nullable().optional(),
  provider: z.enum(["unknown", "prepared", "reused"]),
  api_error: z.number().int().min(-2147483648).max(2147483647).nullable().optional(),
  http_status: z.number().int().min(400).max(599).nullable().optional(),
  failure_stage: z
    .enum(["unknown", "provider", "token", "google_decode", "app_check", "app_backend"])
    .optional(),
})
const originSchema = z.object({
  target: z.enum(["unknown", "local", "other"]),
  profile_type: z.enum(["unknown", "personal", "work", "secondary", "private"]),
  optional_labels: z.enum(["unknown", "both", "basic", "strong", "neither"]),
})
const recordSourceSchema = z.enum(["manual", "play_store", "decoded"])
const deviceEvidenceSchema = z.object({
  system_sdk: z.number().nullable(),
  product_first_api: z.number().nullable(),
  board_first_api: z.number().nullable(),
  vendor_api_level: z.number().nullable().optional(),
  tee_rkp_only: z.string().nullable().optional(),
  strongbox_rkp_only: z.string().nullable().optional(),
  kernel_verified_boot: z.string().nullable(),
  kernel_lock: z.string().nullable(),
  property_verified_boot: z.string().nullable(),
  property_lock: z.string().nullable(),
  system_patch: z.string().nullable(),
  vendor_patch: z.string().nullable(),
  boot_patch: z.string().nullable(),
})
const recordsSchema = z.object({
  records: z.array(
    originSchema.partial().extend({
      id: z.string(),
      created: z.number(),
      app: z.string(),
      version: z.string(),
      note: z.string(),
      results: z.tuple([resultSchema, resultSchema, resultSchema]),
      revision: z.string(),
      model: z.string(),
      fingerprint: z.string(),
      enabled: z.boolean(),
      mode: z.enum(["full", "scripts-only"]),
      source: recordSourceSchema.nullable().optional(),
      environment: z
        .object({
          system_sdk: z.number().nullable().optional(),
          captured_at: z.number().int().nonnegative().nullable().optional(),
          gms_version: z.string().nullable().optional(),
          store_version: z.string().nullable().optional(),
          device: deviceEvidenceSchema.optional(),
          processes: z
            .array(
              z.object({
                process: z.string(),
                pid: z.number().int().positive(),
                sdk: z.string().nullable(),
                release: z.string().nullable(),
                fingerprint: z.string().nullable(),
                first_api: z.string().nullable(),
                first_api_callback: z.string().nullable().optional(),
                property_path: propertyPathSchema.nullable(),
                observed_at: z.number().nullable().optional(),
                revision: z.string().nullable().optional(),
              }),
            )
            .optional(),
          activation: z
            .object({ reboot_required: z.boolean(), process_restart_required: z.boolean() })
            .nullable()
            .optional(),
        })
        .nullable()
        .optional(),
      report: z
        .object({
          labels: z.array(z.string()),
          licensing: z.string().nullable(),
          recognition: z.string().nullable(),
          sdk: z.number().nullable(),
          label_state: z.enum(["missing", "empty", "present"]).optional(),
          other_labels: z.number().int().min(0).max(8).optional(),
          testing_response: z.boolean().nullable().optional(),
        })
        .nullable()
        .optional(),
      installation_source: z.string().default(""),
      request: requestSchema.optional(),
    }),
  ),
  user_reported: z.literal(true),
  verdict_verified: z.literal(false),
})
export const inspectionSchema = z.object({
  revision: z.string(),
  patch_property_mode: z.enum(["legacy", "system", "build", "explicit"]).optional(),
  read_error: z.string().nullable(),
  runtime_observed: z.boolean(),
  runtime_error: z.string().nullable().optional(),
  device: deviceEvidenceSchema.optional(),
  targets: z
    .array(
      z.object({
        process: z.string(),
        pid: z.number().int().positive().nullable(),
        state: z.enum([
          "unknown",
          "not_running",
          "running_unobserved",
          "stale_revision",
          "current",
        ]),
        revision: z.string().nullable(),
      }),
    )
    .default([]),
  processes: z
    .array(
      z.object({
        process: z.string(),
        pid: z.number(),
        start: z.string(),
        boot_id: z.string(),
        revision: z.string(),
        property_hook: z.boolean(),
        private_requested: z.number().int().nonnegative().max(1024).default(0),
        private_matching: z.number().int().nonnegative().max(1024).default(0),
        observed_at: z.number().optional(),
        first_api_direct: z.string().optional(),
        property_path: propertyPathSchema.optional(),
        direct_properties: z.record(z.string(), z.string()).optional(),
        long_properties: z.array(z.string()).optional(),
        planned: z.record(z.string(), z.string()).optional(),
        build: z.record(z.string(), z.string()),
        properties: z.record(z.string(), z.string()),
      }),
    )
    .default([]),
  verdict_verified: z.literal(false),
  rows: z.array(
    z.object({
      field: z.string(),
      property: z.string(),
      system: z.string().nullable(),
      saved_build: z.string().nullable(),
      saved_property: z.string().nullable(),
      observed: z.null(),
    }),
  ),
})
export type ReportedResult = z.infer<typeof resultSchema>
export type RequestContext = z.infer<typeof requestSchema>
export type RecordOrigin = z.infer<typeof originSchema>
export type DeviceEvidence = z.infer<typeof deviceEvidenceSchema>
export type TestRecord = z.infer<typeof recordsSchema>["records"][number]
export type TestRecordInput = Partial<RecordOrigin> & {
  app: string
  version: string
  note: string
  basic: ReportedResult
  device: ReportedResult
  strong: ReportedResult
  revision: string
  installation_source?: string
  request?: RequestContext
  source?: "manual" | "play_store"
}
const command = (op: string) => ["play-integrity", op]
export const libraryApi = {
  profiles: () => duckd(command("profile-list"), { schema: profilesSchema }),
  saveProfile: (name: string, content: string, provenance?: z.infer<typeof provenanceSchema>) =>
    duckd(command("profile-save"), {
      input: { name, content, provenance },
      schema: profilesSchema,
    }),
  profilePreview: (id: string) =>
    duckd(command("profile-preview"), { input: { id }, schema: previewSchema }),
  deleteProfile: (id: string) =>
    duckd(command("profile-delete"), { input: { id }, schema: profilesSchema }),
  inspect: () => duckd(command("inspect"), { schema: inspectionSchema }),
  records: () => duckd(command("record-list"), { schema: recordsSchema }),
  saveRecord: (input: TestRecordInput) =>
    duckd(command("record-save"), { input, schema: recordsSchema }),
  importRecord: (
    report: unknown,
    revision: string,
    installation_source: string,
    origin?: RecordOrigin,
  ) =>
    duckd(command("record-import"), {
      input: { report, revision, installation_source, ...origin },
      schema: recordsSchema,
    }),
  clearRecords: () => duckd(command("record-clear"), { schema: recordsSchema }),
}
