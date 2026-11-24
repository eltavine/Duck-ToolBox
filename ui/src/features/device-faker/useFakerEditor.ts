import { computed, nextTick, onScopeDispose, ref, watch } from "vue"
import { useSessionStorage } from "@vueuse/core"
import { useQuery, useQueryClient } from "@tanstack/vue-query"
import { isDuckError } from "@/core/duckd"
import { fakerApi } from "./api"
import type { Preview } from "./api"
import { useFakerI18n } from "./i18n"
import { readDraft, MAX_CONFIG_BYTES, MAX_DRAFT_BYTES, type Draft } from "./draft"
import { ensureIdentitySeed } from "./profile"

const errorCodes = [
  "engine_failed",
  "configuration_changed",
  "power_changed",
  "global_ack_required",
  "backup_missing",
  "backup_stale",
  "no_targets",
  "standalone_conflict",
  "startup_not_ready",
  "recovery_pending",
  "invalid_config",
  "invalid_package",
  "config_too_large",
  "density_range",
] as const
export function useFakerEditor() {
  const { t } = useFakerI18n()
  const client = useQueryClient()
  const statusKey = ["device-faker.status"] as const
  const status = useQuery({ queryKey: statusKey, queryFn: fakerApi.status })
  const data = computed(() => status.data.value)
  const stored = useSessionStorage<Draft | null>("duck-toolbox/device-faker/draft", null, {
    serializer: { read: readDraft, write: (value) => JSON.stringify(value) },
  })
  const draft = ref("")
  const base = ref("")
  const baseRevision = ref("")
  const initialized = ref(false)
  const draftTooLarge = computed(
    () => new TextEncoder().encode(draft.value).length > MAX_CONFIG_BYTES,
  )
  const dirty = computed(() => draft.value !== base.value)
  const changed = computed(() => !!data.value && baseRevision.value !== data.value.config.revision)
  const preview = ref<Preview | null>(null)
  let previewGeneration = 0
  let powerGeneration = 0
  let disposed = false
  onScopeDispose(() => {
    disposed = true
    previewGeneration++
    powerGeneration++
  })
  const busy = ref(false)
  const stopping = ref(false)
  const error = ref("")
  const errorDetails = ref("")
  const notice = ref("")
  const confirm = ref(false)
  const discard = ref(false)
  const importConfirm = ref(false)
  const pendingFile = ref<Preview | null>(null)
  const previewRegion = ref<HTMLElement>()
  watch(importConfirm, (open) => {
    if (!open) pendingFile.value = null
  })
  function invalidatePreview() {
    previewGeneration++
    preview.value = null
    pendingFile.value = null
    importConfirm.value = false
  }
  watch(
    preview,
    () => {
      confirm.value = false
    },
    { flush: "sync" },
  )
  function message(caught: unknown): string {
    const detail =
      isDuckError(caught) && typeof caught.details === "object" && caught.details !== null
        ? (caught.details as { code?: unknown; params?: Record<string, unknown> })
        : undefined
    const code = errorCodes.find((code) => code === detail?.code)
    return t(`errors.${code ?? "engine_failed"}`, detail?.params)
  }
  watch(
    () => data.value?.config,
    (config, previous) => {
      if (!config) return
      if (previous && config.revision !== previous.revision) invalidatePreview()
      if (!initialized.value) {
        const value = stored.value
        const cached = value && value.content !== config.content ? value : null
        base.value = config.content
        draft.value =
          typeof cached?.content === "string" && typeof cached.revision === "string"
            ? cached.content
            : config.content
        baseRevision.value = cached?.revision || config.revision
        initialized.value = true
        if (value && !cached) stored.value = null
      } else if (!dirty.value || draft.value === config.content) {
        base.value = config.content
        baseRevision.value = config.revision
        draft.value = config.content
        stored.value = null
      }
    },
    { immediate: true },
  )
  watch(
    draft,
    () => {
      invalidatePreview()
      if (initialized.value) {
        stored.value =
          dirty.value && new TextEncoder().encode(draft.value).length <= MAX_DRAFT_BYTES
            ? { content: draft.value, revision: baseRevision.value }
            : null
      }
    },
    { flush: "sync" },
  )
  function appendProfile(content: string) {
    const identity =
      /random_device_id\s*=\s*true/.test(content) && !/(^|\n)\s*\[identity\]/.test(draft.value)
        ? ensureIdentitySeed(content)
        : content
    if (new TextEncoder().encode(draft.value + identity).length > MAX_CONFIG_BYTES) {
      error.value = t("tooLarge")
      return
    }
    draft.value += identity
  }
  async function action(work: () => Promise<unknown>) {
    if (busy.value) return
    busy.value = true
    error.value = ""
    notice.value = ""
    errorDetails.value = ""
    try {
      await work()
    } catch (caught) {
      error.value = message(caught)
      errorDetails.value = String(caught)
    } finally {
      busy.value = false
    }
  }
  async function refresh() {
    await status.refetch()
  }
  async function show(candidate: Preview) {
    preview.value = candidate
    const generation = previewGeneration
    await nextTick()
    if (disposed || generation !== previewGeneration) return
    previewRegion.value?.focus({ preventScroll: true })
    previewRegion.value?.scrollIntoView({ block: "nearest", behavior: "instant" })
  }
  async function requestPreview(request: () => Promise<Preview>) {
    invalidatePreview()
    const generation = previewGeneration
    try {
      const candidate = await request()
      if (disposed || generation !== previewGeneration) return
      if (candidate.revision !== data.value?.config.revision) {
        error.value = t("changed")
        return
      }
      await show(candidate)
    } catch (caught) {
      if (!disposed && generation === previewGeneration) throw caught
    }
  }
  async function prepare() {
    const content = draft.value
    if (new TextEncoder().encode(content).length > MAX_CONFIG_BYTES) {
      error.value = t("tooLarge")
      return
    }
    await requestPreview(() => fakerApi.preview(content))
  }
  async function importLegacy() {
    await requestPreview(fakerApi.importPreview)
  }
  async function restore() {
    await requestPreview(fakerApi.restorePreview)
  }
  async function apply() {
    const candidate = preview.value
    if (!candidate) return
    const submittingDraft = draft.value
    const saved = await fakerApi.apply(candidate, candidate.summary.global_effects)
    if (disposed) {
      await client.invalidateQueries({ queryKey: statusKey, exact: true })
      return
    }
    const currentRevision = data.value?.config.revision
    if (
      currentRevision &&
      currentRevision !== candidate.revision &&
      currentRevision !== saved.revision
    ) {
      await refresh()
      return
    }
    client.setQueryData<Awaited<ReturnType<typeof fakerApi.status>>>(statusKey, (current) =>
      current ? { ...current, config: saved } : current,
    )
    base.value = saved.content
    baseRevision.value = saved.revision
    if (draft.value === submittingDraft) draft.value = saved.content
    stored.value = dirty.value ? { content: draft.value, revision: saved.revision } : null
    invalidatePreview()
    notice.value = t("restartHelp")
    await refresh()
  }
  async function enable() {
    if (!data.value || stopping.value) return
    const generation = ++powerGeneration
    try {
      const enabled = await fakerApi.enable(data.value.config.revision, data.value.stop_revision)
      if (disposed || generation !== powerGeneration) return
      client.setQueryData<Awaited<ReturnType<typeof fakerApi.status>>>(statusKey, (current) =>
        current ? { ...current, ...enabled } : current,
      )
      notice.value = t("restartHelp")
      await refresh()
    } catch (caught) {
      if (!disposed && generation === powerGeneration) throw caught
    }
  }
  async function disable() {
    if (stopping.value) return
    const generation = ++powerGeneration
    stopping.value = true
    error.value = ""
    try {
      const stopped = await fakerApi.disable()
      if (disposed || generation !== powerGeneration) return
      client.setQueryData<Awaited<ReturnType<typeof fakerApi.status>>>(statusKey, (current) =>
        current ? { ...current, ...stopped } : current,
      )
      notice.value = t("stopHelp")
      await refresh()
    } catch (caught) {
      error.value = message(caught)
      errorDetails.value = String(caught)
    } finally {
      stopping.value = false
    }
  }
  function reload() {
    if (!data.value) return
    base.value = data.value.config.content
    baseRevision.value = data.value.config.revision
    draft.value = base.value
    stored.value = null
    invalidatePreview()
  }
  async function loadFile(event: Event) {
    const input = event.target as HTMLInputElement
    const file = input.files?.[0]
    if (!file) return
    input.value = ""
    await action(async () => {
      invalidatePreview()
      const generation = previewGeneration
      const isCurrent = () => !disposed && generation === previewGeneration
      try {
        if (file.size > MAX_CONFIG_BYTES) {
          error.value = t("tooLarge")
          return
        }
        const bytes = await file.arrayBuffer()
        if (!isCurrent()) return
        if (bytes.byteLength > MAX_CONFIG_BYTES) {
          error.value = t("tooLarge")
          return
        }
        let content: string
        try {
          content = new TextDecoder("utf-8", { fatal: true }).decode(bytes)
        } catch {
          error.value = t("errors.invalid_config")
          return
        }
        const candidate = await fakerApi.preview(content)
        if (!isCurrent()) return
        if (candidate.revision !== data.value?.config.revision) {
          error.value = t("changed")
          return
        }
        if (dirty.value) {
          pendingFile.value = candidate
          importConfirm.value = true
        } else await acceptFile(candidate)
      } catch (caught) {
        if (isCurrent()) throw caught
      }
    })
  }
  async function acceptFile(candidate: Preview) {
    draft.value = candidate.content
    await show(candidate)
  }
  async function importFileDraft() {
    const candidate = pendingFile.value
    pendingFile.value = null
    if (!candidate || disposed || busy.value || candidate.revision !== data.value?.config.revision)
      return
    await acceptFile(candidate)
  }
  return {
    status,
    data,
    draft,
    dirty,
    draftTooLarge,
    changed,
    preview,
    busy,
    stopping,
    error,
    errorDetails,
    notice,
    confirm,
    discard,
    previewRegion,
    importConfirm,
    importFileDraft,
    message,
    action,
    refresh,
    prepare,
    importLegacy,
    restore,
    apply,
    enable,
    disable,
    reload,
    loadFile,
    appendProfile,
  }
}
