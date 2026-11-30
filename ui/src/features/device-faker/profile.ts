/** Build an editable TOML candidate; publication always goes through engine validation. */
export interface ProfileOptions {
  randomDeviceId?: boolean
  extra?: Readonly<Record<string, string | number>>
  customProperties?: Readonly<Record<string, string>>
}

/** Encode a string as a TOML basic string (also escaping U+007F DEL). */
export function tomlString(value: string): string {
  return JSON.stringify(value).replace(/\x7f/g, "\\u007f")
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
      typeof value === "number" ? `${key} = ${value}` : `${key} = ${tomlString(value)}`,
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
        .map(([key, value]) => `${tomlString(key)} = ${tomlString(value)}`)
        .join(", ")} }\n`
    : ""
  const identity = options.randomDeviceId ? "random_device_id = true\n" : ""
  if (name.trim()) {
    return `\n[templates.${tomlString(name.trim())}]\npackages = [${targets.map(tomlString).join(",")}]\n${identity}${lines}\n${custom}\n`
  }
  return targets
    .map(
      (target) => `\n[[apps]]\npackage = ${tomlString(target)}\n${identity}${lines}\n${custom}\n`,
    )
    .join("")
}

/** 32-byte seed as lowercase hexadecimal; generated only in the WebUI. */
export function randomIdentitySeed(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(32))
  return Array.from(bytes, (value) => value.toString(16).padStart(2, "0")).join("")
}

export type MultilineQuote = '"""' | "'''" | null

export interface TomlScanState {
  multiline: MultilineQuote
  bracketDepth: number
}

export function createTomlScanState(): TomlScanState {
  return { multiline: null, bracketDepth: 0 }
}

/**
 * Strip an inline TOML comment (`# ...`) outside quotes while updating
 * multi-line string state and bracket nesting depth across lines.
 */
export function scanTomlLine(
  line: string,
  state: TomlScanState,
): { code: string; startedInMultiline: boolean; startedInBrackets: boolean } {
  const startedInMultiline = state.multiline !== null
  const startedInBrackets = state.bracketDepth > 0
  let quote: '"' | "'" | null = null
  let escape = false
  let commentAt = -1
  let i = 0
  while (i < line.length) {
    const ch = line[i]!
    if (state.multiline === '"""') {
      if (escape) {
        escape = false
        i++
      } else if (ch === "\\") {
        escape = true
        i++
      } else if (line.startsWith('"""', i)) {
        // TOML allows 1-2 extra quotes directly before the closing `"""`.
        let run = 3
        while (run < 5 && line[i + run] === '"') run++
        state.multiline = null
        i += run
      } else {
        i++
      }
      continue
    }
    if (state.multiline === "'''") {
      if (line.startsWith("'''", i)) {
        let run = 3
        while (run < 5 && line[i + run] === "'") run++
        state.multiline = null
        i += run
      } else {
        i++
      }
      continue
    }
    if (quote === '"') {
      if (escape) escape = false
      else if (ch === "\\") escape = true
      else if (ch === '"') quote = null
      i++
      continue
    }
    if (quote === "'") {
      if (ch === "'") quote = null
      i++
      continue
    }
    if (line.startsWith('"""', i)) {
      state.multiline = '"""'
      i += 3
      continue
    }
    if (line.startsWith("'''", i)) {
      state.multiline = "'''"
      i += 3
      continue
    }
    if (ch === '"' || ch === "'") {
      quote = ch
      i++
      continue
    }
    if (ch === "#") {
      commentAt = i
      break
    }
    if (ch === "[" || ch === "{") {
      state.bracketDepth++
    } else if ((ch === "]" || ch === "}") && state.bracketDepth > 0) {
      state.bracketDepth--
    }
    i++
  }
  const code = (commentAt >= 0 ? line.slice(0, commentAt) : line).trim()
  return { code, startedInMultiline, startedInBrackets }
}

/** Parse a single bare, basic-quoted, or literal-quoted TOML key token. */
export function parseTomlKeyToken(raw: string): string | null {
  const trimmed = raw.trim()
  if (!trimmed) return null
  if (trimmed.startsWith('"') && trimmed.endsWith('"') && trimmed.length >= 2) {
    try {
      const parsed: unknown = JSON.parse(trimmed)
      return typeof parsed === "string" ? parsed : null
    } catch {
      return null
    }
  }
  if (trimmed.startsWith("'") && trimmed.endsWith("'") && trimmed.length >= 2) {
    return trimmed.slice(1, -1)
  }
  return /^[A-Za-z0-9_-]+$/.test(trimmed) ? trimmed : null
}

export interface ParsedTomlHeader {
  isArray: boolean
  segments: string[]
}

/**
 * Parse a TOML table (`[a.b]`) or array-of-tables (`[[a.b]]`) header into its
 * normalized key path segments. Returns `null` if the line is not a valid header.
 */
export function parseTomlHeader(code: string): ParsedTomlHeader | null {
  if (!code.startsWith("[") || !code.endsWith("]")) return null
  let isArray = false
  let inner: string
  if (code.startsWith("[[") && code.endsWith("]]")) {
    isArray = true
    inner = code.slice(2, -2).trim()
  } else if (code.startsWith("[[") || code.endsWith("]]")) {
    return null
  } else {
    inner = code.slice(1, -1).trim()
  }
  if (!inner) return null

  const segments: string[] = []
  let i = 0
  while (i < inner.length) {
    while (i < inner.length && (inner[i] === " " || inner[i] === "\t")) i++
    if (i >= inner.length) return null
    const ch = inner[i]!
    if (ch === '"') {
      let j = i + 1
      let escape = false
      while (j < inner.length) {
        if (escape) escape = false
        else if (inner[j] === "\\") escape = true
        else if (inner[j] === '"') break
        j++
      }
      if (j >= inner.length) return null
      const parsed = parseTomlKeyToken(inner.slice(i, j + 1))
      if (parsed === null) return null
      segments.push(parsed)
      i = j + 1
    } else if (ch === "'") {
      const j = inner.indexOf("'", i + 1)
      if (j < 0) return null
      segments.push(inner.slice(i + 1, j))
      i = j + 1
    } else {
      let j = i
      while (j < inner.length && /[A-Za-z0-9_-]/.test(inner[j]!)) j++
      if (j === i) return null
      segments.push(inner.slice(i, j))
      i = j
    }
    while (i < inner.length && (inner[i] === " " || inner[i] === "\t")) i++
    if (i < inner.length) {
      if (inner[i] !== ".") return null
      i++
      if (i >= inner.length) return null
    }
  }
  return segments.length ? { isArray, segments } : null
}

function removeLinesCleanly(lines: string[], skip: ReadonlySet<number>): string {
  const kept: string[] = []
  let removedJustBefore = false
  for (let i = 0; i < lines.length; i++) {
    if (skip.has(i)) {
      removedJustBefore = true
      continue
    }
    const line = lines[i]!
    // Avoid leaving duplicate blank lines right where lines were removed, without touching other lines.
    if (
      removedJustBefore &&
      line.trim() === "" &&
      (kept.length === 0 || kept[kept.length - 1]!.trim() === "")
    ) {
      continue
    }
    removedJustBefore = false
    kept.push(line)
  }
  return kept.join("\n")
}

/**
 * Remove a root-level empty inline array (`apps = []`) or empty inline table
 * (`templates = {}`, `identity = {}`) before the first `[table]` header.
 * Non-empty declarations and keys inside tables are left untouched.
 */
export function stripRootEmptyDeclaration(
  content: string,
  key: string,
  openChar: "[" | "{",
  closeChar: "]" | "}",
): string {
  const lines = content.split(/\r?\n/)
  const state = createTomlScanState()
  const skip = new Set<number>()

  for (let i = 0; i < lines.length; i++) {
    const { code, startedInMultiline, startedInBrackets } = scanTomlLine(lines[i]!, state)
    if (startedInMultiline || startedInBrackets || !code) continue
    if (parseTomlHeader(code)) break
    const eq = code.indexOf("=")
    if (eq <= 0) continue
    if (parseTomlKeyToken(code.slice(0, eq)) !== key) continue
    const rhs = code.slice(eq + 1).trim()
    if (!rhs.startsWith(openChar)) continue
    const rest = rhs.slice(1).trim()
    if (rest === closeChar) {
      skip.add(i)
      continue
    }
    if (rest !== "") continue
    const lookahead: TomlScanState = { ...state }
    for (let j = i + 1; j < lines.length; j++) {
      const next = scanTomlLine(lines[j]!, lookahead)
      if (next.startedInMultiline || !next.code) continue
      if (next.code === closeChar && lookahead.bracketDepth === 0) {
        for (let k = i; k <= j; k++) skip.add(k)
        i = j
        state.multiline = lookahead.multiline
        state.bracketDepth = lookahead.bracketDepth
      }
      break
    }
  }

  if (!skip.size) return content
  return removeLinesCleanly(lines, skip)
}

/**
 * Remove an empty single-bracket table header (such as `[apps]`) that has no
 * key-value entries before the next table header or EOF.
 */
function stripEmptyTableSection(content: string, tableName: string): string {
  const lines = content.split(/\r?\n/)
  const state = createTomlScanState()
  const sections: Array<{ parsed: ParsedTomlHeader; startLine: number; hasBody: boolean }> = []

  for (let i = 0; i < lines.length; i++) {
    const { code, startedInMultiline, startedInBrackets } = scanTomlLine(lines[i]!, state)
    const parsed = !startedInMultiline && !startedInBrackets ? parseTomlHeader(code) : null
    if (parsed) {
      sections.push({ parsed, startLine: i, hasBody: false })
    } else if (sections.length && (startedInMultiline || code.length > 0)) {
      sections[sections.length - 1]!.hasBody = true
    }
  }

  const skip = new Set<number>()
  for (const section of sections) {
    if (
      !section.hasBody &&
      !section.parsed.isArray &&
      section.parsed.segments.length === 1 &&
      section.parsed.segments[0] === tableName
    ) {
      skip.add(section.startLine)
    }
  }
  if (!skip.size) return content
  return removeLinesCleanly(lines, skip)
}

/**
 * Adds the global seed table once without moving root-level settings into
 * `[identity]`. Existing seeds are left untouched so a user-edited seed is
 * never replaced by the profile builder.
 */
export function ensureIdentitySeed(content: string, seed = randomIdentitySeed()): string {
  const cleaned = stripRootEmptyDeclaration(content, "identity", "{", "}")
  const lines = cleaned.split(/\r?\n/)
  const state = createTomlScanState()

  let firstSectionLine = -1
  let hasRootEntries = false
  let identityStart = -1
  let identityEnd = lines.length
  let hasSeed = false

  for (let i = 0; i < lines.length; i++) {
    const { code, startedInMultiline, startedInBrackets } = scanTomlLine(lines[i]!, state)
    const parsed = !startedInMultiline && !startedInBrackets ? parseTomlHeader(code) : null
    if (parsed) {
      if (firstSectionLine < 0) firstSectionLine = i
      if (identityStart >= 0 && identityEnd === lines.length) identityEnd = i
      if (
        identityStart < 0 &&
        !parsed.isArray &&
        parsed.segments.length === 1 &&
        parsed.segments[0] === "identity"
      ) {
        identityStart = i
      }
      continue
    }
    if (firstSectionLine < 0 && (startedInMultiline || code.length > 0)) {
      hasRootEntries = true
    }
    if (identityStart >= 0 && i < identityEnd && !startedInMultiline && !startedInBrackets) {
      const eq = code.indexOf("=")
      if (eq > 0 && parseTomlKeyToken(code.slice(0, eq)) === "seed") {
        hasSeed = true
      }
    }
  }

  if (identityStart >= 0) {
    if (hasSeed) return cleaned
    const updated = [...lines]
    updated.splice(identityStart + 1, 0, `seed = ${tomlString(seed)}`)
    const result = updated.join("\n")
    return result.endsWith("\n") ? result : `${result}\n`
  }

  if (!hasRootEntries) {
    return `[identity]\nseed = ${tomlString(seed)}\n${cleaned}`
  }

  const block = ["[identity]", `seed = ${tomlString(seed)}`]
  if (firstSectionLine >= 0) {
    const before = lines.slice(0, firstSectionLine)
    while (before.length && before[before.length - 1]!.trim() === "") before.pop()
    const after = lines.slice(firstSectionLine)
    return [...before, "", ...block, "", ...after].join("\n")
  }

  const trimmed = cleaned.trimEnd()
  return `${trimmed}\n\n${block.join("\n")}\n`
}

/** Names of `[templates.<name>]` tables already declared in a TOML document. */
function templateNames(content: string): Set<string> {
  const names = new Set<string>()
  const state = createTomlScanState()
  for (const line of content.split(/\r?\n/)) {
    const { code, startedInMultiline, startedInBrackets } = scanTomlLine(line, state)
    if (startedInMultiline || startedInBrackets) continue
    const parsed = parseTomlHeader(code)
    if (parsed && !parsed.isArray && parsed.segments[0] === "templates" && parsed.segments[1]) {
      names.add(parsed.segments[1])
    }
  }
  return names
}

/**
 * TOML forbids declaring `[templates.X]` twice. Give a generated template whose
 * name is already used by the draft a unique `X 2`, `X 3`, ... name instead.
 */
function renameCollidingTemplates(draft: string, snippet: string): string {
  const taken = templateNames(draft)
  const state = createTomlScanState()
  return snippet
    .split("\n")
    .map((line) => {
      const { code, startedInMultiline, startedInBrackets } = scanTomlLine(line, state)
      if (startedInMultiline || startedInBrackets) return line
      const parsed = parseTomlHeader(code)
      if (
        !parsed ||
        parsed.isArray ||
        parsed.segments.length !== 2 ||
        parsed.segments[0] !== "templates"
      ) {
        return line
      }
      const original = parsed.segments[1]!
      let name = original
      for (let n = 2; taken.has(name); n++) name = `${original} ${n}`
      taken.add(name)
      return name === original ? line : `[templates.${tomlString(name)}]`
    })
    .join("\n")
}

/**
 * Append a generated profile snippet into an existing TOML draft, removing
 * conflicting empty root declarations (such as `apps = []` or `templates = {}`
 * left by TOML serializers) and ensuring `[identity] seed` when needed.
 */
export function appendProfileToDraft(draft: string, snippet: string, seed?: string): string {
  const snippetState = createTomlScanState()
  let hasAppsHeader = false
  let hasTemplatesHeader = false
  let enablesRandomDeviceId = false

  for (const line of snippet.split(/\r?\n/)) {
    const { code, startedInMultiline, startedInBrackets } = scanTomlLine(line, snippetState)
    if (startedInMultiline || startedInBrackets || !code) continue
    const parsed = parseTomlHeader(code)
    if (parsed) {
      if (parsed.isArray && parsed.segments.length === 1 && parsed.segments[0] === "apps") {
        hasAppsHeader = true
      } else if (
        !parsed.isArray &&
        parsed.segments.length >= 2 &&
        parsed.segments[0] === "templates"
      ) {
        hasTemplatesHeader = true
      }
      continue
    }
    const eq = code.indexOf("=")
    if (
      eq > 0 &&
      parseTomlKeyToken(code.slice(0, eq)) === "random_device_id" &&
      code.slice(eq + 1).trim() === "true"
    ) {
      enablesRandomDeviceId = true
    }
  }

  let base = draft
  let snippetText = snippet
  if (hasTemplatesHeader) {
    snippetText = renameCollidingTemplates(draft, snippet)
  }
  // An empty `[apps]` table is never valid (the engine expects an array of tables).
  base = stripEmptyTableSection(base, "apps")
  if (hasAppsHeader) {
    base = stripRootEmptyDeclaration(base, "apps", "[", "]")
  }
  if (hasTemplatesHeader) {
    base = stripRootEmptyDeclaration(base, "templates", "{", "}")
  }

  let combined: string
  if (!base) {
    combined = snippetText
  } else if (base.endsWith("\n") || snippetText.startsWith("\n")) {
    combined = base + snippetText
  } else {
    combined = `${base}\n${snippetText}`
  }

  if (enablesRandomDeviceId) {
    combined = ensureIdentitySeed(combined, seed)
  }
  return combined
}
