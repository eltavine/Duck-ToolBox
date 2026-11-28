import { flushPromises, mount } from "@vue/test-utils"
import { beforeEach, describe, expect, it, vi } from "vitest"
import { fakerApi } from "../api"
import RandomIdPanel from "./RandomIdPanel.vue"

vi.mock("../i18n", () => ({ useFakerI18n: () => ({ t: (key: string) => key }) }))
vi.mock("../api", () => ({
  fakerApi: {
    identityPreview: vi.fn(),
  },
}))

describe("RandomIdPanel", () => {
  beforeEach(() => {
    vi.resetAllMocks()
  })

  it("rotates seed, updates fine-grained overrides, and computes derived preview", async () => {
    let draft =
      '[[apps]]\npackage = "com.example.app"\nmodel = "Pixel 9"\nrandom_device_id = true\n'
    vi.mocked(fakerApi.identityPreview).mockResolvedValue({
      has_seed: true,
      targets: [
        {
          package: "com.example.app",
          source: "app",
          random_device_id: true,
          model: "Pixel 9",
        },
      ],
      selected_target: "com.example.app",
      plan: {
        version: 1,
        profile: "pixel 9",
        package_name: "com.example.app",
        user_id: 0,
        ssaid_key: "11".repeat(32),
        serial: "CUSTOM12345678",
        imei: ["354449801234561", "354449806543214"],
        meid: ["A1B2C3D4E5F601", "A1B2C3D4E5F602"],
        imsi: ["310260123456789", "310260987654321"],
        iccid: ["89012601234567890127", "89012609876543210124"],
        media_drm: "ab".repeat(32),
        advertising_id: "11111111-2222-4333-8444-555555555555",
        appset_id: "66666666-7777-4888-9999-aaaaaaaaaaaa",
        tac: "35444980",
        firebase_id: "AbCdEfGhIjKlMnOpQrStUv",
        mac: "02:aa:bb:cc:dd:ee",
        bluetooth_mac: "02:11:22:33:44:55",
        vulkan_device_uuid: "12".repeat(16),
        vulkan_driver_uuid: "34".repeat(16),
        vulkan_pipeline_uuid: "56".repeat(16),
        webview_user_agent: "Mozilla/5.0",
        webview_model: "Pixel 9",
        webview_platform_version: "17.0.0",
        webview_full_version: "140.0.7339.207",
        media_store_generation: 42,
        eid: "89".repeat(16),
      },
      keymint: { serial: "CUSTOM12345678" },
      summary: { templates: [], targets: ["com.example.app"], warnings: [], global_effects: false },
    })

    const wrapper = mount(RandomIdPanel, {
      props: {
        draft,
        dirty: false,
        draftTooLarge: false,
        busy: false,
        formatError: (caught: unknown) => String(caught),
        "onUpdate:draft": (next: string) => {
          draft = next
          void wrapper.setProps({ draft: next, dirty: true })
        },
      },
    })
    await wrapper
      .findAll("button")
      .find((b) => b.text().includes("identity.rotateSeed"))!
      .trigger("click")
    await flushPromises()
    expect(draft).toMatch(/\[identity\]\nseed = "[0-9a-f]{64}"/)

    const serialInput = wrapper.find("#faker-override-serial")
    await serialInput.setValue("CUSTOM12345678")
    await flushPromises()
    expect(draft).toContain('[identity.overrides]\nserial = "CUSTOM12345678"')

    await wrapper
      .findAll("button")
      .find((b) => b.text().includes("identity.computePreview"))!
      .trigger("click")
    await flushPromises()
    expect(fakerApi.identityPreview).toHaveBeenCalledWith(draft, "com.example.app")
    expect(wrapper.text()).toContain("CUSTOM12345678")
    expect(wrapper.text()).toContain("identity.keymintExport")
  })

  it("discards stale derived preview responses when draft changes mid-flight", async () => {
    let resolvePending!: (value: Awaited<ReturnType<typeof fakerApi.identityPreview>>) => void
    const pending = new Promise<Awaited<ReturnType<typeof fakerApi.identityPreview>>>((resolve) => {
      resolvePending = resolve
    })
    vi.mocked(fakerApi.identityPreview).mockReturnValue(pending)

    const draft =
      '[identity]\nseed = "' +
      "11".repeat(32) +
      '"\n\n[[apps]]\npackage = "com.example.app"\nmodel = "Pixel 9"\nrandom_device_id = true\n'
    const wrapper = mount(RandomIdPanel, {
      props: {
        draft,
        dirty: false,
        draftTooLarge: false,
        busy: false,
        formatError: (caught: unknown) => String(caught),
      },
    })
    await wrapper
      .findAll("button")
      .find((b) => b.text().includes("identity.computePreview"))!
      .trigger("click")
    await wrapper.setProps({ draft: draft + "# edited\n", dirty: true })
    resolvePending({
      has_seed: true,
      targets: [],
      selected_target: "com.example.app",
      plan: null,
      keymint: null,
      summary: { templates: [], targets: [], warnings: [], global_effects: false },
    })
    await flushPromises()
    expect(wrapper.text()).not.toContain("identity.noSeedNotice")
  })
})
