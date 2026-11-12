<script setup lang="ts">
import { useQuery } from "@tanstack/vue-query"
import { Button } from "@/components/ui/button"
import { useRkpDeviceI18n } from "./i18n"
import { rkpDeviceApi } from "./api"

const { t } = useRkpDeviceI18n()
const status = useQuery({
  queryKey: ["rkp-device.status"],
  queryFn: rkpDeviceApi.status,
  enabled: false,
})
const instances = ["default", "strongbox"] as const
</script>

<template>
  <div class="space-y-2 text-sm">
    <Button variant="outline" :disabled="status.isFetching.value" @click="status.refetch()">{{
      t("status.reload")
    }}</Button>
    <p v-if="status.error.value" role="status">{{ t("status.unknown") }}</p>
    <template v-else-if="status.data.value">
      <p>
        {{ t("status.bridgeFiles") }} ·
        {{ t(status.data.value.v1_available ? "status.yes" : "status.no") }}
      </p>
      <dl v-for="instance in instances" :key="instance" class="grid grid-cols-2 gap-x-2">
        <dt>AIDL {{ instance }} · {{ t("status.halVersion") }}</dt>
        <dd>
          {{
            status.data.value.aidl_capabilities?.[instance].hardware_version ?? t("status.unknown")
          }}
        </dd>
        <dt>AIDL {{ instance }} · V1</dt>
        <dd>
          {{
            t(
              status.data.value.aidl_capabilities?.[instance].legacy_csr === true
                ? "status.yes"
                : status.data.value.aidl_capabilities?.[instance].legacy_csr === false
                  ? "status.removed"
                  : "status.unknown",
            )
          }}
        </dd>
        <dt>AIDL {{ instance }} · V2</dt>
        <dd>
          {{
            t(
              status.data.value.aidl_capabilities?.[instance].csr_v2 === true
                ? "status.yes"
                : "status.unknown",
            )
          }}
        </dd>
      </dl>
    </template>
  </div>
</template>
