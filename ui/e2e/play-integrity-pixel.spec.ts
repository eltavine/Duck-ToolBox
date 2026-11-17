import { expect, test } from "./fixtures"

test("uses the catalog default and disables fetching when there are no devices", async ({
  page,
  open,
}) => {
  const device = page.getByRole("combobox", { name: "Pixel device", exact: true })
  const fetch = page.getByRole("button", { name: "Fetch Pixel builds", exact: true })
  await open("/play-integrity/generate", { query: { "pixel-default": "stallion" } })
  await expect(device).toHaveText("Pixel 10a")
  await expect(fetch).toBeEnabled()
  await open("/play-integrity/generate", { query: { "pixel-empty": "1" } })
  await expect(device).toBeDisabled()
  await expect(fetch).toBeDisabled()
  await expect(
    page.getByRole("status").filter({ hasText: "The catalog contains no devices." }),
  ).toBeVisible()
})

test("initializing the device selector keeps an existing configuration preview", async ({
  page,
  open,
}) => {
  await open("/play-integrity/config", { query: { "pixel-default": "missing" } })
  await page.getByRole("button", { name: "Preview changes", exact: true }).click()
  const apply = page.getByRole("button", { name: "Apply configuration", exact: true })
  await expect(apply).toBeVisible()
  await page.getByRole("link", { name: "Fingerprints", exact: true }).click()
  await expect(page.getByRole("combobox", { name: "Pixel device", exact: true })).toHaveText(
    "Pixel 11",
  )
  await expect(apply).toBeVisible()
})

test.describe("Canary date-only metadata", () => {
  test.use({ timezoneId: "America/Los_Angeles" })
  for (const [locale, generate, released, expiry] of [
    ["en", "Generate fingerprint", "Oct 1, 2026", "Nov 12, 2026"],
    ["zh-CN", "生成指纹", "2026年10月1日", "2026年11月12日"],
    ["ar", "إنشاء بصمة", "1 أكتوبر 2026", "12 نوفمبر 2026"],
  ] as const) {
    test(`localizes dates without shifting the release day in ${locale}`, async ({
      page,
      open,
    }, testInfo) => {
      await page.setViewportSize({ width: 320, height: 800 })
      await open("/play-integrity/generate", { locale, query: { "pif-enabled": "1" } })
      await page.getByRole("button", { name: generate, exact: true }).click()
      await expect(page.getByText(released, { exact: true })).toBeVisible()
      await expect(page.getByText(expiry, { exact: true })).toBeVisible()
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
        320,
      )
      await page.screenshot({ path: testInfo.outputPath("canary-dates.png"), fullPage: true })
    })
  }
})

test("searches new, fold, tablet and legacy Pixel models by name or codename", async ({
  page,
  open,
}) => {
  await open("/play-integrity/generate")
  const search = page.getByRole("searchbox", { name: "Search model or codename", exact: true })
  const device = page.getByRole("combobox", { name: "Pixel device", exact: true })
  for (const [query, model] of [
    [" YOGI ", "Pixel 11 Pro Fold"],
    ["10a", "Pixel 10a"],
    ["felix", "Pixel Fold"],
    ["Tablet", "Pixel Tablet"],
    ["sailfish", "Pixel"],
  ]) {
    await search.fill(query!)
    await device.click()
    await expect(page.getByRole("option")).toHaveCount(1)
    await page.keyboard.press("ArrowDown")
    await page.keyboard.press("Enter")
    await expect(device).toHaveText(model!)
  }
  await search.fill("unknown-device")
  await expect(page.getByRole("status").filter({ hasText: "No matching devices" })).toBeVisible()
  await expect(device).toBeDisabled()
  await expect(device).toHaveText("Pixel")
  await search.fill("")
  await expect(device).toBeEnabled()
})

test("changing device, incremental or refetching invalidates the previous Pixel candidate", async ({
  page,
  open,
}) => {
  await open("/play-integrity/generate")
  const fetch = page.getByRole("button", { name: "Fetch Pixel builds", exact: true })
  const preview = page.getByRole("button", { name: "Preview selected fingerprint", exact: true })
  const apply = page.getByRole("button", { name: "Apply configuration", exact: true })
  await fetch.click()
  await preview.click()
  await expect(apply).toBeVisible()
  await page
    .getByRole("searchbox", { name: "Search model or codename", exact: true })
    .fill("stallion")
  await page.getByRole("combobox", { name: "Pixel device", exact: true }).click()
  await page.getByRole("option", { name: "Pixel 10a · stallion", exact: true }).click()
  await expect(apply).toHaveCount(0)
  await expect(preview).toHaveCount(0)
  await fetch.click()
  await preview.click()
  await expect(page.getByRole("cell", { name: "Pixel 10a", exact: true }).first()).toBeVisible()
  await expect(apply).toBeVisible()
  await page.getByRole("combobox", { name: "Release build", exact: true }).click()
  await page.getByRole("option", { name: "RELEASE.1 / 1233 · Android 16", exact: true }).click()
  await expect(apply).toHaveCount(0)
  await preview.click()
  await expect(
    page.getByRole("cell", {
      name: "google/stallion/stallion:16/RELEASE.1/1233:user/release-keys",
      exact: true,
    }),
  ).toBeVisible()
  await fetch.click()
  await expect(apply).toHaveCount(0)
})

test("fetches Pixel 6a by default and saves a candidate without applying", async ({
  page,
  open,
}) => {
  await open("/play-integrity/generate")
  await expect(page.getByRole("combobox", { name: "Pixel device", exact: true })).toHaveText(
    "Pixel 6a",
  )
  await page.getByRole("button", { name: "Fetch Pixel builds", exact: true }).click()
  await expect(
    page.getByText("google/bluejay/bluejay:16/RELEASE.1/1234:user/release-keys", { exact: true }),
  ).toBeVisible()
  await page.getByRole("button", { name: "Preview selected fingerprint", exact: true }).click()
  await expect(page.getByText(/candidate leaves it unset/)).toBeVisible()
  await page.getByLabel("Configuration name", { exact: true }).fill("Pixel 6a release")
  await page.getByRole("button", { name: "Save draft as snapshot", exact: true }).click()
  await page.getByRole("button", { name: "Dismiss preview", exact: true }).click()
  await page.getByRole("link", { name: "Configuration", exact: true }).click()
  await expect(page.getByLabel("Device model · MODEL", { exact: true })).toHaveValue("Pixel 9 Pro")
  await page.getByRole("button", { name: "Saved configurations", exact: true }).click()
  await expect(page.getByText("Pixel 6a release", { exact: true })).toBeVisible()
})

for (const [locale, fetch, preview, warning] of [
  [
    "en",
    "Fetch Pixel builds",
    "Preview selected fingerprint",
    "This older source record identifies only the device and build.",
  ],
  ["zh-CN", "获取 Pixel 构建", "预览所选指纹", "此旧版来源记录仅包含设备代号和构建号"],
  [
    "ar",
    "جلب إصدارات Pixel",
    "معاينة البصمة المحددة",
    "يحدد سجل المصدر القديم هذا الجهاز والإصدار فقط.",
  ],
] as const) {
  test(`keeps legacy Pixel provenance readable and identified in ${locale}`, async ({
    page,
    open,
  }, testInfo) => {
    await page.setViewportSize({ width: 320, height: 800 })
    await open("/play-integrity/generate", { locale, query: { "legacy-pixel-source": "1" } })
    await page.getByRole("button", { name: fetch, exact: true }).click()
    await page.getByRole("button", { name: preview, exact: true }).click()
    await expect(page.getByRole("status").filter({ hasText: warning })).toBeVisible()
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(320)
    await page.screenshot({ path: testInfo.outputPath("legacy-pixel-source.png"), fullPage: true })
  })
}

test("prepares three overrides in a draft and shows pending process activation after apply", async ({
  page,
  open,
}) => {
  await open("/play-integrity/config")
  await page.getByText("Advanced options", { exact: true }).click()
  const full = page.getByRole("switch", { name: "Full injection", exact: true })
  await expect(full).toBeChecked()
  await full.click()
  await expect(full).not.toBeChecked()
  const provider = page.getByRole("combobox", {
    name: "Legacy Provider compatibility",
    exact: true,
  })
  await provider.click()
  await page.getByRole("option", { name: "1 · On", exact: true }).click()
  await page.getByRole("button", { name: "Prepare all three overrides", exact: true }).click()
  await expect(full).toBeChecked()
  await expect(provider).toHaveText("1 · On")
  await page.getByRole("button", { name: "Preview changes", exact: true }).click()
  await expect(page.getByRole("cell", { name: "spoofVendingBuild", exact: true })).toBeVisible()
  await page.getByRole("button", { name: "Apply configuration", exact: true }).click()
  await expect(
    page
      .getByText("Configuration saved. Restart PI processes to load the new values.", {
        exact: true,
      })
      .first(),
  ).toBeVisible()
  await page.getByRole("link", { name: "Status", exact: true }).click()
  await expect(
    page
      .getByText("Configuration saved. Restart PI processes to load the new values.", {
        exact: true,
      })
      .first(),
  ).toBeVisible()
})

test("partition changes require another preview before synchronization", async ({ page, open }) => {
  await open("/play-integrity/config")
  await page.getByRole("button", { name: "Preview changes", exact: true }).click()
  const sync = page.getByRole("checkbox", { name: /Also apply this keystore patch policy/ })
  await page.getByRole("textbox", { name: "Vendor patch", exact: true }).fill("2026-09-05")
  await expect(sync).toBeDisabled()
  await page.getByRole("button", { name: "Update patch preview", exact: true }).click()
  await expect(sync).toBeEnabled()
  await sync.check()
  await page.getByRole("button", { name: "Apply configuration", exact: true }).click()
  await expect(page.getByText(/Reboot the device to finish activation/).first()).toBeVisible()
  await page.getByRole("link", { name: "Diagnostics", exact: true }).click()
  await page.getByRole("button", { name: "Engine logs and process restart", exact: true }).click()
  await page.getByRole("button", { name: "Restart PI processes", exact: true }).first().click()
  await expect(page.getByText(/Reboot the device to finish activation/).first()).toBeVisible()
})

test("imports decoded report without treating omitted labels as failed", async ({ page, open }) => {
  await open("/play-integrity/diagnostics")
  await page.getByRole("button", { name: "Test history", exact: true }).click()
  await page.getByRole("button", { name: "Import decoded report", exact: true }).click()
  await page.getByLabel("Decoded integrity report JSON", { exact: true }).fill(
    JSON.stringify({
      requestDetails: {
        requestPackageName: "example.checker",
        requestHash: "binding-value",
        timestampMillis: "1794211200000",
      },
      deviceIntegrity: { deviceRecognitionVerdict: ["MEETS_DEVICE_INTEGRITY"] },
    }),
  )
  await page.getByRole("button", { name: "Import decoded report", exact: true }).last().click()
  await expect(page.getByText("example.checker", { exact: true })).toBeVisible()
  await expect(page.getByText(/Strong: Not returned · reason unknown/)).toBeVisible()
  await expect(page.getByText(/were captured when this report was imported/)).toBeVisible()
  await expect(page.getByText(/Record saved at/).first()).toBeVisible()
  await page.getByRole("button", { name: "Configuration at recording", exact: true }).click()
  await expect(page.getByText(/Local snapshot time/).first()).toBeVisible()
  await expect(page.getByText(/Request type · Standard/)).toBeVisible()
  await expect(page.getByText(/Reported request time/)).toBeVisible()
})

test("keeps decoded report metadata scoped to the current import", async ({ page, open }) => {
  await open("/play-integrity/diagnostics")
  await page.getByRole("button", { name: "Test history", exact: true }).click()
  await page.getByRole("button", { name: "Import decoded report", exact: true }).click()
  const submit = page.getByRole("button", { name: "Import decoded report", exact: true }).last()
  const input = page.getByLabel("Decoded integrity report JSON", { exact: true })
  const source = page.getByLabel("Test app installation source (optional)", { exact: true })
  const target = page.getByRole("combobox", { name: "Tested device", exact: true })
  const optionalLabels = page.getByRole("combobox", {
    name: "Optional labels requested",
    exact: true,
  })
  await source.fill("reported source")
  await target.click()
  await page.getByRole("option", { name: "Another device", exact: true }).click()
  await optionalLabels.click()
  await page.getByRole("option", { name: "Strong only", exact: true }).click()
  await input.fill("private-paste-excerpt")
  await submit.click()
  await expect(page.getByText("Paste a decoded report in valid JSON format.")).toBeVisible()
  await expect(page.getByText(/private-paste-excerpt/)).toHaveCount(0)
  await expect(source).toHaveValue("reported source")
  await expect(target).toHaveText("Another device")
  await input.fill(
    JSON.stringify({
      requestDetails: { requestPackageName: "example.metadata" },
      deviceIntegrity: {
        deviceRecognitionVerdict: ["MEETS_BASIC_INTEGRITY", "private-label-excerpt"],
      },
    }),
  )
  await submit.click()
  const record = page.getByRole("article").filter({ hasText: "example.metadata" })
  await expect(record.getByText(/MEETS_BASIC_INTEGRITY, Unknown \(1\)/)).toBeVisible()
  await expect(record.getByText(/private-label-excerpt/)).toHaveCount(0)
  await expect(record.getByText(/whether all missing optional labels were eligible/)).toBeVisible()
  await expect(input).toHaveValue("")
  await expect(source).toHaveValue("")
  await expect(target).toHaveText("Unknown")
  await expect(optionalLabels).toHaveText("Unknown")
})

test("distinguishes absent labels, an empty test response, and a failed request", async ({
  page,
  open,
}) => {
  await open("/play-integrity/diagnostics")
  await page.getByRole("button", { name: "Test history", exact: true }).click()
  await page.getByRole("button", { name: "Import decoded report", exact: true }).click()
  const importButton = page
    .getByRole("button", { name: "Import decoded report", exact: true })
    .last()
  const input = page.getByLabel("Decoded integrity report JSON", { exact: true })
  await input.fill(
    JSON.stringify({
      requestDetails: { requestPackageName: "example.missing" },
      deviceIntegrity: {},
    }),
  )
  await importButton.click()
  await expect(page.getByText("Device label field omitted", { exact: true })).toBeVisible()
  await input.fill(
    JSON.stringify({
      requestDetails: { requestPackageName: "example.test" },
      deviceIntegrity: { deviceRecognitionVerdict: [] },
      testingDetails: { isTestingResponse: true },
    }),
  )
  await importButton.click()
  await expect(page.getByText("Device label array empty", { exact: true })).toBeVisible()
  await expect(page.getByText("Play Console test response", { exact: true })).toBeVisible()

  await page.getByRole("button", { name: "Record a test", exact: true }).click()
  await page.getByLabel("Test app or source", { exact: true }).fill("example.request")
  await page.getByRole("combobox", { name: "Request type", exact: true }).click()
  await page.getByRole("option", { name: "Standard", exact: true }).click()
  await page.getByLabel("API error code", { exact: true }).fill("-19")
  await page.getByRole("button", { name: "Save observation", exact: true }).click()
  await expect(
    page.getByText(/No verdict for this request.*Standard token provider is invalid/),
  ).toBeVisible()

  await page.getByLabel("API error code", { exact: true }).clear()
  await page.getByLabel("Test app or source", { exact: true }).fill("example.appcheck")
  await page.getByLabel("HTTP status", { exact: true }).fill("403")
  await page.getByRole("combobox", { name: "Failure stage", exact: true }).click()
  await page.getByRole("option", { name: "Firebase App Check exchange", exact: true }).click()
  await page.getByRole("button", { name: "Save observation", exact: true }).click()
  await expect(
    page.getByText(/Firebase App Check exchange · HTTP 403 · No verdict for this request/),
  ).toBeVisible()
})

test("shows separate boot observations and imports an attestation summary", async ({
  page,
  open,
}) => {
  await open("/play-integrity/diagnostics")
  await page.getByRole("button", { name: "System boot and patch readings", exact: true }).click()
  await expect(
    page.getByText(/Kernel boot parameters and Android properties disagree/),
  ).toBeVisible()
  await page
    .getByRole("button", { name: "Independent Key Attestation evidence", exact: true })
    .click()
  const input = page.getByLabel("Attestation verification summary JSON", { exact: true })
  const report = {
    verification_site: "independent",
    checked_at: "2026-11-12T10:00:00Z",
    chain_signatures: "pass",
    trust_anchor: "pass",
    validity: "fail",
    revocation: "not_checked",
    os_patch_level: "202609",
  }
  await input.fill(JSON.stringify(report))
  await page.getByRole("button", { name: "Display attestation summary", exact: true }).click()
  await expect(page.getByText("Separate verifier", { exact: true })).toBeVisible()
  await expect(page.getByText("202609", { exact: true })).toBeVisible()
  await input.fill(JSON.stringify({ ...report, vendor_patch_level: "20260230" }))
  await page.getByRole("button", { name: "Display attestation summary", exact: true }).click()
  await expect(
    page.getByRole("alert").filter({ hasText: "Invalid attestation summary" }),
  ).toBeVisible()
  await expect(page.getByText("Separate verifier", { exact: true })).toHaveCount(0)
  await input.fill(JSON.stringify({ ...report, private_key: "not part of a summary" }))
  await page.getByRole("button", { name: "Display attestation summary", exact: true }).click()
  await expect(
    page.getByRole("alert").filter({ hasText: "Invalid attestation summary" }),
  ).toBeVisible()
})

test("reads RKP HAL metadata without treating bridge files as CSR support", async ({
  page,
  open,
}) => {
  await open("/play-integrity/diagnostics", { query: { rkp: "hal-v3" } })
  await page.getByRole("button", { name: "RKP HAL capabilities", exact: true }).click()
  await page.getByRole("button", { name: "Check again", exact: true }).click()
  await expect(page.getByText("V1 AIDL bridge files · Yes", { exact: true })).toBeVisible()
  await expect(page.getByText("Removed by HAL", { exact: true })).toBeVisible()
  await expect(
    page.getByText("AIDL strongbox · Reported HAL version", { exact: true }),
  ).toBeVisible()
})

test("disables RKP diagnostics when the installed module lacks the feature", async ({
  page,
  open,
}) => {
  await open("/play-integrity/diagnostics", { query: { "missing-feature": "rkp-device" } })
  await page.getByRole("button", { name: "RKP HAL capabilities", exact: true }).click()
  await expect(page.getByRole("status").filter({ hasText: "Not in this build" })).toBeVisible()
  await expect(page.getByRole("button", { name: "Check again", exact: true })).toHaveCount(0)
})

test("compares two verdicts and can reverse the baseline", async ({ page, open }) => {
  await page.clock.setFixedTime(new Date("2026-11-14T11:00:00Z"))
  await open("/play-integrity/diagnostics")
  await page.getByRole("button", { name: "Test history", exact: true }).click()
  await page.getByRole("button", { name: "Import decoded report", exact: true }).click()
  for (const [app, label] of [
    ["example.baseline", "MEETS_BASIC_INTEGRITY"],
    ["example.comparison", "MEETS_DEVICE_INTEGRITY"],
  ]) {
    await page.getByLabel("Decoded integrity report JSON", { exact: true }).fill(
      JSON.stringify({
        requestDetails: { requestPackageName: app },
        deviceIntegrity: { deviceRecognitionVerdict: [label] },
      }),
    )
    await page.getByRole("button", { name: "Import decoded report", exact: true }).last().click()
    await expect(page.getByText(app, { exact: true })).toBeVisible()
  }
  await page.getByRole("button", { name: "Compare test records", exact: true }).click()
  const basic = page
    .getByRole("row")
    .filter({ has: page.getByRole("rowheader", { name: "Basic" }) })
  await expect(basic.getByRole("cell")).toHaveText([
    "Passed (reported)",
    "Not returned · reason unknown",
  ])
  await expect(
    page.getByText(
      "The request contexts differ. A verdict change cannot be attributed to the configuration alone.",
      { exact: true },
    ),
  ).toBeVisible()
  await page.getByRole("combobox", { name: "Baseline record" }).click()
  await page.getByRole("option", { name: /example.comparison/ }).click()
  await expect(basic.getByRole("cell")).toHaveText([
    "Not returned · reason unknown",
    "Passed (reported)",
  ])
  await page.getByLabel("Decoded integrity report JSON", { exact: true }).fill(
    JSON.stringify({
      requestDetails: { requestPackageName: "example.comparison" },
      appIntegrity: { appRecognitionVerdict: null },
      deviceIntegrity: {},
    }),
  )
  await page.getByRole("button", { name: "Import decoded report", exact: true }).last().click()
  await expect(page.getByRole("article")).toHaveCount(3)
  await page.getByRole("combobox", { name: "Comparison record" }).click()
  const duplicateDescriptions = await page
    .getByRole("option", { name: /example.comparison/ })
    .allTextContents()
  expect(duplicateDescriptions).toHaveLength(2)
  expect(new Set(duplicateDescriptions).size).toBe(2)
  await page
    .getByRole("option", { name: /example.comparison/ })
    .first()
    .click()
  await expect(
    page.getByText(
      "The local snapshot does not establish the environment of the reported request.",
      { exact: true },
    ),
  ).toBeVisible()
})

test("system patch policy controls only the property editor", async ({ page, open }) => {
  await open("/play-integrity/config")
  const mode = page.getByRole("combobox", { name: "System patch property" })
  const property = page.getByRole("textbox", {
    name: "System property · ro.build.version.security_patch",
  })
  const build = page.getByRole("textbox", { name: "Security patch date · SECURITY_PATCH" })
  await mode.click()
  await page.getByRole("option", { name: "Keep system value" }).click()
  await expect(property).toBeDisabled()
  await expect(build).toBeEnabled()
  await mode.click()
  await page.getByRole("option", { name: "Use explicit date" }).click()
  await expect(property).toBeEnabled()
})

for (const [locale, fetch, preview] of [
  ["en", "Fetch Pixel builds", "Preview selected fingerprint"],
  ["zh-CN", "获取 Pixel 构建", "预览所选指纹"],
  ["ar", "جلب إصدارات Pixel", "معاينة البصمة المحددة"],
] as const) {
  test(`Pixel candidate fits a narrow viewport in ${locale}`, async ({ page, open }, testInfo) => {
    await page.setViewportSize({ width: 320, height: 800 })
    await open("/play-integrity/generate", { locale })
    await page.getByRole("button", { name: fetch, exact: true }).click()
    await page.getByRole("button", { name: preview, exact: true }).click()
    await expect(page.getByRole("cell", { name: "FINGERPRINT", exact: true })).toBeVisible()
    const size = await page.evaluate(() => ({
      width: innerWidth,
      scroll: document.documentElement.scrollWidth,
    }))
    expect(size.scroll).toBeLessThanOrEqual(size.width)
    await page.screenshot({ path: testInfo.outputPath("pixel-fingerprints.png"), fullPage: true })
  })
}

test("keeps editable SDK and custom fingerprint controls visible while clearing them", async ({
  page,
  open,
}) => {
  await open("/play-integrity/config")
  const mode = page.getByRole("combobox", { name: "Play Store override mode", exact: true })
  await mode.click()
  await page.getByRole("option", { name: "SDK compatibility ceiling", exact: true }).click()
  const sdk = page.getByRole("textbox", { name: "SDK compatibility ceiling", exact: true })
  await sdk.fill("")
  await expect(sdk).toBeVisible()
  await sdk.fill("35")
  await mode.click()
  await page.getByRole("option", { name: "Custom Play Store fingerprint", exact: true }).click()
  const fingerprint = page.getByRole("textbox", {
    name: "Custom Play Store fingerprint",
    exact: true,
  })
  await fingerprint.fill("")
  await expect(fingerprint).toBeVisible()
  await fingerprint.fill("google/custom/custom:16/RELEASE/123:user/release-keys")
  await page.getByRole("button", { name: "Preview changes", exact: true }).click()
  await expect(
    page.getByRole("cell", {
      name: "google/custom/custom:16/RELEASE/123:user/release-keys",
      exact: true,
    }),
  ).toBeVisible()
})
