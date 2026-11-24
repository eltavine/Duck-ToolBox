import { describe, expect, it } from "vitest"
import { ensureIdentitySeed, profileSnippet, randomIdentitySeed } from "./profile"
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
})
