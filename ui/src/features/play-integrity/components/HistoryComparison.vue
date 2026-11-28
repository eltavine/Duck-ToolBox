<script setup lang="ts">
import { computed, ref } from "vue"
import { Field, FieldLabel } from "@/components/ui/field"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { useIntegrityI18n } from "../i18n"
import type { TestRecord } from "../library-api"
import {
  recordFailure,
  recordProvider,
  recordReport,
  recordSavedAtMs,
  recordSource,
  reportLabelList,
} from "../record-presentation"
import SettingDetails from "./SettingDetails.vue"

const props = defineProps<{ records: TestRecord[]; locale: string }>()
const { t } = useIntegrityI18n()
const baselineId = ref("")
const selectedId = ref("")
const selected = computed(
  () => props.records.find((record) => record.id === selectedId.value) ?? props.records[0],
)
const baseline = computed(
  () =>
    props.records.find(
      (record) => record.id === baselineId.value && record.id !== selected.value?.id,
    ) ?? props.records.find((record) => record.id !== selected.value?.id),
)
const baselineReport = computed(() => (baseline.value ? recordReport(baseline.value) : null))
const selectedReport = computed(() => (selected.value ? recordReport(selected.value) : null))
function chooseRecord(side: "baseline" | "comparison", id: string) {
  if (side === "baseline") {
    if (id === selected.value?.id) selectedId.value = baseline.value?.id ?? ""
    baselineId.value = id
  } else {
    if (id === baseline.value?.id) baselineId.value = selected.value?.id ?? ""
    selectedId.value = id
  }
}
function describe(record: TestRecord) {
  const date = time(recordSavedAtMs(record))
  return `${record.app} · ${date} · ${record.revision.slice(0, 8)}`
}
const recordDescriptions = computed(() => {
  const entries = props.records.map((record) => [record.id, describe(record)] as const)
  const counts = new Map<string, number>()
  for (const [, description] of entries) counts.set(description, (counts.get(description) ?? 0) + 1)
  return new Map(
    entries.map(([id, description]) => [
      id,
      counts.get(description) === 1 ? description : `${description} · ${id.slice(-8)}`,
    ]),
  )
})
function readbacks(record: TestRecord) {
  return (
    record.environment?.processes
      ?.map((process) =>
        [
          process.process,
          process.observed_at
            ? new Date(process.observed_at * 1000).toLocaleString(props.locale)
            : null,
          process.revision?.slice(0, 8),
          `SDK ${process.sdk ?? "—"}`,
          process.first_api && `API ${process.first_api} (${t("inspection.directReadback")})`,
          process.first_api_callback &&
            `API ${process.first_api_callback} (${t("inspection.callbackReadback")})`,
          process.release,
          process.property_path ? t(`inspection.propertyPath.${process.property_path}`) : null,
          process.fingerprint,
        ]
          .filter(Boolean)
          .join(" · "),
      )
      .join("\n") || "—"
  )
}
function failureText(record: TestRecord) {
  const failure = recordFailure(record)
  return failure ? `${t(`evidence.stages.${failure.stage}`)} · ${failure.code}` : "—"
}
function time(ms?: number | null) {
  return ms == null ? "—" : new Date(ms).toLocaleString(props.locale)
}
const rows = computed(() => {
  const before = baseline.value
  const after = selected.value
  if (!before || !after) return []
  const fields: [
    string,
    (record: TestRecord, report: ReturnType<typeof recordReport>) => string,
  ][] = [
    [t("history.app"), (record) => [record.app, record.version].filter(Boolean).join(" ")],
    [t("evidence.source"), (record) => t(`evidence.sources.${recordSource(record)}`)],
    [t("history.requestTime"), (record) => time(record.request?.timestamp_ms)],
    [t("evidence.savedTime"), (record) => time(recordSavedAtMs(record))],
    [
      t("evidence.snapshotTime"),
      (record) =>
        time(
          record.environment?.captured_at == null
            ? undefined
            : record.environment.captured_at * 1000,
        ),
    ],
    [
      t("history.requestMode"),
      (record) =>
        ({ classic: "Classic", standard: "Standard", unknown: t("history.contextUnknown") })[
          record.request?.mode ?? "unknown"
        ],
    ],
    [
      t("history.providerState"),
      (record) => {
        const provider = recordProvider(record)
        return provider === "unknown" ? "—" : t(`history.provider.${provider}`)
      },
    ],
    [t("history.installationSource"), (record) => record.installation_source || "—"],
    ...(["target", "profile_type", "optional_labels"] as const).map(
      (key): [string, (record: TestRecord) => string] => [
        t(`evidence.origin.${key}`),
        (record) =>
          record[key] && record[key] !== "unknown"
            ? t(`evidence.values.${record[key]}`)
            : t("history.contextUnknown"),
      ],
    ),
    ...["Basic", "Device", "Strong"].map(
      (label, index): [string, (record: TestRecord) => string] => [
        label,
        (record) =>
          recordFailure(record)
            ? t("evidence.noVerdict")
            : t(`history.${record.results[index] ?? "unknown"}`),
      ],
    ),
    [t("evidence.stage"), failureText],
    [
      t("evidence.labelField"),
      (_, report) => {
        if (!report) return "—"
        const labels = reportLabelList(report, t("history.contextUnknown"))
        if (report.label_state) labels.unshift(t(`evidence.labels.${report.label_state}`))
        return labels.join(" · ") || "—"
      },
    ],
    [
      t("evidence.testResponse"),
      (_, report) =>
        report?.testing_response == null
          ? "—"
          : t(report.testing_response ? "evidence.yes" : "evidence.no"),
    ],
    [t("evidence.licensing"), (_, report) => report?.licensing ?? "—"],
    [t("evidence.recognition"), (_, report) => report?.recognition ?? "—"],
    [t("evidence.responseSdk"), (_, report) => String(report?.sdk ?? "—")],
    [t("history.configRevision"), (record) => record.revision],
    [t("editing.FINGERPRINT"), (record) => record.fingerprint || "—"],
    [t("evidence.device.system_sdk"), (record) => String(record.environment?.system_sdk ?? "—")],
    ["GMS", (record) => record.environment?.gms_version ?? "—"],
    ["Play Store", (record) => record.environment?.store_version ?? "—"],
    [t("history.processReadbacks"), readbacks],
    ...(
      [
        "product_first_api",
        "board_first_api",
        "vendor_api_level",
        "tee_rkp_only",
        "strongbox_rkp_only",
        "kernel_verified_boot",
        "kernel_lock",
        "property_verified_boot",
        "property_lock",
        "system_patch",
        "vendor_patch",
        "boot_patch",
      ] as const
    ).map((key): [string, (record: TestRecord) => string] => [
      t(`evidence.device.${key}`),
      (record) => String(record.environment?.device?.[key] ?? "—"),
    ]),
  ]
  return fields.map(([label, field]) => ({
    label,
    before: field(before, baselineReport.value),
    after: field(after, selectedReport.value),
  }))
})
const contextDiffers = computed(() => {
  const before = baseline.value
  const after = selected.value
  if (!before || !after) return false
  const beforeReport = baselineReport.value
  const afterReport = selectedReport.value
  return (
    before.app !== after.app ||
    before.version !== after.version ||
    before.installation_source !== after.installation_source ||
    recordSource(before) !== recordSource(after) ||
    (before.request?.mode ?? "unknown") !== (after.request?.mode ?? "unknown") ||
    recordProvider(before) !== recordProvider(after) ||
    (before.target ?? "unknown") !== (after.target ?? "unknown") ||
    (before.profile_type ?? "unknown") !== (after.profile_type ?? "unknown") ||
    (before.optional_labels ?? "unknown") !== (after.optional_labels ?? "unknown") ||
    (beforeReport?.sdk ?? null) !== (afterReport?.sdk ?? null) ||
    (beforeReport?.licensing ?? null) !== (afterReport?.licensing ?? null) ||
    (beforeReport?.recognition ?? null) !== (afterReport?.recognition ?? null) ||
    (beforeReport?.testing_response ?? null) !== (afterReport?.testing_response ?? null)
  )
})
</script>

<template>
  <SettingDetails :title="t('history.compare')">
    <div class="grid min-w-0 gap-3 sm:grid-cols-2">
      <Field class="min-w-0">
        <FieldLabel for="pif-history-baseline">{{ t("history.baseline") }}</FieldLabel>
        <Select
          :model-value="baseline?.id"
          @update:model-value="chooseRecord('baseline', String($event))"
        >
          <SelectTrigger id="pif-history-baseline" class="w-full"><SelectValue /></SelectTrigger>
          <SelectContent>
            <SelectItem v-for="record in records" :key="record.id" :value="record.id">
              {{ recordDescriptions.get(record.id) }}
            </SelectItem>
          </SelectContent>
        </Select>
      </Field>
      <Field class="min-w-0">
        <FieldLabel for="pif-history-selected">{{ t("history.comparison") }}</FieldLabel>
        <Select
          :model-value="selected?.id"
          @update:model-value="chooseRecord('comparison', String($event))"
        >
          <SelectTrigger id="pif-history-selected" class="w-full"><SelectValue /></SelectTrigger>
          <SelectContent>
            <SelectItem v-for="record in records" :key="record.id" :value="record.id">
              {{ recordDescriptions.get(record.id) }}
            </SelectItem>
          </SelectContent>
        </Select>
      </Field>
    </div>
    <p v-if="rows.length" class="text-muted-foreground mt-3 text-sm">
      {{ t(contextDiffers ? "evidence.contextDiffers" : "evidence.requestEnvironmentUnknown") }}
    </p>
    <table v-if="rows.length" class="mt-3 w-full table-fixed text-sm">
      <thead class="sr-only">
        <tr>
          <th scope="col">{{ t("history.context") }}</th>
          <th scope="col">{{ t("history.baseline") }}</th>
          <th scope="col">{{ t("history.comparison") }}</th>
        </tr>
      </thead>
      <tbody>
        <tr
          v-for="row in rows"
          :key="row.label"
          class="border-t align-top"
          :class="{ 'bg-muted/40': row.before !== row.after }"
        >
          <th scope="row" class="w-1/4 p-2 text-start break-words">{{ row.label }}</th>
          <td class="p-2 break-all whitespace-pre-line">{{ row.before }}</td>
          <td class="p-2 break-all whitespace-pre-line">{{ row.after }}</td>
        </tr>
      </tbody>
    </table>
  </SettingDetails>
</template>
