<script setup lang="ts">
import { useMutation, useQueryClient } from "@tanstack/vue-query"
import { AlertTriangle, CloudDownload, RefreshCw, ShieldCheck, Sparkles } from "@lucide/vue"
import { computed, ref, watch } from "vue"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import KeyboxCompatibilityDialog from "@/core/components/KeyboxCompatibilityDialog.vue"
import KeyValueList from "@/core/components/KeyValueList.vue"
import SectionCard from "@/core/components/SectionCard.vue"
import { isDuckError } from "@/core/duckd"
import { formatDateTime } from "@/core/format"
import { useKeyboxInstallConfirmation } from "@/core/keybox"
import { notifySuccess } from "@/core/notify"

import { trickyStoreApi } from "../api"
import type { FreeKeyboxInstall, FreeKeyboxStatus } from "../freekeybox-api"
import { freeKeyboxApi } from "../freekeybox-api"
import { useTrickyI18n } from "../i18n"
import { keyboxCompatibilityWarning } from "../keybox-compatibility"
import { FREEKEYBOX_STATUS_KEY, STATUS_KEY } from "../queries"

const props = defineProps<{ status: FreeKeyboxStatus; refreshing: boolean }>()
const emit = defineEmits<{ refresh: [] }>()

const { t, dynamic } = useTrickyI18n()
const client = useQueryClient()
const compatibility = useKeyboxInstallConfirmation()
const lastInstall = ref<FreeKeyboxInstall | null>(null)

watch(
  () => `${props.status.base_url}|${props.status.auth_mode}|${props.status.account?.id ?? ""}`,
  () => {
    lastInstall.value = null
  },
)

const gateBlocked = computed(
  () =>
    props.status.registration?.policy === "required" && props.status.registration.pending === true,
)

const remoteErrorTitle = computed(() => {
  const code = props.status.remote_error_code
  return code
    ? dynamic(`errors.${code}`, t("freekeybox.statusLoadError"))
    : t("freekeybox.statusLoadError")
})

const activeSub = computed(
  () => props.status.subscriptions.find((sub) => sub.status === "active") ?? null,
)
const fallbackSub = computed(
  () =>
    props.status.subscriptions.find(
      (sub) => sub.status === "paused" || sub.status === "scheduled",
    ) ?? null,
)

const serviceStateLabel = computed(() => {
  switch (props.status.access?.state) {
    case "ready":
      return t("freekeybox.stateReady")
    case "inactive":
      return t("freekeybox.stateInactive")
    case "unavailable":
      return t("freekeybox.stateUnavailable")
    default:
      return "—"
  }
})

const summaryRows = computed(() => {
  if (props.status.auth_mode !== "oauth" || !props.status.access) return []
  const access = props.status.access
  const rows: { label: string; value: string }[] = [
    { label: t("freekeybox.serviceState"), value: serviceStateLabel.value },
  ]
  if (activeSub.value) {
    rows.push({
      label: t("freekeybox.subscription"),
      value: activeSub.value.expire_unix
        ? `${activeSub.value.plan_name} (${formatDateTime(activeSub.value.expire_unix)})`
        : activeSub.value.plan_name,
    })
  } else if (access.subscription_expire_unix) {
    rows.push({
      label: t("freekeybox.subscription"),
      value: formatDateTime(access.subscription_expire_unix),
    })
  } else if (fallbackSub.value) {
    const statusText =
      fallbackSub.value.status === "paused"
        ? t("freekeybox.subscriptionPaused")
        : t("freekeybox.subscriptionScheduled")
    rows.push({
      label: t("freekeybox.subscription"),
      value: `${fallbackSub.value.plan_name} (${statusText})`,
    })
  }
  if (props.status.quota) {
    rows.push({
      label: t("freekeybox.quotaBalance"),
      value: t("freekeybox.quotaSummary", {
        remaining: props.status.quota.remaining,
        used: props.status.quota.used,
        granted: props.status.quota.granted,
      }),
    })
    if (props.status.quota.next_expire_unix) {
      rows.push({
        label: t("freekeybox.quotaNextExpire"),
        value: formatDateTime(props.status.quota.next_expire_unix),
      })
    }
  }
  if (access.keybox_expire_unix) {
    rows.push({
      label: t("freekeybox.keyboxExpire"),
      value: formatDateTime(access.keybox_expire_unix),
    })
  }
  return rows
})

const noEntitlement = computed(
  () =>
    props.status.auth_mode === "oauth" &&
    !gateBlocked.value &&
    !props.status.remote_error &&
    props.status.access !== null &&
    !props.status.access.entitled &&
    !props.status.access.keybox_expire_unix,
)

const canFetch = computed(() => {
  if (props.status.auth_mode === "api_key") return true
  if (props.status.auth_mode !== "oauth") return false
  if (gateBlocked.value || props.status.remote_error) return false
  return props.status.access?.entitled === true || Boolean(props.status.access?.keybox_expire_unix)
})

function syncStatusOnAuthError(error: unknown) {
  if (
    isDuckError(error) &&
    (error.code === "freekeybox_token_expired" ||
      error.code === "freekeybox_not_signed_in" ||
      error.code === "freekeybox_unauthenticated" ||
      error.code === "freekeybox_registration_required")
  ) {
    void client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
  }
}

const fetchKeybox = useMutation({
  mutationFn: async () => {
    const confirmed = await compatibility.confirm(async () => {
      const storeStatus = await client.fetchQuery({
        queryKey: STATUS_KEY,
        queryFn: trickyStoreApi.status,
        staleTime: 0,
      })
      return keyboxCompatibilityWarning(storeStatus.active?.backend)
    })
    if (!confirmed) return null
    return freeKeyboxApi.fetch()
  },
  meta: { errorTitle: () => t("freekeybox.fetchFailed") },
  onSettled: (_data, error) => {
    if (error) syncStatusOnAuthError(error)
  },
  onSuccess: (result) => {
    if (!result) return
    lastInstall.value = result
    const details = [
      t("keybox.installedDetail", {
        count: result.summary.keyboxes,
        path: result.target_path,
      }),
      result.backup_path ? t("keybox.backup", { path: result.backup_path }) : "",
      result.cached ? t("freekeybox.deliveredCached") : t("freekeybox.deliveredFresh"),
      result.quota_remaining !== null
        ? t("freekeybox.quotaRemainingNotice", { count: result.quota_remaining })
        : "",
    ]
    notifySuccess(t("freekeybox.fetchSuccess"), details.filter(Boolean).join("\n"))
    void client.invalidateQueries({ queryKey: STATUS_KEY })
    void client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
  },
})

const skipRegistration = useMutation({
  mutationFn: freeKeyboxApi.skipRegistration,
  onSettled: (_data, error) => {
    if (error) syncStatusOnAuthError(error)
  },
  onSuccess: (next) => {
    client.setQueryData(FREEKEYBOX_STATUS_KEY, next)
    notifySuccess(t("freekeybox.registrationSkipped"))
  },
})

const assignProfile = useMutation({
  mutationFn: freeKeyboxApi.assignProfile,
  onSettled: (_data, error) => {
    if (error) syncStatusOnAuthError(error)
  },
  onSuccess: () => {
    notifySuccess(t("freekeybox.profilePrepared"))
    void client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
  },
})
</script>

<template>
  <SectionCard :title="t('freekeybox.keyboxService')">
    <template #action>
      <Button
        v-if="status.auth_mode === 'oauth'"
        size="sm"
        variant="ghost"
        :disabled="refreshing"
        @click="emit('refresh')"
      >
        <RefreshCw :class="['size-4', refreshing && 'animate-spin']" />
        {{ t("list.refresh") }}
      </Button>
    </template>

    <div class="flex flex-col gap-4">
      <Alert v-if="status.remote_error" variant="destructive">
        <AlertTriangle class="size-4" />
        <AlertTitle>{{ remoteErrorTitle }}</AlertTitle>
        <AlertDescription class="flex flex-col gap-2">
          <p>{{ status.remote_error }}</p>
          <div v-if="status.auth_mode === 'oauth'">
            <Button size="sm" variant="outline" :disabled="refreshing" @click="emit('refresh')">
              <RefreshCw :class="['size-4', refreshing && 'animate-spin']" />
              {{ t("list.refresh") }}
            </Button>
          </div>
        </AlertDescription>
      </Alert>

      <Alert v-if="status.registration?.pending">
        <AlertTriangle class="size-4" />
        <AlertTitle>{{ t("freekeybox.registrationTitle") }}</AlertTitle>
        <AlertDescription class="flex flex-col gap-2">
          <p>
            {{
              gateBlocked
                ? t("freekeybox.registrationRequiredHint")
                : t("freekeybox.registrationOptionalHint")
            }}
          </p>
          <div v-if="status.registration.policy === 'optional'">
            <Button
              size="sm"
              variant="secondary"
              :disabled="skipRegistration.isPending.value"
              @click="skipRegistration.mutate()"
            >
              <Spinner v-if="skipRegistration.isPending.value" />
              {{ t("freekeybox.skipRegistration") }}
            </Button>
          </div>
        </AlertDescription>
      </Alert>

      <KeyValueList v-if="summaryRows.length" :rows="summaryRows" />

      <p v-else-if="status.auth_mode === 'api_key'" class="text-muted-foreground text-sm">
        {{ t("freekeybox.apiKeyStatusNotice") }}
      </p>

      <p v-if="noEntitlement" class="text-muted-foreground text-sm">
        {{ t("freekeybox.noEntitlementHint") }}
      </p>

      <Alert v-if="status.access?.state === 'unavailable' && status.access.entitled">
        <AlertTriangle class="size-4" />
        <AlertTitle>{{ t("freekeybox.stateUnavailable") }}</AlertTitle>
        <AlertDescription>{{ t("freekeybox.unavailableHint") }}</AlertDescription>
      </Alert>

      <Alert v-if="lastInstall">
        <ShieldCheck class="size-4" />
        <AlertTitle>{{ t("freekeybox.fetchSuccess") }}</AlertTitle>
        <AlertDescription>
          {{
            [
              lastInstall.cached ? t("freekeybox.deliveredCached") : t("freekeybox.deliveredFresh"),
              lastInstall.quota_remaining !== null
                ? t("freekeybox.quotaRemainingNotice", { count: lastInstall.quota_remaining })
                : "",
            ]
              .filter(Boolean)
              .join(" · ")
          }}
        </AlertDescription>
      </Alert>

      <div class="flex flex-wrap gap-2">
        <Button
          :disabled="!canFetch || fetchKeybox.isPending.value || assignProfile.isPending.value"
          @click="fetchKeybox.mutate()"
        >
          <Spinner v-if="fetchKeybox.isPending.value" />
          <CloudDownload v-else />
          {{ t("freekeybox.fetchAndInstall") }}
        </Button>

        <Button
          v-if="
            status.auth_mode === 'oauth' &&
            status.access?.entitled &&
            status.access.state === 'inactive'
          "
          variant="outline"
          :disabled="assignProfile.isPending.value || fetchKeybox.isPending.value"
          @click="assignProfile.mutate()"
        >
          <Spinner v-if="assignProfile.isPending.value" />
          <Sparkles v-else />
          {{ t("freekeybox.prepareProfile") }}
        </Button>
      </div>
    </div>

    <KeyboxCompatibilityDialog :confirmation="compatibility" />
  </SectionCard>
</template>
