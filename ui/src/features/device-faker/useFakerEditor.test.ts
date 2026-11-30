import { QueryClient, VueQueryPlugin } from "@tanstack/vue-query"
import { flushPromises, mount } from "@vue/test-utils"
import { afterEach, beforeEach, expect, it, vi } from "vitest"
import { defineComponent, h } from "vue"
import { fakerApi, type Preview } from "./api"
import { useFakerEditor } from "./useFakerEditor"

vi.mock("./i18n", () => ({ useFakerI18n: () => ({ t: (key: string) => key }) }))
vi.mock("./api", () => ({
  fakerApi: {
    status: vi.fn(),
    preview: vi.fn(),
    importPreview: vi.fn(),
    restorePreview: vi.fn(),
    enable: vi.fn(),
    apply: vi.fn(),
    disable: vi.fn(),
  },
}))
const cleanups: (() => void)[] = []
const content = '[[apps]]\npackage="com.example.app"\nmodel="Phone"\n'
const candidate: Preview = {
  content,
  revision: "saved",
  summary: {
    templates: [],
    targets: ["com.example.app"],
    warnings: [],
    global_effects: false,
  },
}
beforeEach(() => {
  vi.resetAllMocks()
  sessionStorage.clear()
  vi.mocked(fakerApi.status).mockResolvedValue({
    enabled: true,
    stop_revision: "initial",
    parent_active: true,
    startup_ready: true,
    startup_failed: false,
    startup_error: null,
    cleanup_pending: false,
    global_recovery_requires_reboot: false,
    payload_installed: true,
    payload_active: true,
    payload_pending: false,
    conflict: false,
    injection_verified: false,
    legacy_available: false,
    installed_module_version: null,
    upstream_revision: "test",
    config: { ...candidate, error: null },
  })
})
afterEach(() => cleanups.splice(0).forEach((cleanup) => cleanup()))
async function setup() {
  let editor!: ReturnType<typeof useFakerEditor>
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  const wrapper = mount(
    defineComponent({
      setup() {
        editor = useFakerEditor()
        return () => h("div")
      },
    }),
    { global: { plugins: [[VueQueryPlugin, { queryClient: client }]] } },
  )
  cleanups.push(() => {
    wrapper.unmount()
    client.clear()
  })
  await flushPromises()
  return { editor, wrapper, client }
}
function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((done) => {
    resolve = done
  })
  return { promise, resolve }
}

function uploadEvent(bytes: Uint8Array | Promise<Uint8Array>) {
  return {
    target: { files: [{ size: 40, arrayBuffer: () => Promise.resolve(bytes) }] },
  } as unknown as Event
}

it("discards an uploaded file whose read outlasts an edit", async () => {
  const { editor } = await setup()
  const pending = deferred<Uint8Array>()
  const upload = editor.loadFile(uploadEvent(pending.promise))
  editor.draft.value = content + "# Edit during file read\n"
  pending.resolve(new TextEncoder().encode("# Older file\n"))
  await upload
  expect(fakerApi.preview).not.toHaveBeenCalled()
  expect(editor.draft.value).toContain("# Edit during file read")
  expect(editor.importConfirm.value).toBe(false)
})

it("rejects invalid UTF-8 without sending or replacing the draft", async () => {
  const { editor } = await setup()
  await editor.loadFile(uploadEvent(Uint8Array.of(0xff)))
  expect(editor.error.value).toBe("errors.invalid_config")
  expect(fakerApi.preview).not.toHaveBeenCalled()
  expect(editor.draft.value).toBe(content)
})

it("closes a pending upload confirmation when the saved revision changes", async () => {
  const { editor } = await setup()
  const nextDraft = content + "# Unsaved\n"
  editor.draft.value = nextDraft
  const uploaded = content + "# Uploaded\n"
  vi.mocked(fakerApi.preview).mockResolvedValue({ ...candidate, content: uploaded })
  await editor.loadFile(uploadEvent(new TextEncoder().encode(uploaded)))
  expect(editor.importConfirm.value).toBe(true)
  vi.mocked(fakerApi.status).mockResolvedValue({
    ...(await fakerApi.status()),
    config: { ...candidate, revision: "external", error: null },
  })
  await editor.refresh()
  await flushPromises()
  expect(editor.importConfirm.value).toBe(false)
  await editor.importFileDraft()
  expect(editor.draft.value).toBe(nextDraft)
  expect(editor.preview.value).toBeNull()
})

it("drops the cached copy when it already matches the saved configuration", async () => {
  sessionStorage.setItem(
    "duck-toolbox/device-faker/draft",
    JSON.stringify({ content, revision: "old" }),
  )
  const { editor } = await setup()
  expect(editor.changed.value).toBe(false)
  expect(editor.draft.value).toBe(content)
  expect(sessionStorage.getItem("duck-toolbox/device-faker/draft")).toBeNull()
})

it("marks a draft clean when a refreshed saved configuration matches it", async () => {
  const { editor } = await setup()
  const edited = content + "# Saved elsewhere\n"
  editor.draft.value = edited
  vi.mocked(fakerApi.status).mockResolvedValue({
    ...(await fakerApi.status()),
    config: { ...candidate, content: edited, revision: "external", error: null },
  })
  await editor.refresh()
  await flushPromises()
  expect(editor.draft.value).toBe(edited)
  expect(editor.dirty.value).toBe(false)
  expect(editor.changed.value).toBe(false)
  expect(sessionStorage.getItem("duck-toolbox/device-faker/draft")).toBeNull()
})

it("clears a prior preview when a new request is based on another revision", async () => {
  const { editor } = await setup()
  vi.mocked(fakerApi.preview).mockResolvedValue(candidate)
  await editor.prepare()
  expect(editor.preview.value).toEqual(candidate)
  vi.mocked(fakerApi.restorePreview).mockResolvedValue({ ...candidate, revision: "external" })
  await editor.restore()
  expect(editor.preview.value).toBeNull()
  expect(editor.error.value).toBe("changed")
})

it.each(["prepare", "importLegacy", "restore"] as const)(
  "discards %s results after a draft changes and changes back",
  async (operation) => {
    const { editor } = await setup()
    const pending = deferred<Preview>()
    vi.mocked(fakerApi.preview).mockReturnValue(pending.promise)
    vi.mocked(fakerApi.importPreview).mockReturnValue(pending.promise)
    vi.mocked(fakerApi.restorePreview).mockReturnValue(pending.promise)
    const requesting = editor[operation]()
    editor.draft.value = "changed"
    editor.draft.value = content
    pending.resolve(candidate)
    await requesting
    expect(editor.preview.value).toBeNull()
  },
)
it("does not publish a preview after its page is closed", async () => {
  const { editor, wrapper } = await setup()
  const pending = deferred<Preview>()
  vi.mocked(fakerApi.preview).mockReturnValue(pending.promise)
  const requesting = editor.prepare()
  wrapper.unmount()
  pending.resolve(candidate)
  await requesting
  expect(editor.preview.value).toBeNull()
})
it.each([false, true])(
  "external changes close an obsolete apply confirmation (dirty=%s)",
  async (dirty) => {
    const { editor } = await setup()
    const draft = dirty ? content + "# unsaved\n" : content
    editor.draft.value = draft
    vi.mocked(fakerApi.preview).mockResolvedValue({ ...candidate, content: draft })
    await editor.prepare()
    editor.confirm.value = true
    const updated = {
      ...candidate,
      content: content + "# external change\n",
      revision: "external",
      error: null,
    }
    vi.mocked(fakerApi.status).mockResolvedValue({ ...(await fakerApi.status()), config: updated })
    await editor.refresh()
    await flushPromises()
    expect(editor.draft.value).toBe(dirty ? draft : updated.content)
    expect(editor.preview.value).toBeNull()
    expect(editor.confirm.value).toBe(false)
    expect(fakerApi.apply).not.toHaveBeenCalled()
  },
)
it("a save acknowledgement preserves edits made while it was pending", async () => {
  const { editor } = await setup()
  editor.preview.value = candidate
  const pending = deferred<Awaited<ReturnType<typeof fakerApi.apply>>>()
  vi.mocked(fakerApi.apply).mockReturnValue(pending.promise)
  const applying = editor.apply()
  editor.draft.value = content + "# later edit\n"
  const saved = { ...candidate, revision: "new-revision", error: null }
  vi.mocked(fakerApi.status).mockResolvedValue({ ...(await fakerApi.status()), config: saved })
  pending.resolve(saved)
  await applying
  expect(editor.draft.value).toBe(content + "# later edit\n")
  expect(editor.dirty.value).toBe(true)
  expect(JSON.parse(sessionStorage.getItem("duck-toolbox/device-faker/draft")!)).toEqual({
    content: editor.draft.value,
    revision: "new-revision",
  })
})

it("a save completing after navigation preserves the shared cache and the next draft", async () => {
  const { editor, wrapper, client } = await setup()
  editor.preview.value = candidate
  const pending = deferred<Awaited<ReturnType<typeof fakerApi.apply>>>()
  vi.mocked(fakerApi.apply).mockReturnValue(pending.promise)
  const applying = editor.apply()
  wrapper.unmount()
  const nextStatus = {
    ...(await fakerApi.status()),
    config: { ...candidate, revision: "next-page", error: null },
  }
  client.setQueryData(["device-faker.status"], nextStatus)
  const nextDraft = JSON.stringify({ content: "# another page", revision: "saved" })
  sessionStorage.setItem("duck-toolbox/device-faker/draft", nextDraft)
  pending.resolve({ ...candidate, revision: "new-revision", error: null })
  await applying
  expect(client.getQueryData(["device-faker.status"])).toEqual(nextStatus)
  expect(sessionStorage.getItem("duck-toolbox/device-faker/draft")).toBe(nextDraft)
})

it("does not publish a save acknowledgement over a newer saved revision", async () => {
  const { editor } = await setup()
  editor.preview.value = candidate
  const pending = deferred<Awaited<ReturnType<typeof fakerApi.apply>>>()
  vi.mocked(fakerApi.apply).mockReturnValue(pending.promise)
  const applying = editor.apply()
  const external = {
    ...candidate,
    content: content + "# Later configuration\n",
    revision: "external",
    error: null,
  }
  vi.mocked(fakerApi.status).mockResolvedValue({ ...(await fakerApi.status()), config: external })
  await editor.refresh()
  await flushPromises()
  pending.resolve({
    ...candidate,
    content: content + "# Earlier save\n",
    revision: "earlier",
    error: null,
  })
  await applying
  expect(editor.data.value?.config).toEqual(external)
  expect(editor.draft.value).toBe(external.content)
  expect(editor.notice.value).toBe("")
})
it("retains an acknowledged stop when status readback fails", async () => {
  const { editor } = await setup()
  vi.mocked(fakerApi.disable).mockResolvedValue({ enabled: false, stop_revision: "stopped" })
  vi.mocked(fakerApi.status).mockRejectedValue(new Error("readback unavailable"))
  await editor.disable()
  expect(editor.data.value?.enabled).toBe(false)
  expect(editor.data.value?.stop_revision).toBe("stopped")
  expect(editor.notice.value).toBe("stopHelp")
  expect(editor.status.isError.value).toBe(true)
})

it("retains an acknowledged enable when status readback fails", async () => {
  const initial = { ...(await fakerApi.status()), enabled: false }
  vi.mocked(fakerApi.status).mockResolvedValue(initial)
  const { editor } = await setup()
  vi.mocked(fakerApi.enable).mockResolvedValue({ enabled: true, stop_revision: "initial" })
  vi.mocked(fakerApi.status).mockRejectedValue(new Error("readback unavailable"))
  await editor.enable()
  expect(editor.data.value?.enabled).toBe(true)
  expect(editor.notice.value).toBe("restartHelp")
  expect(editor.status.isError.value).toBe(true)
})

it.each([true, false])(
  "a delayed enable result cannot replace a later stop (success=%s)",
  async (success) => {
    const initial = { ...(await fakerApi.status()), enabled: false }
    vi.mocked(fakerApi.status).mockResolvedValue(initial)
    const { editor } = await setup()
    const pending = deferred<{ enabled: boolean; stop_revision: string }>()
    vi.mocked(fakerApi.enable).mockReturnValue(
      pending.promise.then((value) => {
        if (!success) throw new Error("obsolete enable failed")
        return value
      }),
    )
    const enabling = editor.action(editor.enable)
    vi.mocked(fakerApi.disable).mockResolvedValue({ enabled: false, stop_revision: "stopped" })
    vi.mocked(fakerApi.status).mockResolvedValue({ ...initial, stop_revision: "stopped" })
    await editor.disable()
    pending.resolve({ enabled: true, stop_revision: "initial" })
    await enabling
    expect(editor.data.value?.enabled).toBe(false)
    expect(editor.data.value?.stop_revision).toBe("stopped")
    expect(editor.notice.value).toBe("stopHelp")
    expect(editor.error.value).toBe("")
  },
)

it("strips root apps = [] and preserves top-level keys when appending a profile", async () => {
  const { editor } = await setup()
  editor.draft.value =
    'debug = false\ndefault_force_denylist_unmount = false\napps = []\n\n[templates.phone]\npackages = ["com.example.one"]\nmodel = "Pixel 9"\n'
  editor.appendProfile(
    '\n[[apps]]\npackage = "com.example.two"\nrandom_device_id = true\nmodel = "Pixel 7"\n',
  )
  expect(editor.draft.value).not.toMatch(/^apps\s*=/m)
  expect(editor.draft.value.indexOf("debug = false")).toBeLessThan(
    editor.draft.value.indexOf("[identity]"),
  )
  expect(editor.draft.value).toContain("[[apps]]")
  expect(editor.draft.value).toContain('package = "com.example.two"')
})
