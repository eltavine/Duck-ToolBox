<script setup lang="ts">
import { computed, onScopeDispose, ref, watch } from "vue"
import { Copy, Dices, Eye, RotateCcw, Shuffle } from "@lucide/vue"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import SectionCard from "@/core/components/SectionCard.vue"
import { useFakerI18n } from "../i18n"
import { fakerApi, type IdentityPreview } from "../api"
import { MAX_CONFIG_BYTES } from "../draft"
import { randomIdentitySeed } from "../profile"
import {
  OVERRIDE_KEYS,
  SURFACE_KEYS,
  generateOverrideValue,
  listProfilesFromToml,
  parseIdentityFromToml,
  setProfileRandomDeviceId,
  writeIdentityToToml,
  type IdentityFormState,
  type OverrideKey,
  type SurfaceKey,
} from "../identity-toml"

const props = defineProps<{
  draft: string
  dirty: boolean
  draftTooLarge: boolean
  busy: boolean
  formatError: (caught: unknown) => string
}>()
const emit = defineEmits<{
  "update:draft": [value: string]
  error: [message: string]
  prepare: []
  reload: []
}>()
const { t } = useFakerI18n()

const identityState = computed(() => parseIdentityFromToml(props.draft))
const profiles = computed(() => listProfilesFromToml(props.draft))
const allTargets = computed(() => [...new Set(profiles.value.flatMap((p) => p.packages))])

const selectedTarget = ref("")
const derivedPreview = ref<IdentityPreview | null>(null)
const previewError = ref("")
const previewLoading = ref(false)
const copiedKey = ref("")
let previewGeneration = 0
let disposed = false

onScopeDispose(() => {
  disposed = true
  previewGeneration++
})

watch(
  allTargets,
  (targets) => {
    if (!targets.length) {
      selectedTarget.value = ""
    } else if (!selectedTarget.value || !targets.includes(selectedTarget.value)) {
      const firstRandom = profiles.value.find((p) => p.randomDeviceId && p.packages.length)
      selectedTarget.value = firstRandom?.packages[0] ?? targets[0] ?? ""
    }
  },
  { immediate: true },
)

watch([() => props.draft, selectedTarget], () => {
  previewGeneration++
  derivedPreview.value = null
  previewError.value = ""
})

function commitIdentity(mutate: (next: IdentityFormState) => void) {
  const current = parseIdentityFromToml(props.draft)
  const next: IdentityFormState = {
    ...current,
    surfaces: { ...current.surfaces },
    overrides: { ...current.overrides },
  }
  mutate(next)
  const updated = writeIdentityToToml(props.draft, next)
  if (new TextEncoder().encode(updated).length > MAX_CONFIG_BYTES) {
    emit("error", t("tooLarge"))
    return
  }
  emit("update:draft", updated)
}

function updateBaseField(
  field: "seed" | "tac" | "mcc_mnc" | "webview_full_version",
  value: string,
) {
  commitIdentity((next) => {
    next[field] = value
  })
}

function rotateSeed() {
  updateBaseField("seed", randomIdentitySeed())
}

function toggleSurface(key: SurfaceKey, enabled: boolean) {
  commitIdentity((next) => {
    next.surfaces[key] = enabled
  })
}

function updateOverride(key: OverrideKey, value: string) {
  commitIdentity((next) => {
    next.overrides[key] = value
  })
}

function randomizeOverride(key: OverrideKey) {
  const state = identityState.value
  updateOverride(
    key,
    generateOverrideValue(key, {
      tac: state.tac,
      mccMnc: state.mcc_mnc,
      webviewVersion: state.webview_full_version,
    }),
  )
}

function clearAllOverrides() {
  commitIdentity((next) => {
    for (const key of OVERRIDE_KEYS) next.overrides[key] = ""
  })
}

function toggleProfile(id: string, enabled: boolean) {
  const updated = setProfileRandomDeviceId(props.draft, id, enabled)
  if (new TextEncoder().encode(updated).length > MAX_CONFIG_BYTES) {
    emit("error", t("tooLarge"))
    return
  }
  emit("update:draft", updated)
}

async function copyText(key: string, value: string) {
  if (!value || !navigator.clipboard?.writeText) return
  try {
    await navigator.clipboard.writeText(value)
    copiedKey.value = key
    setTimeout(() => {
      if (copiedKey.value === key) copiedKey.value = ""
    }, 1500)
  } catch {
    // Clipboard access may be denied in restricted WebViews.
  }
}

async function runDerivedPreview() {
  if (props.draftTooLarge) return
  const generation = ++previewGeneration
  previewLoading.value = true
  previewError.value = ""
  try {
    const result = await fakerApi.identityPreview(props.draft, selectedTarget.value || undefined)
    if (disposed || generation !== previewGeneration) return
    derivedPreview.value = result
  } catch (caught) {
    if (disposed || generation !== previewGeneration) return
    derivedPreview.value = null
    previewError.value = props.formatError(caught)
  } finally {
    if (!disposed && generation === previewGeneration) previewLoading.value = false
  }
}

type GroupId = "hardware" | "network" | "graphics"
type DerivedFieldKey = OverrideKey | "tac" | "webview_full_version" | "ssaid_key"

const overrideGroups: ReadonlyArray<{ id: GroupId; open?: boolean; keys: readonly OverrideKey[] }> =
  [
    {
      id: "hardware",
      open: true,
      keys: ["serial", "imei", "imei2", "meid", "meid2", "imsi", "imsi2", "iccid", "iccid2", "eid"],
    },
    {
      id: "network",
      keys: ["mac", "bluetooth_mac", "media_drm", "advertising_id", "appset_id", "firebase_id"],
    },
    {
      id: "graphics",
      keys: [
        "webview_user_agent",
        "vulkan_device_uuid",
        "vulkan_driver_uuid",
        "vulkan_pipeline_uuid",
      ],
    },
  ]

const derivedRows = computed<Array<{ key: DerivedFieldKey; value: string }>>(() => {
  const plan = derivedPreview.value?.plan
  if (!plan) return []
  return [
    { key: "serial", value: plan.serial },
    { key: "tac", value: plan.tac },
    { key: "imei", value: plan.imei[0] ?? "" },
    { key: "imei2", value: plan.imei[1] ?? "" },
    { key: "meid", value: plan.meid[0] ?? "" },
    { key: "meid2", value: plan.meid[1] ?? "" },
    { key: "imsi", value: plan.imsi[0] ?? "" },
    { key: "imsi2", value: plan.imsi[1] ?? "" },
    { key: "iccid", value: plan.iccid[0] ?? "" },
    { key: "iccid2", value: plan.iccid[1] ?? "" },
    { key: "eid", value: plan.eid },
    { key: "mac", value: plan.mac },
    { key: "bluetooth_mac", value: plan.bluetooth_mac },
    { key: "media_drm", value: plan.media_drm },
    { key: "advertising_id", value: plan.advertising_id },
    { key: "appset_id", value: plan.appset_id },
    { key: "firebase_id", value: plan.firebase_id },
    { key: "webview_full_version", value: plan.webview_full_version },
    { key: "webview_user_agent", value: plan.webview_user_agent },
    { key: "vulkan_device_uuid", value: plan.vulkan_device_uuid },
    { key: "vulkan_driver_uuid", value: plan.vulkan_driver_uuid },
    { key: "vulkan_pipeline_uuid", value: plan.vulkan_pipeline_uuid },
    { key: "ssaid_key", value: plan.ssaid_key },
  ]
})

const hasAnyOverride = computed(() =>
  OVERRIDE_KEYS.some((key) => identityState.value.overrides[key].trim().length > 0),
)
</script>

<template>
  <fieldset :disabled="busy" class="flex min-w-0 flex-col gap-6">
    <SectionCard
      plain
      content-class="bg-card text-card-foreground rounded-2xl p-[16px]"
      :title="t('identity.seedTitle')"
      :description="t('identity.seedHelp')"
    >
      <div class="flex min-w-0 flex-col gap-4">
        <div class="flex min-w-0 flex-col gap-2">
          <label for="faker-identity-seed" class="text-sm font-medium">{{
            t("identity.seedLabel")
          }}</label>
          <div class="flex flex-wrap gap-2">
            <Input
              id="faker-identity-seed"
              :model-value="identityState.seed"
              dir="ltr"
              class="min-w-0 flex-1 font-mono text-xs"
              spellcheck="false"
              autocapitalize="off"
              autocomplete="off"
              :placeholder="t('identity.seedPlaceholder')"
              @update:model-value="updateBaseField('seed', String($event))"
            />
            <Button variant="secondary" @click="rotateSeed">
              <Shuffle aria-hidden="true" />{{ t("identity.rotateSeed") }}
            </Button>
            <Button
              variant="outline"
              :disabled="!identityState.seed"
              @click="copyText('seed', identityState.seed)"
            >
              <Copy aria-hidden="true" />{{
                copiedKey === "seed" ? t("identity.copied") : t("identity.copy")
              }}
            </Button>
          </div>
        </div>
        <div class="grid min-w-0 gap-4 sm:grid-cols-3">
          <label class="min-w-0 text-sm">
            {{ t("identity.params.tac") }}
            <Input
              :model-value="identityState.tac"
              class="mt-2 font-mono text-sm"
              dir="ltr"
              spellcheck="false"
              placeholder="35444980"
              @update:model-value="updateBaseField('tac', String($event))"
            />
          </label>
          <label class="min-w-0 text-sm">
            {{ t("identity.params.mcc_mnc") }}
            <Input
              :model-value="identityState.mcc_mnc"
              class="mt-2 font-mono text-sm"
              dir="ltr"
              spellcheck="false"
              placeholder="310260"
              @update:model-value="updateBaseField('mcc_mnc', String($event))"
            />
          </label>
          <label class="min-w-0 text-sm">
            {{ t("identity.params.webview_full_version") }}
            <Input
              :model-value="identityState.webview_full_version"
              class="mt-2 font-mono text-sm"
              dir="ltr"
              spellcheck="false"
              placeholder="140.0.7339.207"
              @update:model-value="updateBaseField('webview_full_version', String($event))"
            />
          </label>
        </div>
      </div>
    </SectionCard>

    <SectionCard
      plain
      content-class="bg-card text-card-foreground rounded-2xl p-[16px]"
      :title="t('identity.profilesTitle')"
      :description="t('identity.profilesHelp')"
    >
      <p v-if="!profiles.length" class="text-muted-foreground text-sm leading-6">
        {{ t("identity.noProfiles") }}
      </p>
      <div v-else class="flex flex-col gap-3">
        <div
          v-for="item in profiles"
          :key="item.id"
          class="flex items-start justify-between gap-4 rounded-xl border p-[12px]"
        >
          <div class="min-w-0 flex-1">
            <p class="text-sm font-medium [overflow-wrap:anywhere]">
              <bdi dir="auto">{{ item.name }}</bdi>
              <span class="bg-muted text-muted-foreground ms-2 rounded-full px-2 py-0.5 text-xs">
                {{ t(`identity.kind.${item.kind}`) }}
              </span>
            </p>
            <p
              v-if="item.model"
              class="text-muted-foreground mt-1 text-xs [overflow-wrap:anywhere]"
            >
              {{ item.model }}
            </p>
            <p
              v-if="item.packages.length"
              dir="ltr"
              class="text-muted-foreground mt-1 font-mono text-xs [overflow-wrap:anywhere]"
            >
              {{ item.packages.join(", ") }}
            </p>
          </div>
          <Switch
            :model-value="item.randomDeviceId"
            :aria-label="`${t('randomDeviceId')}: ${item.name}`"
            @update:model-value="toggleProfile(item.id, Boolean($event))"
          />
        </div>
      </div>
    </SectionCard>

    <SectionCard
      plain
      content-class="bg-card text-card-foreground rounded-2xl p-[16px]"
      :title="t('identity.surfacesTitle')"
      :description="t('identity.surfacesHelp')"
    >
      <div class="grid min-w-0 gap-3 sm:grid-cols-2">
        <div
          v-for="key in SURFACE_KEYS"
          :key="key"
          class="flex items-center justify-between gap-3 rounded-xl border p-[12px]"
        >
          <span class="min-w-0 text-sm font-medium [overflow-wrap:anywhere]">
            {{ t(`identity.surfaces.${key}`) }}
          </span>
          <Switch
            :model-value="identityState.surfaces[key]"
            :aria-label="t(`identity.surfaces.${key}`)"
            @update:model-value="toggleSurface(key, Boolean($event))"
          />
        </div>
      </div>
    </SectionCard>

    <SectionCard
      plain
      content-class="bg-card text-card-foreground rounded-2xl p-[16px]"
      :title="t('identity.overridesTitle')"
      :description="t('identity.overridesHelp')"
    >
      <div class="mb-4 flex flex-wrap gap-2">
        <Button variant="outline" :disabled="!hasAnyOverride" @click="clearAllOverrides">
          <RotateCcw aria-hidden="true" />{{ t("identity.clearOverrides") }}
        </Button>
      </div>
      <div class="flex flex-col gap-3">
        <details
          v-for="group in overrideGroups"
          :key="group.id"
          :open="group.open"
          class="rounded-xl border p-[12px]"
        >
          <summary
            class="flex min-h-12 cursor-pointer items-center rounded-lg text-sm font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            {{ t(`identity.groups.${group.id}`) }}
          </summary>
          <div class="mt-3 flex flex-col gap-4">
            <div v-for="key in group.keys" :key="key" class="flex min-w-0 flex-col gap-1.5">
              <label :for="`faker-override-${key}`" class="text-sm font-medium">
                {{ t(`identity.fields.${key}`) }}
              </label>
              <div class="flex flex-wrap gap-2">
                <Input
                  :id="`faker-override-${key}`"
                  :model-value="identityState.overrides[key]"
                  dir="ltr"
                  class="min-w-0 flex-1 font-mono text-xs"
                  spellcheck="false"
                  autocapitalize="off"
                  :placeholder="t('identity.derivedPlaceholder')"
                  @update:model-value="updateOverride(key, String($event))"
                />
                <Button
                  variant="secondary"
                  :aria-label="`${t('identity.randomize')} ${t(`identity.fields.${key}`)}`"
                  @click="randomizeOverride(key)"
                >
                  <Dices aria-hidden="true" />{{ t("identity.randomize") }}
                </Button>
                <Button
                  variant="ghost"
                  :disabled="!identityState.overrides[key]"
                  :aria-label="`${t('identity.resetField')} ${t(`identity.fields.${key}`)}`"
                  @click="updateOverride(key, '')"
                >
                  <RotateCcw aria-hidden="true" />
                </Button>
              </div>
            </div>
          </div>
        </details>
      </div>
    </SectionCard>

    <SectionCard
      plain
      content-class="bg-card text-card-foreground rounded-2xl p-[16px]"
      :title="t('identity.previewTitle')"
      :description="t('identity.previewHelp')"
    >
      <div class="flex flex-wrap items-center gap-3">
        <Select v-if="allTargets.length" v-model="selectedTarget">
          <SelectTrigger
            class="min-h-12 w-full min-w-0 flex-1 sm:w-auto sm:min-w-48"
            :aria-label="t('identity.targetSelect')"
          >
            <SelectValue :placeholder="t('identity.targetSelect')" />
          </SelectTrigger>
          <SelectContent>
            <SelectItem v-for="pkg in allTargets" :key="pkg" :value="pkg">
              <span dir="ltr" class="font-mono text-xs">{{ pkg }}</span>
            </SelectItem>
          </SelectContent>
        </Select>
        <Button
          variant="secondary"
          :disabled="previewLoading || draftTooLarge || !allTargets.length"
          @click="runDerivedPreview"
        >
          <Eye aria-hidden="true" />{{ t("identity.computePreview") }}
        </Button>
      </div>
      <p v-if="previewError" role="alert" class="text-destructive mt-3 text-sm">
        {{ previewError }}
      </p>
      <div v-if="derivedPreview" class="mt-4 flex flex-col gap-3">
        <p v-if="!derivedPreview.has_seed" class="text-muted-foreground text-sm">
          {{ t("identity.noSeedNotice") }}
        </p>
        <div v-else-if="derivedPreview.plan" class="flex flex-col gap-2">
          <p class="text-muted-foreground text-xs" dir="ltr">
            {{ derivedPreview.selected_target }}
          </p>
          <div class="divide-y rounded-xl border">
            <div
              v-for="row in derivedRows"
              :key="row.key"
              class="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-xs"
            >
              <span class="text-muted-foreground font-medium">
                {{ t(`identity.fields.${row.key}`) }}
              </span>
              <div class="flex min-w-0 items-center gap-2">
                <code dir="ltr" class="font-mono [overflow-wrap:anywhere]">
                  {{ row.value || t("identity.disabledSurface") }}
                </code>
                <Button
                  v-if="row.value"
                  variant="ghost"
                  size="sm"
                  class="min-h-12 min-w-12 px-2"
                  :aria-label="`${t('identity.copy')} ${t(`identity.fields.${row.key}`)}`"
                  @click="copyText(`row:${row.key}`, row.value)"
                >
                  <Copy class="size-4" aria-hidden="true" />
                </Button>
              </div>
            </div>
          </div>
          <details v-if="derivedPreview.keymint" class="mt-2 rounded-xl border p-[12px]">
            <summary
              class="flex min-h-12 cursor-pointer items-center text-sm font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              {{ t("identity.keymintExport") }}
            </summary>
            <p class="text-muted-foreground mt-2 text-xs leading-5">{{ t("keymintNote") }}</p>
            <pre
              dir="ltr"
              class="bg-muted mt-2 max-h-64 overflow-auto rounded-xl p-3 font-mono text-xs whitespace-pre-wrap [overflow-wrap:anywhere]"
              >{{ JSON.stringify(derivedPreview.keymint, null, 2) }}</pre>
            <Button
              variant="outline"
              class="mt-2"
              @click="copyText('keymint', JSON.stringify(derivedPreview.keymint, null, 2))"
            >
              <Copy aria-hidden="true" />{{
                copiedKey === "keymint" ? t("identity.copied") : t("identity.copy")
              }}
            </Button>
          </details>
        </div>
      </div>
    </SectionCard>

    <div class="bg-card flex flex-wrap items-center gap-3 rounded-2xl p-[16px]">
      <span
        v-if="dirty"
        role="status"
        class="bg-secondary text-secondary-foreground rounded-full px-3 py-1.5 text-sm"
      >
        {{ t("unsaved") }}
      </span>
      <Button :disabled="busy || draftTooLarge" @click="emit('prepare')">
        {{ t("preview") }}
      </Button>
      <Button variant="ghost" :disabled="busy || !dirty" @click="emit('reload')">
        {{ t("reload") }}
      </Button>
    </div>
  </fieldset>
</template>
