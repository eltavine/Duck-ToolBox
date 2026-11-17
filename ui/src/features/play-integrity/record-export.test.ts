import { describe, expect, it } from "vitest"
import type { TestRecord } from "./library-api"
import { diagnosticExport } from "./record-export"

const record: TestRecord = {
  id: "private-record-identifier",
  created: 1794211200,
  app: "example.app",
  version: "9876",
  note: "Private observation",
  results: ["pass", "omitted", "unknown"],
  revision: "private-config-revision",
  model: "Private model",
  fingerprint: "private-build-fingerprint",
  enabled: true,
  mode: "full",
  installation_source: "Private source",
}

describe("diagnosticExport", () => {
  it("exports legacy manual observations without adding request or report evidence", () => {
    expect(diagnosticExport(record)).toEqual({
      schema_version: 1,
      source: "manual",
      user_reported: true,
      verdict_verified: false,
      target: "unknown",
      profile_type: "unknown",
      optional_labels: "unknown",
      saved_at_ms: 1794211200000,
      request: null,
      results: { basic: "pass", device: "omitted", strong: "unknown" },
      report: null,
    })
  })

  it("drops unrecognized legacy strings and preserves absent test and label-state fields", () => {
    const exported = diagnosticExport({
      ...record,
      created: Number.MAX_VALUE,
      report: {
        labels: ["private-label", "MEETS_BASIC_INTEGRITY"],
        other_labels: 2,
        licensing: "private-license-value",
        recognition: "private-recognition-value",
        sdk: 1.5,
      },
    })
    expect(exported.source).toBe("decoded")
    expect(exported.saved_at_ms).toBeNull()
    expect(exported.report).toEqual({
      labels: ["MEETS_BASIC_INTEGRITY"],
      other_labels: 3,
      label_state: null,
      licensing: null,
      recognition: null,
      sdk: null,
      testing_response: null,
    })
  })

  it("reports failed requests without a verdict even if an old record has conflicting results", () => {
    const exported = diagnosticExport({
      ...record,
      request: { mode: "standard", provider: "reused", api_error: -19, failure_stage: "token" },
      report: {
        labels: ["MEETS_BASIC_INTEGRITY"],
        licensing: null,
        recognition: null,
        sdk: null,
      },
    })
    expect(exported.request).toEqual({
      mode: "standard",
      provider: "reused",
      timestamp_ms: null,
      api_error: -19,
      http_status: null,
      failure_stage: "token",
    })
    expect(exported.results).toEqual({ basic: "unknown", device: "unknown", strong: "unknown" })
    expect(exported.report).toBeNull()
  })

  it("keeps explicit false and zero values in a recognized report", () => {
    const exported = diagnosticExport({
      ...record,
      report: {
        labels: [],
        label_state: "empty",
        other_labels: 0,
        sdk: 36,
        licensing: "UNEVALUATED",
        recognition: "PLAY_RECOGNIZED",
        testing_response: false,
      },
    })
    expect(exported.report).toEqual({
      labels: [],
      label_state: "empty",
      other_labels: 0,
      sdk: 36,
      licensing: "UNEVALUATED",
      recognition: "PLAY_RECOGNIZED",
      testing_response: false,
    })
  })

  it.each(["classic", "unknown"] as const)(
    "leaves provider state unknown for a legacy %s request",
    (mode) => {
      const exported = diagnosticExport({ ...record, request: { mode, provider: "reused" } })
      expect(exported.request).toMatchObject({ mode, provider: "unknown" })
    },
  )
})
