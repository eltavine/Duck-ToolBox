<script setup lang="ts">
import type { DeviceEvidence } from "../library-api"
import { useIntegrityI18n } from "../i18n"

defineProps<{ evidence: DeviceEvidence }>()
const { t } = useIntegrityI18n()
const fields = [
  "system_sdk",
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
const isEnabled = (value: string | null | undefined) => value === "true" || value === "1"
</script>

<template>
  <dl class="grid grid-cols-2 gap-2 text-sm">
    <template v-for="field in fields" :key="field">
      <dt>{{ t(`evidence.device.${field}`) }}</dt>
      <dd dir="ltr" class="break-all">{{ evidence[field] ?? t("history.contextUnknown") }}</dd>
    </template>
  </dl>
  <p
    v-if="isEnabled(evidence.tee_rkp_only) || isEnabled(evidence.strongbox_rkp_only)"
    class="mt-2 text-sm"
    role="status"
  >
    {{ t("evidence.rkpOnlyNotice") }}
  </p>
  <p
    v-if="
      (evidence.kernel_lock &&
        evidence.property_lock &&
        evidence.kernel_lock !== evidence.property_lock) ||
      (evidence.kernel_verified_boot &&
        evidence.property_verified_boot &&
        evidence.kernel_verified_boot !== evidence.property_verified_boot)
    "
    class="mt-2 text-sm"
    role="status"
  >
    {{ t("evidence.bootMismatch") }}
  </p>
</template>
