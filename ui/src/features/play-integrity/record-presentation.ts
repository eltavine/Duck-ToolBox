import type { RequestContext, TestRecord } from "./library-api"

const deviceLabels = new Set([
  "MEETS_BASIC_INTEGRITY",
  "MEETS_DEVICE_INTEGRITY",
  "MEETS_STRONG_INTEGRITY",
  "MEETS_VIRTUAL_INTEGRITY",
  "UNKNOWN",
])
const licensing = new Set(["LICENSED", "UNLICENSED", "UNEVALUATED", "UNKNOWN"])
const recognition = new Set(["PLAY_RECOGNIZED", "UNRECOGNIZED_VERSION", "UNEVALUATED", "UNKNOWN"])

export function recordSource(record: TestRecord) {
  return record.source ?? (record.report ? "decoded" : "manual")
}

export function recordSavedAtMs(record: TestRecord) {
  const savedAtMs = Math.round(record.created * 1000)
  return savedAtMs > 0 && savedAtMs <= 253_402_300_799_999 ? savedAtMs : null
}

export function recordProvider(record: TestRecord): RequestContext["provider"] {
  return record.request?.mode === "standard" ? record.request.provider : "unknown"
}

export function recordFailure(record: TestRecord): {
  code: string
  stage: NonNullable<RequestContext["failure_stage"]>
  meaning?: "providerInvalid"
} | null {
  const request = record.request
  if (request?.http_status != null)
    return { code: `HTTP ${request.http_status}`, stage: request.failure_stage ?? "unknown" }
  if (request?.api_error == null) return null
  const providerInvalid = request.mode === "standard" && request.api_error === -19
  return {
    code: String(request.api_error),
    stage: request.failure_stage ?? "unknown",
    meaning: providerInvalid ? "providerInvalid" : undefined,
  }
}

export function recordReport(record: TestRecord) {
  const report = record.report
  if (!report || recordFailure(record)) return null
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

type Report = NonNullable<ReturnType<typeof recordReport>>

export function optionalLabelReason(
  report: Report,
  configured: TestRecord["optional_labels"],
): "unlicensed" | "notRequested" | "eligibilityUnknown" | null {
  if (report.testing_response === true) return null
  const missingBasic = !report.labels.includes("MEETS_BASIC_INTEGRITY")
  const missingStrong = !report.labels.includes("MEETS_STRONG_INTEGRITY")
  if (!missingBasic && !missingStrong) return null
  const omittedByConfig = {
    basic: configured === "strong" || configured === "neither",
    strong: configured === "basic" || configured === "neither",
  }
  const unlicensed = report.sdk != null && report.sdk >= 33 && report.licensing === "UNLICENSED"
  if (
    (!missingBasic && (unlicensed || omittedByConfig.basic)) ||
    (!missingStrong && (unlicensed || omittedByConfig.strong))
  )
    return "eligibilityUnknown"
  if (unlicensed) return "unlicensed"
  if ((missingBasic && omittedByConfig.basic) || (missingStrong && omittedByConfig.strong))
    return "notRequested"
  if (
    configured == null ||
    configured === "unknown" ||
    report.sdk == null ||
    (report.sdk >= 33 && report.licensing !== "LICENSED")
  )
    return "eligibilityUnknown"
  return null
}

export function reportLabelList(report: Report, unknown: string) {
  const labels = [...new Set(report.labels)].sort()
  if (report.other_labels) labels.push(`${unknown} (${report.other_labels})`)
  return labels
}
