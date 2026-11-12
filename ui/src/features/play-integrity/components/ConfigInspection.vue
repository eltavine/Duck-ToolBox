<script setup lang="ts">
import { useQuery, useQueryClient } from "@tanstack/vue-query"
import { Button } from "@/components/ui/button"
import QueryState from "@/core/components/QueryState.vue"
import SectionCard from "@/core/components/SectionCard.vue"
import { libraryApi } from "../library-api"
import { useIntegrityI18n } from "../i18n"
import SettingDetails from "./SettingDetails.vue"
import DeviceEvidence from "./DeviceEvidence.vue"
const { t } = useIntegrityI18n()
const client = useQueryClient()
const data = useQuery({ queryKey: ["play-integrity.inspection"], queryFn: libraryApi.inspect })
const directKeys = new Set([
  "ro.product.first_api_level",
  "ro.build.version.sdk",
  "ro.build.fingerprint",
  "ro.build.version.security_patch",
])
async function refresh() {
  await Promise.all([
    data.refetch(),
    client.invalidateQueries({ queryKey: ["play-integrity.config"] }),
  ])
}
</script>
<template>
  <SectionCard :title="t('inspection.title')" :description="t('inspection.help')">
    <Button variant="secondary" :disabled="data.isFetching.value" @click="refresh()">{{
      t("inspection.refresh")
    }}</Button>
    <QueryState :loading="data.isPending.value" :error="data.error.value" @retry="data.refetch()">
      <p
        v-if="data.data.value?.read_error"
        role="status"
        class="text-muted-foreground mt-3 text-sm"
      >
        {{ t("inspection.unavailable") }}
      </p>
      <p class="text-muted-foreground mt-3 text-sm">
        {{ t(data.data.value?.runtime_observed ? "inspection.observed" : "inspection.unobserved") }}
      </p>
      <p v-if="data.data.value?.runtime_error" role="status" class="mt-2 text-sm">
        {{ t("inspection.runtimeError") }}
      </p>
      <p v-if="data.data.value?.patch_property_mode" class="text-muted-foreground mt-2 text-sm">
        {{ t("editing.patchMode") }} ·
        {{ t(`editing.patchModes.${data.data.value.patch_property_mode}`) }}
      </p>
      <SettingDetails
        v-if="data.data.value?.device"
        :title="t('evidence.deviceTitle')"
        class="mt-3"
      >
        <DeviceEvidence :evidence="data.data.value.device" />
      </SettingDetails>
      <ul v-if="data.data.value?.targets.length" class="mt-3 space-y-2 text-sm">
        <li v-for="target in data.data.value.targets" :key="`${target.process}:${target.pid}`">
          <span dir="ltr" class="font-mono text-xs break-all">
            {{ target.process }}<template v-if="target.pid"> · PID {{ target.pid }}</template>
          </span>
          <p>{{ t(`inspection.targetState.${target.state}`) }}</p>
          <p
            v-if="target.state === 'stale_revision'"
            class="text-muted-foreground font-mono text-xs break-all"
          >
            {{ target.revision }}
          </p>
        </li>
      </ul>
      <div
        v-for="process in data.data.value?.processes"
        :key="process.pid"
        class="mt-3 rounded-xl border p-3 text-sm"
      >
        <p class="break-all font-mono text-xs">{{ process.process }} · PID {{ process.pid }}</p>
        <p v-if="process.observed_at" class="text-muted-foreground mt-1">
          {{ t("guide.checked") }}: {{ new Date(process.observed_at * 1000).toLocaleString() }}
        </p>
        <p class="text-muted-foreground mt-1">
          <template v-if="process.property_path">
            {{ t(`inspection.propertyPath.${process.property_path}`)
            }}<template v-if="process.private_requested"> · </template>
          </template>
          <template v-if="process.private_requested">
            {{
              t("inspection.private", {
                matched: process.private_matching,
                total: process.private_requested,
              })
            }}
          </template>
          <template v-else-if="!process.property_path">
            {{ t("inspection.hook") }}: {{ t(process.property_hook ? "on" : "off") }}
          </template>
        </p>
      </div>
      <SettingDetails :title="t('inspection.values')" class="mt-3">
        <dl class="flex flex-col gap-4">
          <div
            v-for="row in data.data.value?.rows"
            :key="row.field"
            class="rounded-xl border p-3 text-sm"
          >
            <dt dir="ltr" class="font-mono text-xs break-all">
              {{ row.field }} ↔ {{ row.property }}
            </dt>
            <dd class="mt-3 grid min-w-0 gap-3 sm:grid-cols-3">
              <div
                v-for="[label, value] in [
                  [t('inspection.system'), row.system],
                  [t('inspection.configuredBuild'), row.saved_build],
                  [t('inspection.configuredProperty'), row.saved_property],
                ]"
                :key="label ?? ''"
              >
                <p class="text-muted-foreground text-xs">{{ label }}</p>
                <p class="mt-1 font-mono break-all">{{ value || t("inspection.unknown") }}</p>
              </div>
            </dd>
            <dd
              v-for="process in data.data.value?.processes"
              :key="process.pid"
              class="mt-3 border-t pt-2"
            >
              <p class="text-muted-foreground break-all font-mono text-xs">
                {{ process.process }} · PID {{ process.pid }}
              </p>
              <p v-if="process.planned?.[row.field]" class="mt-1 break-all font-mono text-xs">
                {{ t("inspection.plannedBuild") }} · {{ process.planned[row.field] }}
              </p>
              <p
                v-if="row.field === 'SDK_INT' && process.planned?.sdk_ceiling"
                class="mt-1 break-all font-mono text-xs"
              >
                {{ t("inspection.sdkCeiling") }} · {{ process.planned.sdk_ceiling }}
              </p>
              <p v-if="process.planned?.[row.property]" class="mt-1 break-all font-mono text-xs">
                {{ t("inspection.plannedProperty") }} · {{ process.planned[row.property] }}
              </p>
              <p class="mt-1 break-all font-mono text-xs">
                {{ t("inspection.buildReadback") }} ·
                {{ process.build[row.field] || t("inspection.unknown") }}
              </p>
              <p class="mt-1 break-all font-mono text-xs">
                {{ t("inspection.callbackReadback") }} ·
                {{ process.properties[row.property] || t("inspection.unknown") }}
              </p>
              <p v-if="directKeys.has(row.property)" class="mt-1 break-all font-mono text-xs">
                {{ t("inspection.directReadback") }} ·
                {{
                  process.long_properties?.includes(row.property)
                    ? t("inspection.longProperty")
                    : (process.direct_properties?.[row.property] ??
                      (row.property === "ro.product.first_api_level"
                        ? process.first_api_direct
                        : undefined) ??
                      t("inspection.unknown"))
                }}
              </p>
            </dd>
          </div>
        </dl>
      </SettingDetails>
    </QueryState>
  </SectionCard>
</template>
