import { describe, expect, it } from "vitest"
import {
  OVERRIDE_KEYS,
  defaultIdentityState,
  generateOverrideValue,
  listProfilesFromToml,
  luhnCheckDigit,
  parseIdentityFromToml,
  setProfileRandomDeviceId,
  writeIdentityToToml,
} from "./identity-toml"

describe("identity TOML helpers and generators", () => {
  it("round-trips [identity] options, surface switches, and [identity.overrides] without touching profiles", () => {
    const base = `[templates."Pixel 9"]\npackages = ["com.example.a"]\nmodel = "Pixel 9"\nrandom_device_id = true\n`
    const state = defaultIdentityState()
    state.seed = "11".repeat(32)
    state.tac = "35998877"
    state.mcc_mnc = "46000"
    state.webview_full_version = "142.0.7400.12"
    state.surfaces.spoof_vulkan = false
    state.overrides.serial = "CUSTOM12345678"
    state.overrides.mac = "02:aa:bb:cc:dd:ee"

    const written = writeIdentityToToml(base, state)
    expect(written).toContain('[templates."Pixel 9"]')
    expect(written).toContain("[identity]")
    expect(written).toContain("spoof_vulkan = false")
    expect(written).not.toContain("spoof_eid")
    expect(written).toContain("[identity.overrides]")

    const parsed = parseIdentityFromToml(written)
    expect(parsed).toEqual(state)

    // Clearing overrides drops the [identity.overrides] header cleanly.
    state.overrides.serial = ""
    state.overrides.mac = ""
    const stripped = writeIdentityToToml(written, state)
    expect(stripped).not.toContain("[identity.overrides]")
    expect(parseIdentityFromToml(stripped).seed).toBe("11".repeat(32))
  })

  it("lists templates and direct apps and toggles random_device_id while seeding once", () => {
    const toml = `[templates.gaming]\npackages = ["com.game.one", "com.game.two"]\nmodel = "ROG"\n\n[[apps]]\npackage = "com.bank.app@0"\nmodel = "Pixel 7"\nrandom_device_id = true\n`
    const profiles = listProfilesFromToml(toml)
    expect(profiles).toHaveLength(2)
    expect(profiles[0]).toMatchObject({
      kind: "template",
      name: "gaming",
      packages: ["com.game.one", "com.game.two"],
      randomDeviceId: false,
    })
    expect(profiles[1]).toMatchObject({
      kind: "app",
      name: "com.bank.app@0",
      randomDeviceId: true,
    })

    const enabled = setProfileRandomDeviceId(toml, profiles[0]!.id, true)
    expect(enabled).toContain("[identity]")
    expect(listProfilesFromToml(enabled)[0]!.randomDeviceId).toBe(true)

    const disabled = setProfileRandomDeviceId(enabled, listProfilesFromToml(enabled)[1]!.id, false)
    expect(listProfilesFromToml(disabled)[1]!.randomDeviceId).toBe(false)
  })

  it("parses multi-line packages arrays and preserves spaces while editing webview_user_agent", () => {
    const multiline = `[templates.multi]\npackages = [\n  "com.example.one",\n  "com.example.two@999",\n]\nmodel = "Pixel 9"\n`
    const profiles = listProfilesFromToml(multiline)
    expect(profiles[0]!.packages).toEqual(["com.example.one", "com.example.two@999"])

    const state = defaultIdentityState()
    state.overrides.webview_user_agent = "Mozilla/5.0 (Linux; Android 17) "
    const written = writeIdentityToToml(multiline, state)
    expect(parseIdentityFromToml(written).overrides.webview_user_agent).toBe(
      "Mozilla/5.0 (Linux; Android 17) ",
    )
  })

  it("keeps root-level keys above [identity] when enabling random_device_id and removes empty identity = {}", () => {
    const base =
      'debug = false\ndefault_force_denylist_unmount = false\nidentity = {}\n\n[[apps]]\npackage = "com.example.app"\nmodel = "Pixel 7"\n'
    const profiles = listProfilesFromToml(base)
    const enabled = setProfileRandomDeviceId(base, profiles[0]!.id, true)
    expect(enabled).not.toMatch(/^identity\s*=/m)
    expect(enabled.indexOf("debug = false")).toBeLessThan(enabled.indexOf("[identity]"))
    expect(enabled.indexOf("default_force_denylist_unmount = false")).toBeLessThan(
      enabled.indexOf("[identity]"),
    )
    expect(enabled.indexOf("[identity]")).toBeLessThan(enabled.indexOf("[[apps]]"))

    const state = defaultIdentityState()
    state.seed = "11".repeat(32)
    const written = writeIdentityToToml(base, state)
    expect(written).not.toMatch(/^identity\s*=/m)
    expect(written).toContain("[identity]")
  })

  it("parses headers with whitespace, quoted keys and nested sub-tables correctly", () => {
    const toml = [
      "[ identity ]",
      'seed = "' + "ab".repeat(32) + '"',
      "",
      '[ templates . "My Phone" ]',
      'packages = ["com.a"]',
      'model = "X"',
      "",
      '[templates."My Phone".custom_props]',
      '"ro.x" = "1"',
      "",
      "[[ apps ]]",
      'package = "com.b"',
      "",
    ].join("\n")
    expect(parseIdentityFromToml(toml).seed).toBe("ab".repeat(32))
    const profiles = listProfilesFromToml(toml)
    expect(profiles.map((p) => [p.kind, p.name])).toEqual([
      ["template", "My Phone"],
      ["app", "com.b"],
    ])
  })

  it("does not treat lines inside multi-line strings or arrays as headers", () => {
    const toml = [
      "[[apps]]",
      'package = "com.a"',
      'custom_props = { note = "x" }',
      'model = """',
      "[[apps]]",
      "[identity]",
      '"""',
      "",
    ].join("\n")
    const profiles = listProfilesFromToml(toml)
    expect(profiles).toHaveLength(1)
    expect(profiles[0]!.packages).toEqual(["com.a"])
    expect(parseIdentityFromToml(toml).seed).toBe("")
  })

  it("generates platform-valid values for every override field", () => {
    const validators: Record<(typeof OVERRIDE_KEYS)[number], (v: string) => boolean> = {
      serial: (v) => /^[0-9][A-HJ-NP-Z0-9]{13}$/.test(v),
      imei: (v) => /^35998877\d{7}$/.test(v) && luhnCheckDigit(v.slice(0, 14)) === Number(v[14]),
      imei2: (v) => /^35998877\d{7}$/.test(v) && luhnCheckDigit(v.slice(0, 14)) === Number(v[14]),
      meid: (v) => /^[0-9A-F]{14}$/.test(v),
      meid2: (v) => /^[0-9A-F]{14}$/.test(v),
      imsi: (v) => /^46000\d{10}$/.test(v),
      imsi2: (v) => /^46000\d{10}$/.test(v),
      iccid: (v) => /^89\d{18}$/.test(v) && luhnCheckDigit(v.slice(0, 19)) === Number(v[19]),
      iccid2: (v) => /^89\d{18}$/.test(v) && luhnCheckDigit(v.slice(0, 19)) === Number(v[19]),
      eid: (v) => /^\d{32}$/.test(v),
      mac: (v) =>
        /^[0-9a-f]{2}(:[0-9a-f]{2}){5}$/.test(v) && (parseInt(v.slice(0, 2), 16) & 0x03) === 0x02,
      bluetooth_mac: (v) =>
        /^[0-9a-f]{2}(:[0-9a-f]{2}){5}$/.test(v) && (parseInt(v.slice(0, 2), 16) & 0x03) === 0x02,
      media_drm: (v) => /^[0-9a-f]{64}$/.test(v),
      advertising_id: (v) =>
        /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(v),
      appset_id: (v) =>
        /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(v),
      firebase_id: (v) => /^[A-Za-z0-9_-]{22}$/.test(v),
      webview_user_agent: (v) => v.includes("Chrome/142.0.1.2"),
      vulkan_device_uuid: (v) => /^[0-9a-f]{32}$/.test(v),
      vulkan_driver_uuid: (v) => /^[0-9a-f]{32}$/.test(v),
      vulkan_pipeline_uuid: (v) => /^[0-9a-f]{32}$/.test(v),
    }
    for (const key of OVERRIDE_KEYS) {
      const value = generateOverrideValue(key, {
        tac: "35998877",
        mccMnc: "46000",
        webviewVersion: "142.0.1.2",
      })
      expect(validators[key](value), `${key}: ${value}`).toBe(true)
    }
  })
})
