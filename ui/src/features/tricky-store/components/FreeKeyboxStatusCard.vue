<script setup lang="ts">
import { useMutation, useQueryClient } from "@tanstack/vue-query"
import { AlertTriangle, CloudDownload, RefreshCw, ShieldCheck, Sparkles } from "@lucide/vue"
import { computed, onBeforeUnmount, ref, watch } from "vue"
import { useI18n } from "vue-i18n"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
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
import type { FreeKeyboxInstall, FreeKeyboxReservation, FreeKeyboxStatus } from "../freekeybox-api"
import { freeKeyboxApi } from "../freekeybox-api"
import { useTrickyI18n } from "../i18n"
import { keyboxCompatibilityWarning } from "../keybox-compatibility"
import { FREEKEYBOX_STATUS_KEY, STATUS_KEY } from "../queries"

const props = defineProps<{ status: FreeKeyboxStatus; refreshing: boolean }>()
const emit = defineEmits<{ refresh: [] }>()

const { t, dynamic } = useTrickyI18n()
const { t: tCore } = useI18n()
const client = useQueryClient()
const compatibility = useKeyboxInstallConfirmation()
const lastInstall = ref<FreeKeyboxInstall | null>(null)
const pendingReservation = ref<FreeKeyboxReservation | null>(null)

function releaseInBackground(reservation: FreeKeyboxReservation | null) {
  if (!reservation) return
  void freeKeyboxApi.release(reservation.reservation_id).catch(() => {})
}

watch(
  () => `${props.status.base_url}|${props.status.auth_mode}|${props.status.account?.id ?? ""}`,
  () => {
    lastInstall.value = null
    releaseInBackground(pendingReservation.value)
    pendingReservation.value = null
  },
)

onBeforeUnmount(() => {
  releaseInBackground(pendingReservation.value)
})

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

const usesTwoPhaseReservation = computed(() => {
  if (props.status.auth_mode === "api_key") return true
  if (props.status.auth_mode !== "oauth") return false
  if (activeSub.value) return false
  return (props.status.quota?.remaining ?? props.status.access?.quota_remaining ?? 0) > 0
})

function syncStatusOnAuthError(error: unknown) {
  if (
    isDuckError(error) &&
    (error.code === "freekeybox_token_expired" ||
      error.code === "freekeybox_not_signed_in" ||
      error.code === "freekeybox_unauthenticated" ||
      error.code === "freekeybox_registration_required")
  ) {
    pendingReservation.value = null
    void client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
  }
}

function recordInstallSuccess(result: FreeKeyboxInstall) {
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
}

const fetchKeybox = useMutation({
  mutationFn: async (): Promise<
    | { kind: "installed"; install: FreeKeyboxInstall }
    | { kind: "reserved"; reservation: FreeKeyboxReservation }
    | null
  > => {
    const confirmed = await compatibility.confirm(async () => {
      const storeStatus = await client.fetchQuery({
        queryKey: STATUS_KEY,
        queryFn: trickyStoreApi.status,
        staleTime: 0,
      })
      return keyboxCompatibilityWarning(storeStatus.active?.backend)
    })
    if (!confirmed) return null
    if (usesTwoPhaseReservation.value) {
      const reservation = await freeKeyboxApi.reserve()
      return { kind: "reserved", reservation }
    }
    const install = await freeKeyboxApi.fetch()
    return { kind: "installed", install }
  },
  meta: { errorTitle: () => t("freekeybox.fetchFailed") },
  onSettled: (_data, error) => {
    if (error) syncStatusOnAuthError(error)
  },
  onSuccess: (outcome) => {
    if (!outcome) return
    if (outcome.kind === "reserved") {
      pendingReservation.value = outcome.reservation
      void client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
      return
    }
    recordInstallSuccess(outcome.install)
  },
})

const confirmReservation = useMutation({
  mutationFn: (reservationId: string) => freeKeyboxApi.confirm(reservationId),
  meta: { errorTitle: () => t("freekeybox.fetchFailed") },
  onSettled: (_data, error) => {
    if (!error) return
    syncStatusOnAuthError(error)
    // If the reservation expired or disappeared on the server, close the dialog and
    // refresh balance instead of leaving a dead reservation open for retry.
    if (isDuckError(error) && error.code === "freekeybox_keybox_unavailable") {
      pendingReservation.value = null
      void client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
    }
  },
  onSuccess: (install) => {
    pendingReservation.value = null
    recordInstallSuccess(install)
  },
})

const releaseReservation = useMutation({
  mutationFn: (reservationId: string) => freeKeyboxApi.release(reservationId),
  meta: { errorTitle: () => t("freekeybox.releaseFailed") },
  onSettled: (_data, error) => {
    if (error) syncStatusOnAuthError(error)
  },
  onSuccess: (result) => {
    pendingReservation.value = null
    if (result.released) {
      notifySuccess(t("freekeybox.reservationReleased"))
    }
    void client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
  },
})

const reservationBusy = computed(
  () => confirmReservation.isPending.value || releaseReservation.isPending.value,
)

function cancelPendingReservation() {
  const reservation = pendingReservation.value
  if (!reservation || reservationBusy.value) return
  releaseReservation.mutate(reservation.reservation_id)
}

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
          :disabled="
            !canFetch ||
            fetchKeybox.isPending.value ||
            assignProfile.isPending.value ||
            reservationBusy
          "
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

    <AlertDialog
      :open="pendingReservation !== null"
      @update:open="(open) => !open && cancelPendingReservation()"
    >
      <AlertDialogContent v-if="pendingReservation">
        <AlertDialogHeader>
          <AlertDialogTitle>{{ t("freekeybox.confirmSpendTitle") }}</AlertDialogTitle>
          <AlertDialogDescription class="whitespace-pre-line">
            {{
              t("freekeybox.confirmSpendDescription", {
                remaining: pendingReservation.quota_remaining,
                keyboxExpire: formatDateTime(pendingReservation.keybox_expires_at_unix),
                reserveExpire: formatDateTime(pendingReservation.expires_at_unix),
              })
            }}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <Button variant="outline" :disabled="reservationBusy" @click="cancelPendingReservation">
            <Spinner v-if="releaseReservation.isPending.value" />
            {{ tCore("core.actions.cancel") }}
          </Button>
          <Button
            :disabled="reservationBusy"
            @click="confirmReservation.mutate(pendingReservation.reservation_id)"
          >
            <Spinner v-if="confirmReservation.isPending.value" />
            {{ t("freekeybox.confirmSpendAction") }}
          </Button>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>

    <KeyboxCompatibilityDialog :confirmation="compatibility" />
  </SectionCard>
</template>
