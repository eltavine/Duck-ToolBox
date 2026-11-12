import { z } from "zod"

const check = z.enum(["pass", "fail", "not_checked"])
const patch = z.string().regex(/^\d{4}(0[1-9]|1[0-2])(0[1-9]|[12][0-9]|3[01])?$/)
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
  os_patch_level: patch.optional(),
  vendor_patch_level: patch.optional(),
  boot_patch_level: patch.optional(),
})
