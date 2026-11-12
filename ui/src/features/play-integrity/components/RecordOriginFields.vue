<script setup lang="ts">
import { Field, FieldLabel } from "@/components/ui/field"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import type { RecordOrigin } from "../library-api"
import { useIntegrityI18n } from "../i18n"

defineProps<{ prefix: string; store?: boolean }>()
const origin = defineModel<RecordOrigin>({ required: true })
const { t } = useIntegrityI18n()
const fields = ["target", "profile_type", "optional_labels"] as const
const values = {
  target: ["unknown", "local", "other"],
  profile_type: ["unknown", "personal", "work", "secondary", "private"],
  optional_labels: ["unknown", "both", "basic", "strong", "neither"],
} as const

function update<K extends keyof RecordOrigin>(key: K, value: RecordOrigin[K]) {
  origin.value = { ...origin.value, [key]: value }
}
</script>

<template>
  <div class="grid gap-4 sm:grid-cols-2">
    <Field v-for="key in fields.filter((name) => !store || name !== 'optional_labels')" :key="key">
      <FieldLabel :for="`${prefix}-${key}`">{{ t(`evidence.origin.${key}`) }}</FieldLabel>
      <Select
        :model-value="origin[key]"
        @update:model-value="(value) => update(key, value as RecordOrigin[typeof key])"
      >
        <SelectTrigger :id="`${prefix}-${key}`" class="w-full"><SelectValue /></SelectTrigger>
        <SelectContent>
          <SelectItem v-for="value in values[key]" :key="value" :value="value">
            {{ t(value === "unknown" ? "history.contextUnknown" : `evidence.values.${value}`) }}
          </SelectItem>
        </SelectContent>
      </Select>
    </Field>
  </div>
</template>
