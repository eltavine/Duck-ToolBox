import { z } from "zod"

const check = z.enum(["pass", "fail", "not_checked"])
const isoDate = z.iso.date()
const monthPatch = z
  .string()
  .regex(/^\d{6}$/)
  .refine((value) => isoDate.safeParse(`${value.slice(0, 4)}-${value.slice(4)}-01`).success)
const dailyPatch = z
  .string()
  .regex(/^\d{8}$/)
  .refine(
    (value) =>
      isoDate.safeParse(`${value.slice(0, 4)}-${value.slice(4, 6)}-${value.slice(6)}`).success,
  )
export const attestationEvidenceSchema = z.strictObject({
  verification_site: z.enum(["local", "independent"]),
  checked_at: z.iso.datetime({ offset: true }),
  chain_signatures: check,
  trust_anchor: check,
  validity: check,
  revocation: z.enum(["clear", "revoked", "suspended", "not_checked"]),
  security_level: z.enum(["software", "tee", "strongbox"]).optional(),
  device_locked: z.boolean().optional(),
  verified_boot_state: z.enum(["verified", "self_signed", "unverified", "failed"]).optional(),
  os_patch_level: monthPatch.optional(),
  vendor_patch_level: dailyPatch.optional(),
  boot_patch_level: dailyPatch.optional(),
})
