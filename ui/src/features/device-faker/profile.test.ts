import { describe, expect, it } from "vitest"
import {
  appendProfileToDraft,
  ensureIdentitySeed,
  profileSnippet,
  randomIdentitySeed,
} from "./profile"
import { fieldsFromPreset } from "./presets/catalog"
import { pixel7 } from "./presets/pixel7"

describe("profile candidates", () => {
  it("retains exact multi-user package keys and escapes TOML values", () => {
    const content = profileSnippet('my "phone"', "com.example.app@0\ncom.example.app@999", {
      model: 'A"\nB',
      brand: "",
    })
    expect(content).toContain(String.raw`[templates."my \"phone\""]`)
    expect(content).toContain('["com.example.app@0","com.example.app@999"]')
    expect(content).toContain('model = "A\\"\\nB"')
    expect(content).not.toContain("brand =")
  })
  it("creates whole direct records rather than implicit template inheritance", () => {
    const content = profileSnippet("", "com.example.a,com.example.b@0", { model: "Phone" })
    expect(content.match(/\[\[apps\]\]/g)).toHaveLength(2)
    expect(content.match(/model = "Phone"/g)).toHaveLength(2)
  })
  it("requires explicit targets and device fields", () => {
    expect(() => profileSnippet("", "", { model: "Phone" })).toThrow()
    expect(() => profileSnippet("", "com.example.a", { model: "" })).toThrow()
  })
  it("marks random identity and seeds the configuration only once", () => {
    const content = profileSnippet(
      "",
      "com.example.a",
      { model: "Pixel 7" },
      {
        randomDeviceId: true,
      },
    )
    expect(content).toContain("random_device_id = true")
    const seed = "ab".repeat(32)
    const seeded = ensureIdentitySeed(content, seed)
    expect(seeded.startsWith(`[identity]\nseed = "${seed}"`)).toBe(true)
    expect(ensureIdentitySeed(seeded, "cd".repeat(32))).toBe(seeded)
    expect(ensureIdentitySeed("[identity]\n", "ef".repeat(32))).toBe(
      `[identity]\nseed = "${"ef".repeat(32)}"\n`,
    )
    expect(ensureIdentitySeed("[identity]", "ef".repeat(32))).toBe(
      `[identity]\nseed = "${"ef".repeat(32)}"\n`,
    )
    expect(randomIdentitySeed()).toMatch(/^[0-9a-f]{64}$/)
  })
  it("starts new profiles from the built-in Pixel 7 identity", () => {
    expect(pixel7.fields.device).toBe("panther")
    expect(pixel7.fields.model).toBe("Pixel 7")
    expect(pixel7.fields.fingerprint).toContain("/panther/panther:17/")
  })
  it("carries the Pixel 7 hardware, SoC and build fields", () => {
    const content = profileSnippet("", "com.example.app", fieldsFromPreset(pixel7), {
      extra: pixel7.extra,
      customProperties: pixel7.customProperties,
    })
    expect(content).toContain('hardware = "panther"')
    expect(content).toContain('board = "panther"')
    expect(content).toContain('soc_manufacturer = "Google"')
    expect(content).toContain('soc_model = "GS201"')
    expect(content).toContain('security_patch = "2026-11-05"')
    expect(content).toContain("sdk_int = 37")
    expect(content).toContain('custom_props = { "ro.board.platform" = "gs201" }')
  })
  it("strips conflicting empty root apps = [] and empty [apps] when appending [[apps]]", () => {
    const legacy = [
      "debug = false",
      "default_force_denylist_unmount = false",
      "apps = [] # left by serializer",
      "",
      "[templates.phone]",
      'packages = ["com.example.one"]',
      'model = "Pixel 9"',
      "",
    ].join("\n")
    const snippet = profileSnippet("", "com.example.two", { model: "Pixel 7" })
    const merged = appendProfileToDraft(legacy, snippet)
    expect(merged).not.toMatch(/^apps\s*=/m)
    expect(merged).toContain("debug = false")
    expect(merged).toContain("[templates.phone]")
    expect(merged).toContain("[[apps]]")
    expect(merged).toContain('package = "com.example.two"')

    const multilineEmpty = "debug = false\napps = [\n  # none\n]\n\n[templates]\n"
    expect(appendProfileToDraft(multilineEmpty, snippet)).not.toMatch(/^apps\s*=/m)

    const emptyTable = "debug = false\n\n[apps]\n\n[templates]\n"
    const mergedTable = appendProfileToDraft(emptyTable, snippet)
    expect(mergedTable).not.toMatch(/^\[apps\]$/m)
    expect(mergedTable).toContain("[[apps]]")
  })
  it("escapes DEL and control characters so generated TOML stays parseable", () => {
    const content = profileSnippet("", "com.example.app", { model: "A\u007fB\u0001C" })
    expect(content).toContain('model = "A\\u007fB\\u0001C"')
  })
  it("recognizes spaced and quoted headers in the draft and snippet", () => {
    const snippet = profileSnippet("", "com.example.two", { model: "Pixel 7" })
    const spaced = 'debug = false\n"apps" = []\n\n[ templates ]\n'
    const merged = appendProfileToDraft(spaced, snippet)
    expect(merged).not.toMatch(/"apps"\s*=/)
    expect(merged).toContain("[[apps]]")
    const withSeed = appendProfileToDraft(
      "[ identity ]\nspoof_vulkan = false\n",
      profileSnippet("", "com.example.two", { model: "P" }, { randomDeviceId: true }),
      "cd".repeat(32),
    )
    expect(withSeed.match(/\[ ?identity ?\]/g)).toHaveLength(1)
    expect(withSeed).toContain('seed = "' + "cd".repeat(32) + '"')
  })
  it("keeps blank lines elsewhere in the draft untouched when stripping", () => {
    const draft = 'debug = false\napps = []\n\n\n[templates.a]\npackages = ["x.y"]\n'
    const snippet = profileSnippet("", "com.example.two", { model: "P" })
    const merged = appendProfileToDraft(draft, snippet)
    expect(merged).toContain('packages = ["x.y"]')
    expect(merged.startsWith("debug = false\n")).toBe(true)
  })
  it("renames a template whose name already exists instead of producing duplicate keys", () => {
    const first = appendProfileToDraft("", profileSnippet("Pixel", "com.a.b", { model: "P" }))
    const second = appendProfileToDraft(first, profileSnippet("Pixel", "com.c.d", { model: "P" }))
    const third = appendProfileToDraft(second, profileSnippet("Pixel", "com.e.f", { model: "P" }))
    expect(third).toContain('[templates."Pixel"]')
    expect(third).toContain('[templates."Pixel 2"]')
    expect(third).toContain('[templates."Pixel 3"]')
  })
  it("drops an invalid empty [apps] table even when appending only a template", () => {
    const merged = appendProfileToDraft(
      "[apps]\n",
      profileSnippet("Pixel", "com.a.b", { model: "P" }),
    )
    expect(merged).not.toMatch(/^\[apps\]$/m)
    expect(merged).toContain('[templates."Pixel"]')
  })
  it("preserves non-empty apps arrays and table-scoped apps = [] declarations", () => {
    const snippet = profileSnippet("", "com.example.two", { model: "Pixel 7" })
    const tableScoped = "[templates]\napps = []\n"
    expect(appendProfileToDraft(tableScoped, snippet)).toContain("[templates]\napps = []")

    const nonEmptyInline = 'apps = [{ package = "com.example.one", model = "M" }]\n'
    expect(appendProfileToDraft(nonEmptyInline, snippet)).toContain(
      'apps = [{ package = "com.example.one", model = "M" }]',
    )
  })
  it("strips root templates = {} when appending a template profile", () => {
    const base = "debug = false\ntemplates = {}\n"
    const snippet = profileSnippet("Pixel", "com.example.app", { model: "Pixel 7" })
    const merged = appendProfileToDraft(base, snippet)
    expect(merged).not.toMatch(/^templates\s*=/m)
    expect(merged).toContain('[templates."Pixel"]')
  })
  it("inserts [identity] after root-level settings and populates seed into existing seedless [identity]", () => {
    const seed = "ab".repeat(32)
    const base = "debug = false\ndefault_force_denylist_unmount = false\n\n[templates]\n"
    const snippet = profileSnippet(
      "",
      "com.example.app",
      { model: "Pixel 7" },
      { randomDeviceId: true },
    )
    const merged = appendProfileToDraft(base, snippet, seed)
    expect(merged.indexOf("debug = false")).toBeLessThan(merged.indexOf("[identity]"))
    expect(merged.indexOf("default_force_denylist_unmount = false")).toBeLessThan(
      merged.indexOf("[identity]"),
    )
    expect(merged.indexOf("[identity]")).toBeLessThan(merged.indexOf("[templates]"))
    expect(merged).toContain(`seed = "${seed}"`)

    const seedless = "debug = false\n\n[identity]\nspoof_vulkan = false\n\n[templates]\n"
    const withSeed = appendProfileToDraft(seedless, snippet, seed)
    expect(withSeed).toContain(`[identity]\nseed = "${seed}"\nspoof_vulkan = false`)

    const noTrailingNewline = '[[apps]]\npackage = "com.example.one"\nmodel = "M"'
    const joined = appendProfileToDraft(noTrailingNewline, snippet, seed)
    expect(joined).not.toMatch(/"M"\[/)
    expect(joined).toContain('model = "M"\n')
  })
})
