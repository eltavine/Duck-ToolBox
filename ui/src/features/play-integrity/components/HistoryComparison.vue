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
  const date = new Date(record.created * 1000).toLocaleString(props.locale)
  return `${record.app} · ${date} · ${record.revision.slice(0, 8)}`
}
function readbacks(record: TestRecord) {
  return (
    record.environment?.processes
      ?.map((process) =>
        [
          process.process,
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
const rows = computed(() => {
  const before = baseline.value
  const after = selected.value
  if (!before || !after) return []
  const fields: [string, (record: TestRecord) => string][] = [
    [t("history.app"), (record) => [record.app, record.version].filter(Boolean).join(" ")],
    ...["Basic", "Device", "Strong"].map(
      (label, index): [string, (record: TestRecord) => string] => [
        label,
        (record) => t(`history.${record.results[index] ?? "unknown"}`),
      ],
    ),
    [t("history.apiError"), (record) => String(record.request?.api_error ?? "—")],
    [t("history.configRevision"), (record) => record.revision],
    [t("editing.FINGERPRINT"), (record) => record.fingerprint || "—"],
    ["SDK", (record) => String(record.environment?.system_sdk ?? "—")],
    ["GMS", (record) => record.environment?.gms_version ?? "—"],
    ["Play Store", (record) => record.environment?.store_version ?? "—"],
    [t("history.processReadbacks"), readbacks],
  ]
  return fields.map(([label, field]) => ({ label, before: field(before), after: field(after) }))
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
              {{ describe(record) }}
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
              {{ describe(record) }}
            </SelectItem>
          </SelectContent>
        </Select>
      </Field>
    </div>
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
