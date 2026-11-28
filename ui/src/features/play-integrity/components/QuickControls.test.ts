import { mount } from "@vue/test-utils"
import { describe, expect, it, vi } from "vitest"
import { ref } from "vue"
import QuickControls from "./QuickControls.vue"

vi.mock("../i18n", () => ({ useIntegrityI18n: () => ({ t: (key: string) => key }) }))

function mountControls(initial: Record<string, string>) {
  const model = ref<Record<string, string>>({ ...initial })
  const wrapper = mount(QuickControls, {
    props: {
      modelValue: model.value,
      "onUpdate:modelValue": (next: Record<string, string>) => {
        model.value = next
        void wrapper.setProps({ modelValue: next })
      },
    },
  })
  return { wrapper, model }
}

describe("QuickControls Strong and compatibility presets", () => {
  it("preserves explicit spoofProvider when using the legacy three-overrides button", async () => {
    const { wrapper, model } = mountControls({
      fullInjection: "0",
      spoofProvider: "1",
      spoofVendingSdk: "1",
    })
    await wrapper
      .findAll("button")
      .find((b) => b.text() === "quick.all")!
      .trigger("click")
    expect(model.value).toMatchObject({
      fullInjection: "1",
      spoofBuild: "1",
      spoofProps: "1",
      spoofProvider: "1",
      spoofVendingBuild: "1",
      spoofVendingFinger: "0",
      spoofVendingSdk: "0",
    })
  })

  it("applies Strong Full, Strong Classic, Basic Provider and <A13 SDK presets to the draft", async () => {
    const { wrapper, model } = mountControls({ MODEL: "Pixel 6a", spoofProvider: "1" })
    const click = (label: string) =>
      wrapper
        .findAll("button")
        .find((b) => b.text() === label)!
        .trigger("click")

    await click("quick.preset.strongFull")
    expect(model.value).toMatchObject({
      MODEL: "Pixel 6a",
      fullInjection: "1",
      spoofBuild: "1",
      spoofProps: "1",
      spoofProvider: "0",
      spoofSignature: "0",
      spoofVendingBuild: "1",
      spoofVendingFinger: "0",
      spoofVendingSdk: "0",
    })

    await click("quick.preset.strongLegacy")
    expect(model.value).toMatchObject({
      fullInjection: "0",
      spoofBuild: "1",
      spoofProps: "1",
      spoofProvider: "0",
      spoofSignature: "0",
      spoofVendingBuild: "0",
      spoofVendingFinger: "1",
      spoofVendingSdk: "0",
    })

    await click("quick.preset.basicProvider")
    expect(model.value).toMatchObject({
      fullInjection: "0",
      spoofBuild: "1",
      spoofProps: "1",
      spoofProvider: "1",
      spoofSignature: "0",
      spoofVendingBuild: "0",
      spoofVendingFinger: "0",
      spoofVendingSdk: "0",
    })

    await click("quick.preset.legacySdk")
    expect(model.value).toMatchObject({
      spoofBuild: "1",
      spoofProps: "1",
      spoofProvider: "0",
      spoofSignature: "0",
      spoofVendingBuild: "0",
      spoofVendingFinger: "0",
      spoofVendingSdk: "1",
    })
  })
})
