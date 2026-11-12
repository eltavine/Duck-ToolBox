import type { RequestContext, TestRecord } from "./library-api"

export function recordSource(record: TestRecord) {
  return record.source ?? (record.report ? "decoded" : "manual")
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

export function optionalLabelReason(
  record: TestRecord,
): "unlicensed" | "notRequested" | "eligibilityUnknown" | null {
  const report = record.report
  if (!report || report.testing_response === true || recordFailure(record)) return null
  const missingBasic = !report.labels.includes("MEETS_BASIC_INTEGRITY")
  const missingStrong = !report.labels.includes("MEETS_STRONG_INTEGRITY")
  if (!missingBasic && !missingStrong) return null
  if (report.sdk != null && report.sdk >= 33 && report.licensing === "UNLICENSED")
    return "unlicensed"
  if (
    record.optional_labels === "neither" ||
    (record.optional_labels === "basic" && missingStrong) ||
    (record.optional_labels === "strong" && missingBasic)
  )
    return "notRequested"
  if (
    record.optional_labels == null ||
    record.optional_labels === "unknown" ||
    report.sdk == null ||
    (report.sdk >= 33 && report.licensing !== "LICENSED")
  )
    return "eligibilityUnknown"
  return null
}
