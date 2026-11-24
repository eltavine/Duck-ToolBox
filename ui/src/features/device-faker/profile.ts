/** Build an editable TOML candidate; publication always goes through engine validation. */
export interface ProfileOptions {
  randomDeviceId?: boolean
  extra?: Readonly<Record<string, string | number>>
  customProperties?: Readonly<Record<string, string>>
}

function properties(
  fields: Record<string, string>,
  extra: Record<string, string | number>,
): string {
  const merged = new Map<string, string | number>()
  for (const [key, value] of Object.entries(fields)) {
    if (value.trim()) merged.set(key, value.trim())
  }
  for (const [key, value] of Object.entries(extra)) {
    if (typeof value === "number" || value.trim()) merged.set(key, value)
  }
  return [...merged]
    .map(([key, value]) =>
      typeof value === "number" ? `${key} = ${value}` : `${key} = ${JSON.stringify(value)}`,
    )
    .join("\n")
}

export function profileSnippet(
  name: string,
  packages: string,
  fields: Record<string, string>,
  options: ProfileOptions = {},
): string {
  const targets = packages.split(/[\s,]+/).filter(Boolean)
  if (!targets.length) throw new Error("package_required")
  const lines = properties(fields, options.extra ?? {})
  if (!lines) throw new Error("field_required")
  const customEntries = Object.entries(options.customProperties ?? {})
  const custom = customEntries.length
    ? `custom_props = { ${customEntries
        .map(([key, value]) => `${JSON.stringify(key)} = ${JSON.stringify(value)}`)
        .join(", ")} }\n`
    : ""
  const identity = options.randomDeviceId ? "random_device_id = true\n" : ""
  if (name.trim()) {
    return `\n[templates.${JSON.stringify(name.trim())}]\npackages = ${JSON.stringify(targets)}\n${identity}${lines}\n${custom}\n`
  }
  return targets
    .map(
      (target) =>
        `\n[[apps]]\npackage = ${JSON.stringify(target)}\n${identity}${lines}\n${custom}\n`,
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
  const header = /(^|\n)([ \t]*\[identity\][^\n]*(?:\n|$))/
  const match = content.match(header)
  if (!match) return `[identity]\nseed = ${JSON.stringify(seed)}\n${content}`
  const start = (match.index ?? 0) + match[0].length
  const rest = content.slice(start)
  const nextTable = rest.search(/\n[ \t]*\[/)
  const section = nextTable >= 0 ? rest.slice(0, nextTable) : rest
  if (/(^|\n)\s*seed\s*=/.test(section)) return content
  const prefix = content.slice(0, start)
  const separator = prefix.endsWith("\n") ? "" : "\n"
  return prefix + separator + `seed = ${JSON.stringify(seed)}\n` + content.slice(start)
}
