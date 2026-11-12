<script setup lang="ts">
import { computed } from "vue"
import { useQuery } from "@tanstack/vue-query"
import { useI18n } from "vue-i18n"
import { Button } from "@/components/ui/button"
import { bridge } from "@/core/bridge"
import { featureManifest } from "@/core/duckd"
import { availability, findFeature } from "@/core/features"
import { useRkpDeviceI18n } from "./i18n"
import { rkpDeviceApi } from "./api"

const { t } = useRkpDeviceI18n()
const { t: core } = useI18n()
const hostAvailable = bridge().available
const manifest = useQuery({
  queryKey: ["features"],
  queryFn: featureManifest,
  enabled: hostAvailable,
  staleTime: Number.POSITIVE_INFINITY,
})
const support = computed(() => {
  const feature = findFeature("rkp-device")
  return hostAvailable && feature ? availability(feature, manifest.data.value) : "unknown"
})
const status = useQuery({
  queryKey: ["rkp-device.status"],
  queryFn: rkpDeviceApi.status,
  enabled: false,
})
const instances = ["default", "strongbox"] as const
</script>

<template>
  <div class="space-y-2 text-sm">
    <p v-if="!hostAvailable" role="status">{{ core("core.home.noHost") }}</p>
    <p v-else-if="support === 'missing' || support === 'outdated'" role="status">
      {{ core(`core.home.${support}`) }}
    </p>
    <Button
      v-else-if="manifest.isError.value"
      variant="outline"
      :disabled="manifest.isFetching.value"
      @click="manifest.refetch()"
    >
      {{ core("core.actions.retry") }}
    </Button>
    <Button
      v-else
      variant="outline"
      :disabled="support !== 'available' || status.isFetching.value"
      @click="status.refetch()"
    >
      {{ manifest.isPending.value ? core("core.home.checking") : t("status.reload") }}
    </Button>
    <p v-if="support === 'available' && status.error.value" role="status">
      {{ t("status.unknown") }}
    </p>
    <template v-else-if="support === 'available' && status.data.value">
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
