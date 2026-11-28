import { mount } from "@vue/test-utils"
import { describe, expect, it, vi } from "vitest"
import DeviceEvidence from "./DeviceEvidence.vue"
import type { DeviceEvidence as DeviceEvidenceData } from "../library-api"

vi.mock("../i18n", () => ({ useIntegrityI18n: () => ({ t: (key: string) => key }) }))

const baseEvidence: DeviceEvidenceData = {
  system_sdk: 36,
  product_first_api: 34,
  board_first_api: 34,
  vendor_api_level: 202504,
  tee_rkp_only: "false",
  strongbox_rkp_only: "0",
  kernel_verified_boot: "green",
  kernel_lock: "locked",
  property_verified_boot: "green",
  property_lock: "locked",
  system_patch: "2026-10-05",
  vendor_patch: "2026-10-05",
  boot_patch: "2026-10-05",
}

describe("DeviceEvidence", () => {
  it("shows RKP-only notice only when TEE or StrongBox reports rkp_only enabled", () => {
    const disabled = mount(DeviceEvidence, { props: { evidence: baseEvidence } })
    expect(disabled.text()).not.toContain("evidence.rkpOnlyNotice")
    expect(disabled.text()).toContain("202504")

    const teeEnabled = mount(DeviceEvidence, {
      props: { evidence: { ...baseEvidence, tee_rkp_only: "true" } },
    })
    expect(teeEnabled.text()).toContain("evidence.rkpOnlyNotice")

    const strongboxEnabled = mount(DeviceEvidence, {
      props: { evidence: { ...baseEvidence, strongbox_rkp_only: "1" } },
    })
    expect(strongboxEnabled.text()).toContain("evidence.rkpOnlyNotice")
  })

  it("handles legacy saved records without RKP or vendor API fields cleanly", () => {
    const {
      vendor_api_level: _v,
      tee_rkp_only: _t,
      strongbox_rkp_only: _s,
      ...legacy
    } = baseEvidence
    const wrapper = mount(DeviceEvidence, { props: { evidence: legacy } })
    expect(wrapper.text()).not.toContain("evidence.rkpOnlyNotice")
    expect(wrapper.text()).toContain("history.contextUnknown")
  })
})
