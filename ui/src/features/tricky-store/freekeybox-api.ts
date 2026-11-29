import { z } from "zod"

import { duckd } from "@/core/duckd"

const pendingDeviceSchema = z.object({
  user_code: z.string(),
  verification_uri: z.string(),
  verification_uri_complete: z.string(),
  expires_at_unix: z.number(),
  interval_seconds: z.number(),
})
export type FreeKeyboxPendingDevice = z.infer<typeof pendingDeviceSchema>

const accountSchema = z.object({
  id: z.string(),
  name: z.string(),
  email: z.string(),
})

const registrationSchema = z.object({
  policy: z.enum(["off", "optional", "required", "unspecified"]).catch("unspecified"),
  pending: z.boolean(),
})

const keyboxAccessSchema = z.object({
  state: z.enum(["inactive", "ready", "unavailable", "unspecified"]).catch("unspecified"),
  entitled: z.boolean(),
  subscription_start_unix: z.number().nullable(),
  subscription_expire_unix: z.number().nullable(),
  keybox_expire_unix: z.number().nullable(),
  quota_remaining: z.number(),
  uses_quota: z.boolean(),
})
export type FreeKeyboxAccess = z.infer<typeof keyboxAccessSchema>

const quotaSchema = z.object({
  remaining: z.number(),
  granted: z.number(),
  used: z.number(),
  next_expire_unix: z.number().nullable(),
})

const subscriptionSchema = z.object({
  id: z.string(),
  plan_name: z.string(),
  status: z
    .enum(["scheduled", "active", "paused", "expired", "revoked", "unspecified"])
    .catch("unspecified"),
  start_unix: z.number().nullable(),
  expire_unix: z.number().nullable(),
})
export type FreeKeyboxSubscription = z.infer<typeof subscriptionSchema>

export const freeKeyboxStatusSchema = z.object({
  base_url: z.string(),
  default_base_url: z.string(),
  auth_mode: z.enum(["none", "oauth", "api_key"]).catch("none"),
  api_key_prefix: z.string().nullable(),
  account: accountSchema.nullable(),
  pending_device: pendingDeviceSchema.nullable(),
  registration: registrationSchema.nullable(),
  access: keyboxAccessSchema.nullable(),
  quota: quotaSchema.nullable(),
  subscriptions: z.array(subscriptionSchema),
  remote_error_code: z.string().nullable(),
  remote_error: z.string().nullable(),
})
export type FreeKeyboxStatus = z.infer<typeof freeKeyboxStatusSchema>

const devicePollSchema = z.object({
  state: z.enum(["pending", "slow_down", "authorized", "denied", "expired"]),
  interval_seconds: z.number().nullable(),
  expires_at_unix: z.number().nullable(),
})
export type FreeKeyboxDevicePoll = z.infer<typeof devicePollSchema>

const redeemResultSchema = z.object({
  plan_name: z.string(),
  uses_granted: z.number(),
  subscription: subscriptionSchema.nullable(),
})
export type FreeKeyboxRedeemResult = z.infer<typeof redeemResultSchema>

const claimOrderResultSchema = z.object({
  order_number: z.string(),
  plan_name: z.string(),
  uses_granted: z.number(),
  subscription_id: z.string().nullable(),
  start_unix: z.number().nullable(),
  expire_unix: z.number().nullable(),
})
export type FreeKeyboxClaimOrderResult = z.infer<typeof claimOrderResultSchema>

const freeKeyboxInstallSchema = z.object({
  backend: z.string(),
  target_path: z.string(),
  backup_path: z.string().nullable(),
  size: z.number(),
  source: z.string(),
  summary: z.object({
    keyboxes: z.number(),
    has_ecdsa: z.boolean(),
    has_rsa: z.boolean(),
    chain_lengths: z.array(z.number()),
  }),
  cached: z.boolean(),
  quota_remaining: z.number().nullable(),
})
export type FreeKeyboxInstall = z.infer<typeof freeKeyboxInstallSchema>

const freeKeyboxReservationSchema = z.object({
  reservation_id: z.string(),
  expires_at_unix: z.number(),
  keybox_expires_at_unix: z.number(),
  quota_remaining: z.number(),
})
export type FreeKeyboxReservation = z.infer<typeof freeKeyboxReservationSchema>

const freeKeyboxReleaseSchema = z.object({
  released: z.boolean(),
  quota_remaining: z.number(),
})
export type FreeKeyboxRelease = z.infer<typeof freeKeyboxReleaseSchema>

const fkb = (...args: string[]) => ["tricky-store", "keybox", "freekeybox", ...args]

export const freeKeyboxApi = {
  status: (offline = false) =>
    duckd(offline ? fkb("status", "--offline") : fkb("status"), { schema: freeKeyboxStatusSchema }),
  setConfig: (base_url: string) =>
    duckd(fkb("config"), { input: { base_url }, schema: freeKeyboxStatusSchema }),
  setApiKey: (api_key: string) =>
    duckd(fkb("api-key"), { input: { api_key }, schema: freeKeyboxStatusSchema }),
  deviceStart: () => duckd(fkb("device-start"), { schema: pendingDeviceSchema }),
  devicePoll: () => duckd(fkb("device-poll"), { schema: devicePollSchema }),
  deviceCancel: () => duckd(fkb("device-cancel"), { schema: z.object({ cancelled: z.boolean() }) }),
  logout: () => duckd(fkb("logout"), { schema: freeKeyboxStatusSchema }),
  skipRegistration: () => duckd(fkb("skip-registration"), { schema: freeKeyboxStatusSchema }),
  assignProfile: () => duckd(fkb("assign-profile"), { schema: keyboxAccessSchema }),
  redeem: (code: string) => duckd(fkb("redeem"), { input: { code }, schema: redeemResultSchema }),
  claimOrder: (order_number: string) =>
    duckd(fkb("claim-order"), { input: { order_number }, schema: claimOrderResultSchema }),
  fetch: () => duckd(fkb("fetch"), { schema: freeKeyboxInstallSchema }),
  reserve: () => duckd(fkb("reserve"), { schema: freeKeyboxReservationSchema }),
  confirm: (reservation_id: string) =>
    duckd(fkb("confirm"), { input: { reservation_id }, schema: freeKeyboxInstallSchema }),
  release: (reservation_id: string) =>
    duckd(fkb("release"), { input: { reservation_id }, schema: freeKeyboxReleaseSchema }),
}
