import {
  createTomlScanState,
  ensureIdentitySeed,
  parseTomlHeader,
  parseTomlKeyToken,
  randomIdentitySeed,
  scanTomlLine,
  stripRootEmptyDeclaration,
  tomlString,
  type ParsedTomlHeader,
} from "./profile"

export const SURFACE_KEYS = [
  "spoof_advertising_id",
  "spoof_appset_id",
  "spoof_firebase_id",
  "spoof_vulkan",
  "spoof_bluetooth_mac",
  "spoof_webview",
  "spoof_eid",
] as const

export type SurfaceKey = (typeof SURFACE_KEYS)[number]

export const OVERRIDE_KEYS = [
  "serial",
  "imei",
  "imei2",
  "meid",
  "meid2",
  "imsi",
  "imsi2",
  "iccid",
  "iccid2",
  "eid",
  "mac",
  "bluetooth_mac",
  "media_drm",
  "advertising_id",
  "appset_id",
  "firebase_id",
  "webview_user_agent",
  "vulkan_device_uuid",
  "vulkan_driver_uuid",
  "vulkan_pipeline_uuid",
] as const

export type OverrideKey = (typeof OVERRIDE_KEYS)[number]

export interface IdentityFormState {
  seed: string
  tac: string
  mcc_mnc: string
  webview_full_version: string
  surfaces: Record<SurfaceKey, boolean>
  overrides: Record<OverrideKey, string>
}

export interface ProfileEntry {
  id: string
  kind: "template" | "app"
  name: string
  packages: string[]
  model: string
  randomDeviceId: boolean
  headerLine: number
  endLine: number
}

export function defaultIdentityState(): IdentityFormState {
  const surfaces = Object.fromEntries(SURFACE_KEYS.map((key) => [key, true])) as Record<
    SurfaceKey,
    boolean
  >
  const overrides = Object.fromEntries(OVERRIDE_KEYS.map((key) => [key, ""])) as Record<
    OverrideKey,
    string
  >
  return { seed: "", tac: "", mcc_mnc: "", webview_full_version: "", surfaces, overrides }
}

interface SectionRange {
  parsed: ParsedTomlHeader
  startLine: number
  endLine: number
}

function scanSections(lines: string[]): SectionRange[] {
  const sections: SectionRange[] = []
  const state = createTomlScanState()
  for (let i = 0; i < lines.length; i++) {
    const { code, startedInMultiline, startedInBrackets } = scanTomlLine(lines[i]!, state)
    if (startedInMultiline || startedInBrackets) continue
    const parsed = parseTomlHeader(code)
    if (!parsed) continue
    if (sections.length) sections[sections.length - 1]!.endLine = i
    sections.push({ parsed, startLine: i, endLine: lines.length })
  }
  return sections
}

function isTable(section: SectionRange, ...path: string[]): boolean {
  const { isArray, segments } = section.parsed
  return !isArray && segments.length === path.length && path.every((s, n) => segments[n] === s)
}

function isArrayTable(section: SectionRange, name: string): boolean {
  const { isArray, segments } = section.parsed
  return isArray && segments.length === 1 && segments[0] === name
}

function parseTomlString(raw: string): string {
  const trimmed = raw.trim()
  if (trimmed.startsWith('"') && trimmed.endsWith('"')) {
    try {
      const parsed: unknown = JSON.parse(trimmed)
      return typeof parsed === "string" ? parsed : trimmed.slice(1, -1)
    } catch {
      return trimmed.slice(1, -1)
    }
  }
  if (trimmed.startsWith("'") && trimmed.endsWith("'")) {
    return trimmed.slice(1, -1)
  }
  return trimmed
}

function parseKeyValues(lines: string[], startLine: number, endLine: number): Map<string, string> {
  const map = new Map<string, string>()
  const state = createTomlScanState()
  let pendingKey: string | null = null
  let pendingValue = ""
  for (let i = startLine + 1; i < endLine; i++) {
    const { code } = scanTomlLine(lines[i]!, state)
    if (pendingKey !== null) {
      if (code) pendingValue += ` ${code}`
      if (state.bracketDepth === 0 && state.multiline === null) {
        map.set(pendingKey, pendingValue)
        pendingKey = null
      }
      continue
    }
    if (!code) continue
    const eq = code.indexOf("=")
    if (eq <= 0) continue
    const key = parseTomlKeyToken(code.slice(0, eq))
    if (key === null) continue
    const value = code.slice(eq + 1).trim()
    if (state.bracketDepth > 0 || state.multiline !== null) {
      pendingKey = key
      pendingValue = value
      continue
    }
    map.set(key, value)
  }
  return map
}

function parseStringArray(raw: string | undefined): string[] {
  if (!raw) return []
  const matches = raw.matchAll(/"((?:\\.|[^"\\])*)"|'([^']*)'/g)
  const items: string[] = []
  for (const match of matches) {
    items.push(match[1] !== undefined ? parseTomlString(`"${match[1]}"`) : (match[2] ?? ""))
  }
  return items
}

export function parseIdentityFromToml(content: string): IdentityFormState {
  const state = defaultIdentityState()
  const lines = content.split(/\r?\n/)
  for (const section of scanSections(lines)) {
    if (isTable(section, "identity")) {
      const values = parseKeyValues(lines, section.startLine, section.endLine)
      if (values.has("seed")) state.seed = parseTomlString(values.get("seed")!)
      if (values.has("tac")) state.tac = parseTomlString(values.get("tac")!)
      if (values.has("mcc_mnc")) state.mcc_mnc = parseTomlString(values.get("mcc_mnc")!)
      if (values.has("webview_full_version")) {
        state.webview_full_version = parseTomlString(values.get("webview_full_version")!)
      }
      for (const key of SURFACE_KEYS) {
        if (values.has(key)) state.surfaces[key] = values.get(key) !== "false"
      }
    } else if (isTable(section, "identity", "overrides")) {
      const values = parseKeyValues(lines, section.startLine, section.endLine)
      for (const key of OVERRIDE_KEYS) {
        if (values.has(key)) state.overrides[key] = parseTomlString(values.get(key)!)
      }
    }
  }
  return state
}

function renderIdentityBlock(state: IdentityFormState): string[] {
  const out: string[] = []
  const baseLines: string[] = []
  const sanitize = (raw: string) => raw.replace(/[\r\n]+/g, " ")
  if (state.seed.trim()) baseLines.push(`seed = ${tomlString(state.seed.trim())}`)
  if (state.tac.trim()) baseLines.push(`tac = ${tomlString(state.tac.trim())}`)
  if (state.mcc_mnc.trim()) baseLines.push(`mcc_mnc = ${tomlString(state.mcc_mnc.trim())}`)
  if (state.webview_full_version.trim()) {
    baseLines.push(`webview_full_version = ${tomlString(state.webview_full_version.trim())}`)
  }
  for (const key of SURFACE_KEYS) {
    if (!state.surfaces[key]) baseLines.push(`${key} = false`)
  }
  const overrideLines: string[] = []
  for (const key of OVERRIDE_KEYS) {
    const raw = sanitize(state.overrides[key])
    if (raw.trim()) {
      const value = key === "webview_user_agent" ? raw : raw.trim()
      overrideLines.push(`${key} = ${tomlString(value)}`)
    }
  }
  if (baseLines.length || overrideLines.length) {
    out.push("[identity]", ...baseLines)
    if (overrideLines.length) {
      out.push("", "[identity.overrides]", ...overrideLines)
    }
  }
  return out
}

export function writeIdentityToToml(content: string, state: IdentityFormState): string {
  const block = renderIdentityBlock(state)
  const source = block.length ? stripRootEmptyDeclaration(content, "identity", "{", "}") : content
  const lines = source.split(/\r?\n/)
  const sections = scanSections(lines)
  const kept: string[] = []
  const skip = new Set<number>()
  let insertAt = -1

  for (const section of sections) {
    if (isTable(section, "identity") || isTable(section, "identity", "overrides")) {
      if (insertAt < 0) insertAt = section.startLine
      for (let i = section.startLine; i < section.endLine; i++) skip.add(i)
    }
  }

  let inserted = false
  for (let i = 0; i < lines.length; i++) {
    if (i === insertAt && block.length && !inserted) {
      if (kept.length && kept[kept.length - 1]!.trim() !== "") kept.push("")
      kept.push(...block, "")
      inserted = true
    }
    if (!skip.has(i)) kept.push(lines[i]!)
  }

  if (!inserted && block.length) {
    const prefix = kept.join("\n").trimEnd()
    const body = block.join("\n")
    return prefix ? `${prefix}\n\n${body}\n` : `${body}\n`
  }

  const joined = kept
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trimEnd()
  return joined ? `${joined}\n` : ""
}

export function listProfilesFromToml(content: string): ProfileEntry[] {
  const lines = content.split(/\r?\n/)
  const profiles: ProfileEntry[] = []
  let appIndex = 0
  for (const section of scanSections(lines)) {
    const templateSegments = section.parsed.segments
    const isTemplate =
      !section.parsed.isArray &&
      templateSegments.length === 2 &&
      templateSegments[0] === "templates"
    const isApp = isArrayTable(section, "apps")
    if (!isTemplate && !isApp) continue
    const values = parseKeyValues(lines, section.startLine, section.endLine)
    const model = values.has("model") ? parseTomlString(values.get("model")!) : ""
    const randomDeviceId = values.get("random_device_id") === "true"
    if (isTemplate) {
      const name = templateSegments[1]!
      const packages = parseStringArray(values.get("packages"))
      profiles.push({
        id: `template:${section.startLine}:${name}`,
        kind: "template",
        name,
        packages,
        model,
        randomDeviceId,
        headerLine: section.startLine,
        endLine: section.endLine,
      })
    } else {
      const pkg = values.has("package") ? parseTomlString(values.get("package")!) : ""
      profiles.push({
        id: `app:${section.startLine}:${appIndex++}`,
        kind: "app",
        name: pkg || `app #${appIndex}`,
        packages: pkg ? [pkg] : [],
        model,
        randomDeviceId,
        headerLine: section.startLine,
        endLine: section.endLine,
      })
    }
  }
  return profiles
}

export function setProfileRandomDeviceId(
  content: string,
  profileId: string,
  enabled: boolean,
): string {
  const profiles = listProfilesFromToml(content)
  const target = profiles.find((item) => item.id === profileId)
  if (!target) return content
  const lines = content.split(/\r?\n/)
  const state = createTomlScanState()
  const value = `random_device_id = ${enabled ? "true" : "false"}`
  let updated = false
  for (let i = target.headerLine + 1; i < target.endLine; i++) {
    const { code, startedInMultiline, startedInBrackets } = scanTomlLine(lines[i]!, state)
    if (startedInMultiline || startedInBrackets) continue
    const eq = code.indexOf("=")
    if (eq > 0 && parseTomlKeyToken(code.slice(0, eq)) === "random_device_id") {
      lines[i] = value
      updated = true
      break
    }
  }
  if (!updated) {
    // Insert right after the table header so multi-line arrays with blank lines are never split.
    lines.splice(target.headerLine + 1, 0, value)
  }
  let next = lines.join("\n")
  if (enabled) next = ensureIdentitySeed(next, randomIdentitySeed())
  return next.endsWith("\n") ? next : `${next}\n`
}

// ── Platform-valid random generators (mirrors crates/duck-identity/src/format.rs) ──

function randomBytes(length: number): Uint8Array {
  return crypto.getRandomValues(new Uint8Array(length))
}

function randomDigits(length: number): string {
  return Array.from(randomBytes(length), (b) => String(b % 10)).join("")
}

export function luhnCheckDigit(payload: string): number {
  let sum = 0
  let double = true
  for (let i = payload.length - 1; i >= 0; i--) {
    let digit = payload.charCodeAt(i) - 48
    if (double) {
      digit *= 2
      if (digit > 9) digit -= 9
    }
    sum += digit
    double = !double
  }
  return (10 - (sum % 10)) % 10
}

export function generateOverrideValue(
  key: OverrideKey,
  options: { tac?: string; mccMnc?: string; webviewVersion?: string } = {},
): string {
  const tac = /^\d{8}$/.test(options.tac ?? "") ? options.tac! : "35444980"
  const mccMnc = /^\d{5,6}$/.test(options.mccMnc ?? "") ? options.mccMnc! : "310260"
  const webviewVersion = options.webviewVersion?.trim() || "140.0.7339.207"
  switch (key) {
    case "serial": {
      const alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZ0123456789"
      const bytes = randomBytes(14)
      const first = String(bytes[0]! % 10)
      const rest = Array.from(bytes.slice(1), (b) => alphabet[b % alphabet.length]).join("")
      return first + rest
    }
    case "imei":
    case "imei2": {
      const payload = tac + randomDigits(6)
      return payload + String(luhnCheckDigit(payload))
    }
    case "meid":
    case "meid2":
      return Array.from(randomBytes(7), (b) => b.toString(16).padStart(2, "0"))
        .join("")
        .toUpperCase()
    case "imsi":
    case "imsi2":
      return mccMnc + randomDigits(15 - mccMnc.length)
    case "iccid":
    case "iccid2": {
      const payload = "89" + randomDigits(17)
      return payload + String(luhnCheckDigit(payload))
    }
    case "eid":
      return randomDigits(32)
    case "mac":
    case "bluetooth_mac": {
      const bytes = randomBytes(6)
      bytes[0] = (bytes[0]! & 0xfc) | 0x02
      return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join(":")
    }
    case "media_drm":
      return Array.from(randomBytes(32), (b) => b.toString(16).padStart(2, "0")).join("")
    case "advertising_id":
    case "appset_id": {
      const bytes = randomBytes(16)
      bytes[6] = (bytes[6]! & 0x0f) | 0x40
      bytes[8] = (bytes[8]! & 0x3f) | 0x80
      const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("")
      return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`
    }
    case "firebase_id": {
      const bytes = randomBytes(16)
      let binary = ""
      for (const b of bytes) binary += String.fromCharCode(b)
      return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "")
    }
    case "webview_user_agent":
      return `Mozilla/5.0 (Linux; Android 17; Pixel 7 Build/CP4A.261105.040.A1; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/${webviewVersion} Mobile Safari/537.36`
    case "vulkan_device_uuid":
    case "vulkan_driver_uuid":
    case "vulkan_pipeline_uuid":
      return Array.from(randomBytes(16), (b) => b.toString(16).padStart(2, "0")).join("")
  }
}
