<script setup lang="ts">
import { useMutation, useQueryClient } from "@tanstack/vue-query"
import { useEventListener } from "@vueuse/core"
import { Copy, ExternalLink, KeyRound, LogIn, LogOut, RotateCcw, Server } from "@lucide/vue"
import { computed, onScopeDispose, ref, watch } from "vue"
import { useI18n } from "vue-i18n"
import { toast } from "vue-sonner"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Field, FieldDescription, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { Spinner } from "@/components/ui/spinner"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import KeyValueList from "@/core/components/KeyValueList.vue"
import SectionCard from "@/core/components/SectionCard.vue"
import { isDuckError } from "@/core/duckd"
import { formatDateTime } from "@/core/format"
import { openExternal, useCopy } from "@/core/links"
import { notifySuccess } from "@/core/notify"

import type { FreeKeyboxPendingDevice, FreeKeyboxStatus } from "../freekeybox-api"
import { freeKeyboxApi } from "../freekeybox-api"
import { useTrickyI18n } from "../i18n"
import { FREEKEYBOX_STATUS_KEY } from "../queries"

const props = defineProps<{ status: FreeKeyboxStatus }>()

const { t } = useTrickyI18n()
const { t: coreT } = useI18n()
const client = useQueryClient()
const copy = useCopy()

const serverUrl = ref(props.status.base_url)
const apiKeyInput = ref("")
const authTab = ref<"oauth" | "api_key">("oauth")
const pending = ref<FreeKeyboxPendingDevice | null>(props.status.pending_device)

watch(
  () => props.status.base_url,
  (url) => {
    serverUrl.value = url
  },
)
watch(
  () => props.status.pending_device,
  (flow) => {
    if (flow && pending.value && flow.user_code === pending.value.user_code) {
      pending.value = {
        ...flow,
        interval_seconds: Math.max(flow.interval_seconds, pending.value.interval_seconds),
      }
    } else {
      pending.value = flow
    }
  },
)

const normalizedInputUrl = computed(() => serverUrl.value.trim().replace(/\/+$/, ""))
const isSignedIn = computed(() => props.status.auth_mode !== "none")
const isDefaultUrl = computed(
  () =>
    (normalizedInputUrl.value || props.status.default_base_url) === props.status.default_base_url,
)
const urlDirty = computed(
  () => (normalizedInputUrl.value || props.status.default_base_url) !== props.status.base_url,
)

const accountRows = computed(() => {
  const rows: { label: string; value: string; mono?: boolean }[] = [
    {
      label: t("freekeybox.authMode"),
      value:
        props.status.auth_mode === "oauth" ? t("freekeybox.modeOauth") : t("freekeybox.modeApiKey"),
    },
  ]
  if (props.status.auth_mode === "oauth") {
    if (props.status.account?.name) {
      rows.push({ label: t("freekeybox.accountName"), value: props.status.account.name })
    }
    if (props.status.account?.email) {
      rows.push({ label: t("freekeybox.accountEmail"), value: props.status.account.email })
    }
  } else if (props.status.api_key_prefix) {
    rows.push({
      label: t("freekeybox.apiKeyPrefix"),
      value: `${props.status.api_key_prefix}…`,
      mono: true,
    })
  }
  rows.push({ label: t("freekeybox.serverUrl"), value: props.status.base_url, mono: true })
  return rows
})

function setStatus(next: FreeKeyboxStatus) {
  client.setQueryData(FREEKEYBOX_STATUS_KEY, next)
}

let pollTimer: ReturnType<typeof setTimeout> | null = null
let pollingActive = false
let pollGeneration = 0
const pollingNow = ref(false)

function stopPolling() {
  pollGeneration += 1
  pollingActive = false
  if (pollTimer !== null) {
    clearTimeout(pollTimer)
    pollTimer = null
  }
}

const saveUrl = useMutation({
  mutationFn: (url: string) => freeKeyboxApi.setConfig(url),
  onSuccess: (next) => {
    stopPolling()
    serverUrl.value = next.base_url
    pending.value = next.pending_device
    setStatus(next)
    notifySuccess(t("freekeybox.serverSaved"))
  },
})

const saveApiKey = useMutation({
  mutationFn: (key: string) => freeKeyboxApi.setApiKey(key),
  onSuccess: (next) => {
    stopPolling()
    apiKeyInput.value = ""
    pending.value = null
    setStatus(next)
    notifySuccess(t("freekeybox.apiKeySaved"))
  },
})

const startDevice = useMutation({
  mutationFn: freeKeyboxApi.deviceStart,
  onSuccess: (flow) => {
    pending.value = flow
    void client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
  },
})

const cancelDevice = useMutation({
  mutationFn: freeKeyboxApi.deviceCancel,
  onSuccess: () => {
    stopPolling()
    pending.value = null
    void client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
  },
})

const logout = useMutation({
  mutationFn: freeKeyboxApi.logout,
  onSuccess: (next) => {
    stopPolling()
    pending.value = null
    setStatus(next)
    notifySuccess(t("freekeybox.signedOut"))
  },
})

async function pollOnce() {
  const current = pending.value
  if (!current || pollingNow.value) return
  if (pollTimer !== null) {
    clearTimeout(pollTimer)
    pollTimer = null
  }
  if (Math.floor(Date.now() / 1000) >= current.expires_at_unix) {
    stopPolling()
    pending.value = null
    toast.error(t("freekeybox.deviceExpired"))
    await client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
    return
  }

  const generation = pollGeneration
  pollingNow.value = true
  try {
    const result = await freeKeyboxApi.devicePoll()
    if (generation !== pollGeneration) return
    if (result.state === "authorized") {
      stopPolling()
      pending.value = null
      notifySuccess(t("freekeybox.signedIn"))
      await client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
      return
    }
    if (result.state === "denied") {
      stopPolling()
      pending.value = null
      toast.error(t("freekeybox.deviceDenied"))
      await client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
      return
    }
    if (result.state === "expired") {
      stopPolling()
      pending.value = null
      toast.error(t("freekeybox.deviceExpired"))
      await client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
      return
    }
    if (result.interval_seconds && pending.value) {
      pending.value = { ...pending.value, interval_seconds: result.interval_seconds }
    }
    schedulePoll()
  } catch (error) {
    if (generation !== pollGeneration) return
    if (isDuckError(error) && error.code === "freekeybox_no_pending_device") {
      stopPolling()
      pending.value = null
      await client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
      return
    }
    if (pollingActive) schedulePoll()
  } finally {
    pollingNow.value = false
  }
}

function schedulePoll() {
  if (!pollingActive || !pending.value) return
  if (pollTimer !== null) clearTimeout(pollTimer)
  const seconds = Math.max(1, pending.value.interval_seconds)
  pollTimer = setTimeout(() => {
    pollTimer = null
    void pollOnce()
  }, seconds * 1000)
}

watch(
  () => Boolean(pending.value) && !isSignedIn.value,
  (shouldPoll) => {
    stopPolling()
    if (shouldPoll) {
      pollingActive = true
      schedulePoll()
    }
  },
  { immediate: true },
)

// When the user approves sign-in in the system browser and switches back to the WebUI,
// poll immediately instead of waiting out an Android background-throttled timer.
useEventListener(document, "visibilitychange", () => {
  if (document.visibilityState === "visible" && pending.value && !isSignedIn.value) {
    void pollOnce()
  }
})

onScopeDispose(stopPolling)

function submitUrl() {
  saveUrl.mutate(serverUrl.value.trim())
}

function resetUrl() {
  serverUrl.value = props.status.default_base_url
  if (props.status.base_url !== props.status.default_base_url) {
    saveUrl.mutate(props.status.default_base_url)
  }
}

function submitApiKey() {
  if (!apiKeyInput.value.trim()) return
  saveApiKey.mutate(apiKeyInput.value.trim())
}
</script>

<template>
  <SectionCard :title="t('freekeybox.connection')">
    <template #action>
      <Badge :variant="isSignedIn ? 'secondary' : 'outline'">
        {{ isSignedIn ? t("freekeybox.connected") : t("freekeybox.disconnected") }}
      </Badge>
    </template>

    <div class="flex flex-col gap-5">
      <div v-if="isSignedIn" class="flex flex-col gap-4">
        <KeyValueList :rows="accountRows" />
        <div class="flex flex-wrap gap-2">
          <Button variant="outline" :disabled="logout.isPending.value" @click="logout.mutate()">
            <Spinner v-if="logout.isPending.value" />
            <LogOut v-else />
            {{ t("freekeybox.signOut") }}
          </Button>
        </div>
      </div>

      <Tabs v-else v-model="authTab" class="w-full">
        <TabsList class="grid w-full grid-cols-2">
          <TabsTrigger value="oauth">{{ t("freekeybox.modeOauth") }}</TabsTrigger>
          <TabsTrigger value="api_key">{{ t("freekeybox.modeApiKey") }}</TabsTrigger>
        </TabsList>

        <TabsContent value="oauth" class="mt-4 flex flex-col gap-4">
          <template v-if="pending">
            <div class="bg-muted/50 flex flex-col gap-3 rounded-lg p-4" aria-live="polite">
              <div class="flex items-center justify-between gap-2">
                <span class="text-muted-foreground text-xs font-medium uppercase">
                  {{ t("freekeybox.userCode") }}
                </span>
                <span class="text-muted-foreground text-xs">
                  {{ t("freekeybox.expiresAt", { time: formatDateTime(pending.expires_at_unix) }) }}
                </span>
              </div>
              <div class="flex items-center justify-between gap-2">
                <code dir="ltr" class="font-mono text-2xl font-bold tracking-widest">
                  {{ pending.user_code }}
                </code>
                <Button size="sm" variant="secondary" @click="copy(pending.user_code)">
                  <Copy />
                  {{ coreT("core.actions.copy") }}
                </Button>
              </div>
              <p class="text-muted-foreground text-sm">
                {{ t("freekeybox.deviceInstructions") }}
              </p>
              <div class="text-muted-foreground flex items-center gap-2 text-xs">
                <bdi dir="ltr" class="min-w-0 flex-1 font-mono [overflow-wrap:anywhere]">
                  {{ pending.verification_uri }}
                </bdi>
                <Button
                  size="icon-sm"
                  variant="ghost"
                  :aria-label="`${coreT('core.actions.copy')}: ${pending.verification_uri}`"
                  @click="copy(pending.verification_uri_complete)"
                >
                  <Copy class="size-4" />
                </Button>
              </div>
              <div class="flex flex-wrap items-center gap-2">
                <Button @click="openExternal(pending.verification_uri_complete)">
                  <ExternalLink />
                  {{ t("freekeybox.openVerification") }}
                </Button>
                <Button variant="outline" :disabled="pollingNow" @click="pollOnce()">
                  <Spinner v-if="pollingNow" />
                  {{ t("freekeybox.checkSignIn") }}
                </Button>
                <Button
                  variant="ghost"
                  :disabled="cancelDevice.isPending.value"
                  @click="cancelDevice.mutate()"
                >
                  {{ coreT("core.actions.cancel") }}
                </Button>
              </div>
            </div>
          </template>
          <template v-else>
            <p class="text-muted-foreground text-sm">{{ t("freekeybox.oauthHint") }}</p>
            <div>
              <Button :disabled="startDevice.isPending.value" @click="startDevice.mutate()">
                <Spinner v-if="startDevice.isPending.value" />
                <LogIn v-else />
                {{ t("freekeybox.signInWithBrowser") }}
              </Button>
            </div>
          </template>
        </TabsContent>

        <TabsContent value="api_key" class="mt-4">
          <form class="flex flex-col gap-3" @submit.prevent="submitApiKey">
            <Field>
              <FieldLabel for="freekeybox-api-key">{{ t("freekeybox.apiKeyLabel") }}</FieldLabel>
              <Input
                id="freekeybox-api-key"
                v-model="apiKeyInput"
                type="password"
                dir="ltr"
                autocomplete="off"
                autocapitalize="off"
                spellcheck="false"
                placeholder="fk_key_…"
                class="font-mono text-sm"
              />
              <FieldDescription>{{ t("freekeybox.apiKeyHint") }}</FieldDescription>
            </Field>
            <div>
              <Button type="submit" :disabled="!apiKeyInput.trim() || saveApiKey.isPending.value">
                <Spinner v-if="saveApiKey.isPending.value" />
                <KeyRound v-else />
                {{ t("freekeybox.saveApiKey") }}
              </Button>
            </div>
          </form>
        </TabsContent>
      </Tabs>

      <form class="border-border flex flex-col gap-3 border-t pt-4" @submit.prevent="submitUrl">
        <Field>
          <FieldLabel for="freekeybox-server-url">{{ t("freekeybox.serverUrl") }}</FieldLabel>
          <div class="flex flex-wrap gap-2">
            <Input
              id="freekeybox-server-url"
              v-model="serverUrl"
              type="url"
              dir="ltr"
              autocapitalize="off"
              spellcheck="false"
              :placeholder="props.status.default_base_url"
              class="min-w-0 flex-1 font-mono text-sm"
            />
            <Button
              type="submit"
              variant="secondary"
              :disabled="!urlDirty || saveUrl.isPending.value"
            >
              <Spinner v-if="saveUrl.isPending.value" />
              <Server v-else />
              {{ t("ta.functional_button_save") }}
            </Button>
            <Button
              v-if="!isDefaultUrl"
              type="button"
              variant="ghost"
              size="icon"
              :aria-label="t('freekeybox.resetServer')"
              :disabled="saveUrl.isPending.value"
              @click="resetUrl"
            >
              <RotateCcw class="size-4" />
            </Button>
          </div>
          <FieldDescription>{{ t("freekeybox.serverUrlHint") }}</FieldDescription>
        </Field>
      </form>
    </div>
  </SectionCard>
</template>
