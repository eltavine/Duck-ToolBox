<script setup lang="ts">
import { AlertTriangle } from "@lucide/vue"
import { computed } from "vue"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import QueryState from "@/core/components/QueryState.vue"

import FreeKeyboxAuthCard from "../components/FreeKeyboxAuthCard.vue"
import FreeKeyboxEntitlementsCard from "../components/FreeKeyboxEntitlementsCard.vue"
import FreeKeyboxStatusCard from "../components/FreeKeyboxStatusCard.vue"
import { useTrickyI18n } from "../i18n"
import { useFreeKeyboxStatusQuery } from "../queries"

const { t, dynamic } = useTrickyI18n()
const status = useFreeKeyboxStatusQuery()

const signedOutErrorTitle = computed(() => {
  const code = status.data.value?.remote_error_code
  return code
    ? dynamic(`errors.${code}`, t("freekeybox.statusLoadError"))
    : t("freekeybox.statusLoadError")
})
</script>

<template>
  <div class="flex flex-col gap-6 p-4">
    <QueryState
      :loading="status.isPending.value"
      :error="status.error.value"
      @retry="status.refetch()"
    >
      <template v-if="status.data.value">
        <Alert
          v-if="status.data.value.auth_mode === 'none' && status.data.value.remote_error"
          variant="destructive"
        >
          <AlertTriangle class="size-4" />
          <AlertTitle>{{ signedOutErrorTitle }}</AlertTitle>
          <AlertDescription>{{ status.data.value.remote_error }}</AlertDescription>
        </Alert>
        <FreeKeyboxStatusCard
          v-if="status.data.value.auth_mode !== 'none'"
          :status="status.data.value"
          :refreshing="status.isFetching.value"
          @refresh="status.refetch()"
        />
        <FreeKeyboxEntitlementsCard v-if="status.data.value.auth_mode === 'oauth'" />
        <FreeKeyboxAuthCard :status="status.data.value" />
      </template>
    </QueryState>
  </div>
</template>
