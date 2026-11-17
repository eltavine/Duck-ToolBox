import type { TestRecord } from "./library-api"
import {
  recordFailure,
  recordProvider,
  recordReport,
  recordSavedAtMs,
  recordSource,
} from "./record-presentation"

export function diagnosticExport(record: TestRecord) {
  const request = record.request
  const failed = recordFailure(record) !== null
  const [basic, device, strong] = failed
    ? (["unknown", "unknown", "unknown"] as const)
    : record.results
  return {
    schema_version: 1,
    source: recordSource(record),
    user_reported: true,
    verdict_verified: false,
    target: record.target ?? "unknown",
    profile_type: record.profile_type ?? "unknown",
    optional_labels: record.optional_labels ?? "unknown",
    saved_at_ms: recordSavedAtMs(record),
    request: request
      ? {
          mode: request.mode,
          provider: recordProvider(record),
          timestamp_ms: request.timestamp_ms ?? null,
          api_error: request.api_error ?? null,
          http_status: request.http_status ?? null,
          failure_stage: request.failure_stage ?? "unknown",
        }
      : null,
    results: { basic, device, strong },
    report: recordReport(record),
  }
}
