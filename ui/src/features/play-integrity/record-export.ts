import type { TestRecord } from "./library-api"
import { recordFailure, recordSource } from "./record-presentation"

const deviceLabels = new Set([
  "MEETS_BASIC_INTEGRITY",
  "MEETS_DEVICE_INTEGRITY",
  "MEETS_STRONG_INTEGRITY",
  "MEETS_VIRTUAL_INTEGRITY",
  "UNKNOWN",
])
const licensing = new Set(["LICENSED", "UNLICENSED", "UNEVALUATED", "UNKNOWN"])
const recognition = new Set(["PLAY_RECOGNIZED", "UNRECOGNIZED_VERSION", "UNEVALUATED", "UNKNOWN"])

function reportFields(report: NonNullable<TestRecord["report"]>) {
  const labels = report.labels.filter((label) => deviceLabels.has(label))
  const dropped = report.labels.length - labels.length
  const sdk = report.sdk
  return {
    labels,
    other_labels:
      report.other_labels === undefined && dropped === 0
        ? null
        : (report.other_labels ?? 0) + dropped,
    label_state: report.label_state ?? null,
    sdk: sdk != null && Number.isInteger(sdk) && sdk > 0 && sdk <= 0xffffffff ? sdk : null,
    licensing:
      report.licensing !== null && licensing.has(report.licensing) ? report.licensing : null,
    recognition:
      report.recognition !== null && recognition.has(report.recognition)
        ? report.recognition
        : null,
    testing_response: report.testing_response ?? null,
  }
}

export function diagnosticExport(record: TestRecord) {
  const request = record.request
  const failed = recordFailure(record) !== null
  const [basic, device, strong] = failed
    ? (["unknown", "unknown", "unknown"] as const)
    : record.results
  const savedAtMs = Math.round(record.created * 1000)
  return {
    schema_version: 1,
    source: recordSource(record),
    user_reported: true,
    verdict_verified: false,
    target: record.target ?? "unknown",
    profile_type: record.profile_type ?? "unknown",
    optional_labels: record.optional_labels ?? "unknown",
    saved_at_ms: savedAtMs > 0 && savedAtMs <= 253_402_300_799_999 ? savedAtMs : null,
    request: request
      ? {
          mode: request.mode,
          provider: request.provider,
          timestamp_ms: request.timestamp_ms ?? null,
          api_error: request.api_error ?? null,
          http_status: request.http_status ?? null,
          failure_stage: request.failure_stage ?? "unknown",
        }
      : null,
    results: { basic, device, strong },
    report: !failed && record.report ? reportFields(record.report) : null,
  }
}
