import { expect, test } from "./fixtures"

test("copies a diagnostic record with reported results and without private input", async ({
  page,
  open,
}) => {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"])
  await open("/play-integrity/diagnostics")
  await page.getByRole("button", { name: "Test history", exact: true }).click()
  await page.getByRole("button", { name: "Import decoded report", exact: true }).click()
  await page.getByLabel("Decoded integrity report JSON", { exact: true }).fill(
    JSON.stringify({
      requestDetails: {
        requestPackageName: "example.privateapp",
        requestHash: "private-request-hash",
        timestampMillis: "1794211200000",
      },
      deviceIntegrity: {
        deviceRecognitionVerdict: ["MEETS_DEVICE_INTEGRITY", "unknown-private-label"],
        deviceAttributes: { sdkVersion: 36 },
      },
      accountDetails: { appLicensingVerdict: "LICENSED", email: "private-account@example.org" },
      appIntegrity: { appRecognitionVerdict: "private-legacy-value", versionCode: 98765 },
      testingDetails: { isTestingResponse: true },
    }),
  )
  await page.locator("#pif-import-source").fill("private-installation-source")
  await page.getByRole("button", { name: "Import decoded report", exact: true }).last().click()
  await page.getByRole("button", { name: "Configuration at recording", exact: true }).click()
  await expect(page.getByText("LICENSED · — · SDK 36", { exact: true })).toBeVisible()
  await page.getByRole("button", { name: "Copy diagnostic report", exact: true }).click()
  await expect(page.getByText("Copied to clipboard", { exact: true })).toBeVisible()
  const json = await page.evaluate(() => navigator.clipboard.readText())
  expect(JSON.parse(json)).toEqual({
    schema_version: 1,
    source: "decoded",
    user_reported: true,
    verdict_verified: false,
    target: "unknown",
    profile_type: "unknown",
    optional_labels: "unknown",
    saved_at_ms: expect.any(Number),
    request: {
      mode: "standard",
      provider: "unknown",
      timestamp_ms: 1794211200000,
      api_error: null,
      http_status: null,
      failure_stage: "unknown",
    },
    results: { basic: "omitted", device: "pass", strong: "omitted" },
    report: {
      labels: ["MEETS_DEVICE_INTEGRITY"],
      other_labels: 1,
      label_state: "present",
      sdk: 36,
      licensing: "LICENSED",
      recognition: null,
      testing_response: true,
    },
  })
  await page.evaluate(() => {
    navigator.clipboard.writeText = () => Promise.reject(new Error("WebView denies clipboard"))
    document.execCommand = () => false
  })
  await page.getByRole("button", { name: "Copy diagnostic report", exact: true }).click()
  await expect(page.getByText("Copying is not available here", { exact: true })).toBeVisible()
})

test("does not let an older rejected copy overwrite the latest report", async ({ page, open }) => {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"])
  const first = "2026-11-17T00:00:00.000Z"
  const second = "2026-11-17T00:01:00.000Z"
  await open("/play-integrity/diagnostics")
  await page.getByRole("button", { name: "Test history", exact: true }).click()
  await page.getByRole("button", { name: "Record a test", exact: true }).click()
  for (const [name, date] of [
    ["First observation", first],
    ["Second observation", second],
  ] as const) {
    await page.clock.setFixedTime(new Date(date))
    await page.getByLabel("Test app or source", { exact: true }).fill(name)
    await page.getByRole("button", { name: "Save observation", exact: true }).click()
    await expect(page.getByText(name, { exact: true })).toBeVisible()
  }

  await page.evaluate(() => {
    const write = navigator.clipboard.writeText.bind(navigator.clipboard)
    const copy = document.execCommand.bind(document)
    document.body.dataset.legacyCopy = "0"
    document.execCommand = (...args) => {
      document.body.dataset.legacyCopy = "1"
      return copy(...args)
    }
    navigator.clipboard.writeText = () => {
      navigator.clipboard.writeText = write
      return new Promise((_, reject) => {
        window.addEventListener("reject-first-copy", () => reject(new Error("Clipboard denied")), {
          once: true,
        })
        document.body.dataset.copyInFlight = "true"
      })
    }
  })
  const copyReport = (name: string) =>
    page
      .getByRole("article")
      .filter({ hasText: name })
      .getByRole("button", { name: "Copy diagnostic report", exact: true })
      .click()
  const clipboardText = () => page.evaluate(() => navigator.clipboard.readText())
  const latestTimestamp = `"saved_at_ms": ${Date.parse(second)}`
  await copyReport("First observation")
  await expect(page.locator("body")).toHaveAttribute("data-copy-in-flight", "true")
  await copyReport("Second observation")
  await expect.poll(clipboardText).toContain(latestTimestamp)
  await page.evaluate(() => window.dispatchEvent(new Event("reject-first-copy")))
  await expect(page.locator("body")).toHaveAttribute("data-legacy-copy", "0")
  expect(await clipboardText()).toContain(latestTimestamp)
})

test("exports the unsaved draft with the correct format without applying it", async ({
  page,
  open,
}) => {
  await open("/play-integrity/config")
  await page.getByRole("button", { name: "Raw text", exact: true }).click()
  await page
    .getByLabel("Configuration", { exact: true })
    .fill(JSON.stringify({ MODEL: "Draft export", "custom.hash": "a#b" }))
  await page.getByRole("button", { name: "Import, export and raw files", exact: true }).click()
  const download = page.waitForEvent("download")
  await page.getByRole("button", { name: "Export", exact: true }).click()
  const file = await download
  expect(file.suggestedFilename()).toBe("custom.pif.json")
  const chunks: Buffer[] = []
  for await (const chunk of (await file.createReadStream())!) chunks.push(Buffer.from(chunk))
  expect(JSON.parse(Buffer.concat(chunks).toString())).toEqual({
    MODEL: "Draft export",
    "custom.hash": "a#b",
  })
  await page.getByRole("link", { name: "Diagnostics", exact: true }).click()
  await page.getByRole("button", { name: "Show field comparison", exact: true }).click()
  await expect(page.locator("dl").getByText("Pixel 9 Pro", { exact: true })).toBeVisible()
})

test("keeps recovery actions available for corrupt snapshots and test history", async ({
  page,
  open,
}) => {
  await open("/play-integrity/config", { query: { "corrupt-pif-library": "1" } })
  await page.getByRole("button", { name: "Saved configurations", exact: true }).click()
  await expect(
    page.getByText("This snapshot could not be read. Other snapshots are available.", {
      exact: true,
    }),
  ).toBeVisible()
  await page.getByRole("button", { name: `Remove: ${"a".repeat(64)}`, exact: true }).click()
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove", exact: true }).click()
  await expect(page.getByText("No saved configurations.", { exact: true })).toBeVisible()
  await open("/play-integrity/diagnostics", { query: { "corrupt-pif-history": "1" } })
  await page.getByRole("button", { name: "Test history", exact: true }).click()
  await expect(page.getByText("Invalid test history fixture", { exact: true })).toBeVisible()
  await page.evaluate(() => {
    const scope = window as unknown as Record<string, unknown>
    const host = scope.ksu as { exec: (shell: string, options: string, callback: string) => void }
    const exec = host.exec.bind(host)
    scope.historyRefetches = 0
    host.exec = (shell, options, callback) => {
      if (shell.includes("'play-integrity' 'record-list'")) {
        scope.historyRefetches = Number(scope.historyRefetches) + 1
      }
      exec(shell, options, callback)
    }
  })
  await page.getByRole("button", { name: "Clear test history", exact: true }).click()
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove", exact: true }).click()
  await expect(page.getByText("No recorded tests.", { exact: true })).toBeVisible()
  expect(
    await page.evaluate(() => (window as unknown as Record<string, unknown>).historyRefetches),
  ).toBe(0)
})

test("can prune a snapshot library over capacity", async ({ page, open }) => {
  await open("/play-integrity/config", { query: { "overfull-pif-library": "1" } })
  await page.getByRole("button", { name: "Saved configurations", exact: true }).click()
  const overflow = page.getByText("Showing up to 12 snapshots. Remove snapshots to see the rest.")
  await expect(overflow).toBeVisible()
  await page.getByRole("button", { name: new RegExp("^Remove: f{63}1$") }).click()
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove", exact: true }).click()
  await expect(overflow).toHaveCount(0)
  await expect(page.getByRole("button", { name: /^Remove: f{63}d$/ })).toBeVisible()
})

test("restoring an unchanged saved configuration replaces an edited form draft", async ({
  page,
  open,
}) => {
  await open("/play-integrity/config")
  await page.getByRole("button", { name: "Preview changes", exact: true }).click()
  await page.getByRole("button", { name: "Apply configuration", exact: true }).click()
  await page.getByLabel("Device model · MODEL", { exact: true }).fill("Unsaved draft")
  await expect(page.getByText("Draft · not applied", { exact: true })).toBeVisible()
  await page.getByRole("button", { name: "Restore previous configuration", exact: true }).click()
  await expect(page.getByLabel("Device model · MODEL", { exact: true })).toHaveValue("Pixel 9 Pro")
  await expect(page.getByText("Draft · not applied", { exact: true })).toHaveCount(0)
})

test("starts with common paired fields and keeps advanced values until explicitly synchronized", async ({
  page,
  open,
}) => {
  await open("/play-integrity/config")
  await expect(page.getByLabel("Device model · MODEL", { exact: true })).toBeVisible()
  await expect(page.getByLabel("System property · ro.product.model", { exact: true })).toBeHidden()
  await page.getByRole("button", { name: "Edit matching properties", exact: true }).click()
  await expect(page.getByLabel("System property · ro.product.model", { exact: true })).toBeVisible()
  await expect(page.getByText("spoofProvider", { exact: true })).toBeHidden()
  await page.getByLabel("Device model · MODEL", { exact: true }).fill("Draft model")
  await page
    .getByLabel("System property · ro.product.model", { exact: true })
    .fill("Keep until asked")
  await page.getByRole("button", { name: "Fill matching properties", exact: true }).click()
  await expect(page.getByLabel("System property · ro.product.model", { exact: true })).toHaveValue(
    "Draft model",
  )
  await page.getByRole("button", { name: "Advanced options", exact: true }).click()
  await page.getByRole("combobox", { name: "Legacy Provider compatibility", exact: true }).click()
  await expect(
    page.getByRole("option", { name: "Not set · default off", exact: true }),
  ).toBeVisible()
  await page.keyboard.press("Escape")
  await page.getByRole("button", { name: "Preview changes", exact: true }).click()
  await expect(page.getByRole("cell", { name: "ro.product.model", exact: true })).toBeVisible()
  await page.getByRole("link", { name: "Diagnostics", exact: true }).click()
  await expect(page.getByRole("button", { name: "Apply configuration", exact: true })).toHaveCount(
    0,
  )
  await page.getByRole("link", { name: "Configuration", exact: true }).click()
  await expect(page.getByRole("cell", { name: "ro.product.model", exact: true })).toBeVisible()
  await page.getByRole("button", { name: "Dismiss preview", exact: true }).click()
  await page.reload()
  await expect(page.getByLabel("Device model · MODEL", { exact: true })).toHaveValue("Pixel 9 Pro")
})

test("saves named drafts and previews them without applying or enabling PIF", async ({
  page,
  open,
}) => {
  await open("/play-integrity/config")
  await page.getByRole("button", { name: "Disable PIF now", exact: true }).click()
  await page.getByLabel("Device model · MODEL", { exact: true }).fill("Saved draft")
  await page.getByRole("button", { name: "Saved configurations", exact: true }).click()
  await page.getByLabel("Configuration name", { exact: true }).fill("My device")
  await page.getByRole("button", { name: "Save draft as snapshot", exact: true }).click()
  await expect(
    page.getByText("Snapshot saved. The active configuration is unchanged."),
  ).toBeVisible()
  await page.getByLabel("Device model · MODEL", { exact: true }).fill("Another draft")
  await page.getByRole("button", { name: "Preview changes: My device", exact: true }).click()
  await expect(page.getByRole("cell", { name: "Saved draft", exact: true })).toBeVisible()
  await expect(page.getByLabel("Device model · MODEL", { exact: true })).toHaveValue(
    "Another draft",
  )
  await expect(
    page
      .getByText(/PIF is disabled\. Configuration and other toolbox features are retained\./)
      .first(),
  ).toBeVisible()
  await page.getByRole("button", { name: "Remove: My device", exact: true }).click()
  await page.getByRole("alertdialog").getByRole("button", { name: "Cancel", exact: true }).click()
  await expect(page.getByText("My device", { exact: true })).toBeVisible()
  await page.getByRole("button", { name: "Remove: My device", exact: true }).click()
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove", exact: true }).click()
  await expect(page.getByText("No saved configurations.", { exact: true })).toBeVisible()
})

test("keeps snapshot writes tracked after closing and reopening the library", async ({
  page,
  open,
}) => {
  await open("/play-integrity/config")
  await page.getByRole("button", { name: "Saved configurations", exact: true }).click()
  await expect(page.getByText("No saved configurations.", { exact: true })).toBeVisible()
  await page.evaluate(() => {
    const scope = window as unknown as Record<string, unknown>
    const host = scope.ksu as {
      exec: (shell: string, options: string, callback: string) => void
    }
    const exec = host.exec.bind(host)
    const calls = { saves: 0, lists: 0, deletes: 0 }
    scope.profileCalls = calls
    host.exec = (shell, options, callback) => {
      if (shell.includes("'play-integrity' 'profile-list'")) calls.lists++
      if (shell.includes("'play-integrity' 'profile-delete'")) calls.deletes++
      if (shell.includes("'play-integrity' 'profile-save'")) {
        calls.saves++
        if (calls.saves === 1) {
          window.addEventListener("release-profile-save", () => exec(shell, options, callback), {
            once: true,
          })
          return
        }
        const respond = scope[callback] as (code: number, stdout: string, stderr: string) => void
        respond(
          1,
          JSON.stringify({
            ok: false,
            api: 1,
            command: "play-integrity.profile-save",
            data: null,
            error: { code: "engine_error", message: "Snapshot write failed" },
          }),
          "",
        )
        return
      }
      exec(shell, options, callback)
    }
  })
  const calls = () =>
    page.evaluate(() => (window as unknown as Record<string, unknown>).profileCalls)
  const name = page.getByLabel("Configuration name", { exact: true })
  const save = page.getByRole("button", { name: "Save draft as snapshot", exact: true })
  await name.fill("First snapshot")
  await save.click()
  await expect.poll(calls).toEqual({ saves: 1, lists: 0, deletes: 0 })
  await name.fill("Next draft")
  await expect(save).toBeDisabled()
  await page.getByRole("button", { name: "Saved configurations", exact: true }).click()
  await expect(name).toHaveCount(0)
  await page.getByRole("button", { name: "Saved configurations", exact: true }).click()
  await name.fill("Next draft")
  await expect(save).toBeDisabled()
  await page.evaluate(() => window.dispatchEvent(new Event("release-profile-save")))
  await expect(page.getByText("First snapshot", { exact: true })).toBeVisible()
  await expect(name).toHaveValue("Next draft")
  await save.click()
  const error = page.getByText("Snapshot write failed", { exact: true })
  await expect(error).toBeVisible()
  await expect(error).toHaveCount(1)
  await expect(name).toHaveValue("Next draft")
  await expect(page.getByText("First snapshot", { exact: true })).toBeVisible()
  await page.getByRole("button", { name: "Remove: First snapshot", exact: true }).click()
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove", exact: true }).click()
  await expect(page.getByText("No saved configurations.", { exact: true })).toBeVisible()
  expect(await calls()).toEqual({ saves: 2, lists: 0, deletes: 1 })
})

test("records manual observations and clearly separates unobserved runtime values", async ({
  page,
  open,
}) => {
  await open("/play-integrity/diagnostics")
  await expect(page.getByText(/Target process values have not been observed/)).toBeVisible()
  await page.getByRole("button", { name: "Show field comparison", exact: true }).click()
  await expect(page.getByText("Current system reading", { exact: true }).first()).toBeVisible()
  await page.getByRole("button", { name: "Test history", exact: true }).click()
  await page.getByRole("button", { name: "Record a test", exact: true }).click()
  await page.getByLabel("Test app or source", { exact: true }).fill("Play Store")
  await page.getByLabel("App version (optional)", { exact: true }).fill("1")
  await page.getByRole("combobox", { name: "Basic", exact: true }).click()
  await page.getByRole("option", { name: "Passed (reported)", exact: true }).click()
  await page.getByRole("button", { name: "Save observation", exact: true }).click()
  await expect(page.getByText("Basic: Passed (reported)", { exact: false })).toBeVisible()
  await page.getByRole("button", { name: "Clear test history", exact: true }).click()
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove", exact: true }).click()
  await expect(page.getByText("No recorded tests.", { exact: true })).toBeVisible()
})

test("keeps history writes pending across a reopened history panel", async ({ page, open }) => {
  await open("/play-integrity/diagnostics")
  const history = page.getByRole("button", { name: "Test history", exact: true })
  const add = page.getByRole("button", { name: "Record a test", exact: true })
  const app = page.getByLabel("Test app or source", { exact: true })
  const save = page.getByRole("button", { name: "Save observation", exact: true })
  const clear = page.getByRole("button", { name: "Clear test history", exact: true })
  await history.click()
  await add.click()
  await app.fill("Existing observation")
  await save.click()
  await expect(page.getByText("Existing observation", { exact: true })).toBeVisible()
  await page.evaluate(() => {
    const scope = window as unknown as Record<string, unknown>
    const host = scope.ksu as { exec: (shell: string, options: string, callback: string) => void }
    const exec = host.exec.bind(host)
    let rejectClear = true
    host.exec = (shell, options, callback) => {
      if (rejectClear && shell.includes("'play-integrity' 'record-clear'")) {
        rejectClear = false
        const respond = scope[callback] as (code: number, stdout: string, stderr: string) => void
        respond(
          1,
          JSON.stringify({
            ok: false,
            api: 1,
            command: "play-integrity.record-clear",
            data: null,
            error: { code: "engine_error", message: "History clear failed" },
          }),
          "",
        )
        return
      }
      if (!shell.includes("'play-integrity' 'record-save'")) {
        exec(shell, options, callback)
        return
      }
      window.addEventListener("release-record-save", () => exec(shell, options, callback), {
        once: true,
      })
      document.body.dataset.historySavePending = "true"
    }
  })
  await app.fill("Pending observation")
  await save.click()
  await expect(page.locator("body")).toHaveAttribute("data-history-save-pending", "true")
  await history.click()
  await expect(clear).toHaveCount(0)
  await history.click()
  await expect(clear).toBeDisabled()
  await add.click()
  await app.fill("Next draft")
  await expect(save).toBeDisabled()
  await page.evaluate(() => window.dispatchEvent(new Event("release-record-save")))
  await expect(page.getByText("Pending observation", { exact: true })).toBeVisible()
  await expect(app).toHaveValue("Next draft")
  await expect(save).toBeEnabled()
  await clear.click()
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove", exact: true }).click()
  await expect(page.getByText("History clear failed", { exact: true })).toBeVisible()
  await expect(page.getByText("Pending observation", { exact: true })).toBeVisible()
  await expect(clear).toBeEnabled()
  await clear.click()
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove", exact: true }).click()
  await expect(page.getByText("No recorded tests.", { exact: true })).toBeVisible()
})

test("shows dated sources without turning community reports into pass rules", async ({
  page,
  open,
}) => {
  await open("/play-integrity/license", { theme: "dark" })
  const selected = page.getByRole("link", { name: "Licenses", exact: true })
  await expect(selected).toBeInViewport()
  await expect(page.getByText("Last checked · 2026-11-28", { exact: true })).toBeVisible()
  await page.getByRole("button", { name: "Community observations", exact: true }).click()
  await expect(
    page.getByText(/neither a universal Pixel ban nor an API 32–35 pass rule is established/),
  ).toBeVisible()
  await page.getByRole("button", { name: "Google requirements", exact: true }).click()
  await expect(
    page.getByText(/First shipped API is different from the running OS version/),
  ).toBeVisible()
})
