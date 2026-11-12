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
  const configured = record.optional_labels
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
    record.optional_labels == null ||
    record.optional_labels === "unknown" ||
    report.sdk == null ||
    (report.sdk >= 33 && report.licensing !== "LICENSED")
  )
    return "eligibilityUnknown"
  return null
}

export function reportLabelList(report: NonNullable<TestRecord["report"]>, unknown: string) {
  const labels = [...new Set(report.labels)].sort()
  if (report.other_labels) labels.push(`${unknown} (${report.other_labels})`)
  return labels
}
