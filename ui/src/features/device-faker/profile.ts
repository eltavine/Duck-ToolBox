/** Build an editable TOML candidate; publication always goes through engine validation. */
export interface ProfileOptions {
  randomDeviceId?: boolean
}

export function profileSnippet(
  name: string,
  packages: string,
  fields: Record<string, string>,
  options: ProfileOptions = {},
): string {
  const targets = packages.split(/[\s,]+/).filter(Boolean)
  if (!targets.length) throw new Error("package_required")
  const properties = Object.entries(fields)
    .filter(([, value]) => value.trim())
    .map(([key, value]) => `${key} = ${JSON.stringify(value.trim())}`)
  if (!properties.length) throw new Error("field_required")
  const identity = options.randomDeviceId ? "random_device_id = true\n" : ""
  if (name.trim()) {
    return `\n[templates.${JSON.stringify(name.trim())}]\npackages = ${JSON.stringify(targets)}\n${identity}${properties.join("\n")}\n`
  }
  return targets
    .map(
      (target) =>
        `\n[[apps]]\npackage = ${JSON.stringify(target)}\n${identity}${properties.join("\n")}\n`,
    )
    .join("")
}

/** 32-byte seed as lowercase hexadecimal; generated only in the WebUI. */
export function randomIdentitySeed(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(32))
  return Array.from(bytes, (value) => value.toString(16).padStart(2, "0")).join("")
}

/**
 * Adds the global seed table once. Existing tables are left untouched so a
 * user-edited seed is never replaced by the profile builder.
 */
export function ensureIdentitySeed(content: string, seed = randomIdentitySeed()): string {
  if (/(^|\n)\s*\[identity\]/.test(content)) return content
  return `[identity]\nseed = ${JSON.stringify(seed)}\n${content}`
}
