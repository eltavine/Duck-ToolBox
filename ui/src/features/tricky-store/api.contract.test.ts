// @vitest-environment node
import { createHash } from "node:crypto"
import { lstatSync, readFileSync, readlinkSync } from "node:fs"
import { createServer } from "node:http"
import type { AddressInfo } from "node:net"
import path from "node:path"

import { afterEach, describe, expect, it } from "vitest"

import type { Device, Host, Server } from "@/core/testing/host"
import { CONTRACT, hasDuckd, installHost, serve } from "@/core/testing/host"

import { trickyStoreApi } from "./api"
import { freeKeyboxApi } from "./freekeybox-api"
import { draftFromStatus, select, toSaveRequest } from "./selection"

const AOSP_KEYBOX = readFileSync(
  path.resolve(import.meta.dirname, "../../../../crates/duck-tricky-store/assets/aosp-keybox.xml"),
  "utf8",
)

const moduleProp = (id: string, versionCode: number) =>
  `id=${id}\nname=${id}\nversion=v${versionCode}\nversionCode=${versionCode}\n`

const packages = {
  userPackages: ["com.google.android.apps.walletnfcrel", "io.github.vvb2060.keyattestation"],
  systemPackages: ["com.google.android.gms", "com.android.vending"],
}

const backends: Record<string, Device> = {
  "tricky-store": {
    files: {
      "/data/adb/modules/tricky_store/module.prop": moduleProp("tricky_store", 246),
      "/data/adb/tricky_store/config.ini": "[target]\nio.github.vvb2060.keyattestation!\n",
    },
  },
  "tricky-store-legacy": {
    files: {
      "/data/adb/modules/tricky_store/module.prop": moduleProp("tricky_store", 200),
      "/data/adb/tricky_store/target.txt": "io.github.vvb2060.keyattestation\n",
      "/data/adb/tricky_store/security_patch.txt": "system=prop\n",
    },
  },
  "tee-simulator": {
    files: {
      "/data/adb/modules/teesim/module.prop": moduleProp("teesim", 31),
      "/data/adb/teesim/keybox.xml": AOSP_KEYBOX,
      "/data/adb/teesim/config.json": JSON.stringify({
        version: 1,
        profiles: { default: { keybox: "keybox.xml", apps: ["io.github.vvb2060.keyattestation"] } },
      }),
    },
  },
  "oh-my-keymint": {
    files: {
      "/data/adb/modules/oh_my_keymint/module.prop": moduleProp("oh_my_keymint", 90),
      // Released OhMyKeymint (v1.2.0) has no version key here and refuses unknown keys.
      "/data/misc/keystore/omk/injector.toml": 'scoop = ["io.github.vvb2060.keyattestation"]\n',
      "/data/misc/keystore/omk/config.toml": 'version = 2\n[trust]\nsecurity_patch = "auto"\n',
    },
  },
}

let host: Host | undefined
let server: Server | undefined
afterEach(async () => {
  host?.dispose()
  await server?.close()
  server = undefined
})

describe.skipIf(!hasDuckd)("Tricky Store API against the real duckd", CONTRACT, () => {
  describe.each(Object.entries(backends))("%s", (backend, device) => {
    it("reads status and saves a changed target list", async () => {
      host = installHost({ ...device, ...packages })
      const status = await trickyStoreApi.status()
      expect(status.active?.backend).toBe(backend)
      expect(status.schema).not.toBeNull()
      expect(status.config.targets.map((target) => target.package_name)).toContain(
        "io.github.vvb2060.keyattestation",
      )

      const draft = draftFromStatus(status)
      select(draft, ["com.google.android.apps.walletnfcrel"])
      await trickyStoreApi.save(toSaveRequest(draft))
      const saved = await trickyStoreApi.status()
      expect(saved.config.targets.map((target) => target.package_name)).toContain(
        "com.google.android.apps.walletnfcrel",
      )
    })

    it("rejects a policy value the backend would not accept", async () => {
      host = installHost({ ...device, ...packages })
      const status = await trickyStoreApi.status()
      const field = status.schema!.default_policy.find((entry) => entry.kind === "text")!
      const request = toSaveRequest(draftFromStatus(status))
      request.default_policy = { [field.key]: "definitely not valid!" }
      await expect(trickyStoreApi.save(request)).rejects.toMatchObject({ code: "invalid_policy" })
    })

    it("installs keyboxes from every source", async () => {
      host = installHost({ ...device, ...packages })
      const aosp = await trickyStoreApi.keyboxAosp()
      expect(aosp.summary.keyboxes).toBe(1)
      const generated = await trickyStoreApi.keyboxGenerate()
      expect(generated.backup_path).not.toBeNull()
      const imported = await trickyStoreApi.keyboxImport(AOSP_KEYBOX)
      expect(imported.source).toBe("local")
      const local = await trickyStoreApi.keyboxInstall(aosp.target_path)
      expect(local.target_path).toBe(aosp.target_path)
      await expect(trickyStoreApi.keyboxImport("<not a keybox/>")).rejects.toMatchObject({
        code: "invalid_keybox",
      })
    })
  })

  it("tells when OhMyKeymint must restart and keeps its injector format", async () => {
    host = installHost({ ...backends["oh-my-keymint"], ...packages })
    const request = toSaveRequest(draftFromStatus(await trickyStoreApi.status()))
    const patchOnly = { ...request, default_policy: { security_patch: "2026-09-05" } }
    expect((await trickyStoreApi.save(patchOnly)).restart_required).toBe(false)
    const locked = { ...request, default_policy: { device_locked: "false" } }
    expect((await trickyStoreApi.save(locked)).restart_required).toBe(true)
    const injector = readFileSync(host.path("/data/misc/keystore/omk/injector.toml"), "utf8")
    expect(injector).not.toContain("version")
  })

  it("installs EC-only keyboxes for OMK from files, browser imports and downloads", async () => {
    const ecOnly = AOSP_KEYBOX.replace(/\s*<Key algorithm="rsa">[\s\S]*?<\/Key>/, "")
    host = installHost({
      ...backends["oh-my-keymint"],
      files: {
        ...backends["oh-my-keymint"]!.files,
        "/storage/emulated/0/ec-only.xml": ecOnly,
      },
    })
    server = await serve({ "/ec-only.xml": ecOnly })

    for (const install of [
      () => trickyStoreApi.keyboxInstall("/storage/emulated/0/ec-only.xml"),
      () => trickyStoreApi.keyboxImport(ecOnly),
      () => trickyStoreApi.keyboxFetch(server!.url("/ec-only.xml")),
    ]) {
      const result = await install()
      expect(result.summary).toMatchObject({ has_ecdsa: true, has_rsa: false })
      expect(readFileSync(host.path(result.target_path), "utf8")).not.toContain('algorithm="rsa"')
    }

    const rsaOnly = AOSP_KEYBOX.replace(/\s*<Key algorithm="ecdsa">[\s\S]*?<\/Key>/, "")
    await expect(trickyStoreApi.keyboxImport(rsaOnly)).rejects.toMatchObject({
      code: "backend_rule",
    })
    const path = "/data/misc/keystore/omk/keybox.xml"
    expect(readFileSync(host.path(path), "utf8")).toContain('algorithm="ecdsa"')
    expect(readFileSync(host.path(path), "utf8")).not.toContain('algorithm="rsa"')
  })

  it("downloads keyboxes the way providers and the repository hand them over", async () => {
    server = await serve({
      "/plain.xml": AOSP_KEYBOX,
      "/encoded.txt": Buffer.from(AOSP_KEYBOX).toString("base64"),
    })
    host = installHost({ ...backends["tricky-store"], ...packages })
    expect((await trickyStoreApi.keyboxFetch(server.url("/plain.xml"))).source).toBe("url")
    const decoded = await trickyStoreApi.keyboxFetch(server.url("/encoded.txt"), "base64 -d")
    expect(decoded.summary.keyboxes).toBe(1)
    await expect(trickyStoreApi.keyboxFetch(server.url("/missing"))).rejects.toMatchObject({
      code: "download_failed",
    })
  })

  it("manages custom keybox providers", async () => {
    host = installHost({ ...backends["tricky-store"], ...packages })
    const providers = await trickyStoreApi.providers()
    const next = [
      ...providers,
      { name: "Mine", url: "https://example.org/kb", decode: "base64 -d" },
    ]
    expect(await trickyStoreApi.saveProviders(next)).toHaveLength(next.length)
    await expect(
      trickyStoreApi.saveProviders([{ name: "Bad", url: "https://example.org", decode: "sh" }]),
    ).rejects.toMatchObject({ code: "unsupported_decoder" })

    const { path: exported } = await trickyStoreApi.exportProviders()
    const content = readFileSync(host.path(exported), "utf8")
    await trickyStoreApi.resetProviders()
    const restored = await trickyStoreApi.importProvidersContent(content)
    expect(restored.map((provider) => provider.name)).toContain("Mine")
  })

  it("lists helper app sets and saves prop settings", async () => {
    host = installHost({ ...backends["tricky-store"], ...packages })
    expect((await trickyStoreApi.denylist()).packages).toEqual([])
    expect(Array.isArray((await trickyStoreApi.xposed()).packages)).toBe(true)
    expect((await trickyStoreApi.unnecessary()).packages.length).toBeGreaterThan(0)

    const hash = "ab".repeat(32)
    const props = await trickyStoreApi.saveProps({ prop_handler_enabled: false, boot_hash: hash })
    expect(props.boot_hash).toBe(hash)
    expect(readFileSync(host.path("/data/adb/boot_hash"), "utf8").trim()).toBe(hash)
    expect(lstatSync(host.path("/data/adb/disable_prop_handler")).isFile()).toBe(true)

    await expect(
      trickyStoreApi.saveProps({ prop_handler_enabled: true, boot_hash: "invalid" }),
    ).rejects.toMatchObject({ code: "invalid_policy" })
    const unchanged = await trickyStoreApi.status()
    expect(unchanged.props).toEqual({ prop_handler_enabled: false, boot_hash: hash })
  })

  it("links and unlinks the entry on the keystore module", async () => {
    host = installHost({ ...backends["tricky-store"], ...packages })
    expect((await trickyStoreApi.entry()).module_id).toBe("tricky_store")
    const enabled = await trickyStoreApi.setEntry(true)
    expect(enabled.linked).toBe(true)
    expect(readlinkSync(host.path("/data/adb/modules/tricky_store/webroot"))).toMatch(/webroot$/)
    expect((await trickyStoreApi.setEntry(false)).linked).toBe(false)
  })

  it("configures FreeKeybox, downloads with Repr-Digest, and installs the Keybox", async () => {
    const digest = `sha-256=:${createHash("sha256").update(AOSP_KEYBOX).digest("base64")}:`
    const httpServer = createServer((req, res) => {
      if (req.method === "POST" && req.url === "/api/v1/paid/keybox") {
        if (req.headers.authorization === "Bearer fk_key_contract_secret_0001") {
          res.writeHead(200, {
            "content-type": "application/xml; charset=utf-8",
            "repr-digest": digest,
            "x-keybox-cached": "false",
            "x-quota-remaining": "7",
          })
          res.end(AOSP_KEYBOX)
          return
        }
        res.writeHead(402, { "content-type": "application/problem+json" })
        res.end(
          JSON.stringify({
            type: "tag:eltavine.com,2026:freekeybox:problem:quota_exhausted",
            title: "No Keybox uses remain.",
            status: 402,
            code: "quota_exhausted",
          }),
        )
        return
      }
      res.writeHead(404)
      res.end()
    })
    await new Promise<void>((resolve) => httpServer.listen(0, "127.0.0.1", resolve))
    const { port } = httpServer.address() as AddressInfo
    server = {
      url: (route) => `http://127.0.0.1:${port}${route}`,
      close: () => new Promise((resolve) => httpServer.close(() => resolve())),
    }

    host = installHost({ ...backends["tricky-store"], ...packages })
    const configured = await freeKeyboxApi.setConfig(server.url(""))
    expect(configured.base_url).toBe(server.url(""))

    const withKey = await freeKeyboxApi.setApiKey("fk_key_contract_secret_0001")
    expect(withKey.auth_mode).toBe("api_key")
    expect(withKey.api_key_prefix).toBe("fk_key_contr")

    const installed = await freeKeyboxApi.fetch()
    expect(installed.source).toBe("freekeybox")
    expect(installed.cached).toBe(false)
    expect(installed.quota_remaining).toBe(7)
    expect(readFileSync(host.path(installed.target_path), "utf8")).toContain("<AndroidAttestation>")

    await freeKeyboxApi.setApiKey("fk_key_empty_secret_0002")
    await expect(freeKeyboxApi.fetch()).rejects.toMatchObject({
      code: "freekeybox_quota_exhausted",
    })

    const loggedOut = await freeKeyboxApi.logout()
    expect(loggedOut.auth_mode).toBe("none")
  })

  it("runs OAuth device flow and Connect protobuf RPCs through the real duckd binary", async () => {
    const varint = (value: number) => {
      const out: number[] = []
      let n = value >>> 0
      while (n >= 0x80) {
        out.push((n & 0x7f) | 0x80)
        n >>>= 7
      }
      out.push(n)
      return Buffer.from(out)
    }
    const bytesField = (field: number, payload: Buffer | string) => {
      const buf = typeof payload === "string" ? Buffer.from(payload, "utf8") : payload
      return Buffer.concat([varint((field << 3) | 2), varint(buf.length), buf])
    }
    const varintField = (field: number, value: number) =>
      Buffer.concat([varint(field << 3), varint(value)])

    let polls = 0
    const digest = `sha-256=:${createHash("sha256").update(AOSP_KEYBOX).digest("base64")}:`
    const httpServer = createServer((req, res) => {
      const origin = `http://${req.headers.host}`
      if (req.method === "GET" && req.url === "/.well-known/oauth-authorization-server/auth") {
        res.writeHead(200, { "content-type": "application/json" })
        res.end(
          JSON.stringify({
            issuer: `${origin}/auth`,
            device_authorization_endpoint: `${origin}/auth/device/code`,
            token_endpoint: `${origin}/auth/oauth2/token`,
            revocation_endpoint: `${origin}/auth/oauth2/revoke`,
          }),
        )
        return
      }
      if (req.method === "POST" && req.url === "/auth/device/code") {
        res.writeHead(200, { "content-type": "application/json" })
        res.end(
          JSON.stringify({
            device_code: "dev-contract-1",
            user_code: "CONT-2026",
            verification_uri: `${origin}/client/device`,
            verification_uri_complete: `${origin}/client/device?user_code=CONT-2026`,
            expires_in: 600,
            interval: 1,
          }),
        )
        return
      }
      if (req.method === "POST" && req.url === "/auth/oauth2/token") {
        polls += 1
        if (polls === 1) {
          res.writeHead(400, { "content-type": "application/json" })
          res.end(JSON.stringify({ error: "authorization_pending" }))
          return
        }
        res.writeHead(200, { "content-type": "application/json" })
        res.end(
          JSON.stringify({
            access_token: "at-contract-1",
            refresh_token: "rt-contract-1",
            expires_in: 3600,
            scope: "offline_access",
          }),
        )
        return
      }
      if (req.method === "POST" && req.url === "/auth/oauth2/revoke") {
        res.writeHead(200, { "content-type": "application/json" })
        res.end("{}")
        return
      }
      if (req.method === "POST" && req.url?.startsWith("/rpc/")) {
        if (
          req.headers.authorization !== "Bearer at-contract-1" ||
          req.headers["connect-protocol-version"] !== "1"
        ) {
          res.writeHead(401, { "content-type": "application/json" })
          res.end(JSON.stringify({ code: "unauthenticated", message: "bad token" }))
          return
        }
        res.writeHead(200, { "content-type": "application/proto" })
        switch (req.url) {
          case "/rpc/freekeybox.client_auth.v1.SessionService/GetCurrentSession": {
            const account = Buffer.concat([
              bytesField(1, "acc-contract"),
              bytesField(2, "Contract User"),
              bytesField(3, "contract@example.com"),
            ])
            res.end(bytesField(1, account))
            return
          }
          case "/rpc/freekeybox.entitlements.v1.RegistrationService/GetRegistrationStatus":
            res.end(Buffer.concat([varintField(1, 2), varintField(2, 0)]))
            return
          case "/rpc/freekeybox.inventory.v1.KeyboxService/GetKeyboxAccess":
          case "/rpc/freekeybox.inventory.v1.KeyboxService/AssignProfile": {
            const access = Buffer.concat([
              varintField(1, 2), // READY
              varintField(2, 1), // entitled = true
              varintField(6, 5), // quota_remaining = 5
              varintField(7, 1), // uses_quota = true
            ])
            res.end(bytesField(1, access))
            return
          }
          case "/rpc/freekeybox.entitlements.v1.QuotaService/GetQuota": {
            const balance = Buffer.concat([varintField(1, 5), varintField(2, 8), varintField(3, 3)])
            res.end(bytesField(1, balance))
            return
          }
          case "/rpc/freekeybox.entitlements.v1.SubscriptionService/ListOwnSubscriptions":
            res.end(Buffer.alloc(0))
            return
          case "/rpc/freekeybox.entitlements.v1.SubscriptionService/RedeemCardKey":
            res.end(Buffer.concat([varintField(2, 5), bytesField(3, "5 Uses Pack")]))
            return
          case "/rpc/freekeybox.afdian.v1.OrderClaimService/ClaimOrder":
            res.end(
              Buffer.concat([
                bytesField(1, "202611270099"),
                bytesField(3, "10 Uses Pack"),
                varintField(6, 10),
              ]),
            )
            return
        }
      }
      if (req.method === "POST" && req.url === "/api/v1/paid/keybox") {
        res.writeHead(200, {
          "content-type": "application/xml; charset=utf-8",
          "repr-digest": digest,
          "x-keybox-cached": "true",
          "x-quota-remaining": "5",
        })
        res.end(AOSP_KEYBOX)
        return
      }
      if (req.method === "POST" && req.url === "/api/v1/paid/keybox/reserve") {
        res.writeHead(201, { "content-type": "application/json; charset=utf-8" })
        res.end(
          JSON.stringify({
            reservationId: "res-contract-1",
            expiresAt: 1_800_000_600_000,
            keyboxExpiresAt: 1_900_000_000_000,
            quotaRemaining: 4,
          }),
        )
        return
      }
      if (req.method === "POST" && req.url === "/api/v1/paid/keybox/confirm") {
        res.writeHead(200, {
          "content-type": "application/xml; charset=utf-8",
          "repr-digest": digest,
          "x-keybox-cached": "false",
          "x-quota-remaining": "4",
          "x-keybox-reservation-id": "res-contract-1",
        })
        res.end(AOSP_KEYBOX)
        return
      }
      if (req.method === "POST" && req.url === "/api/v1/paid/keybox/release") {
        res.writeHead(200, { "content-type": "application/json; charset=utf-8" })
        res.end(JSON.stringify({ released: true, quotaRemaining: 5 }))
        return
      }
      res.writeHead(404)
      res.end()
    })
    await new Promise<void>((resolve) => httpServer.listen(0, "127.0.0.1", resolve))
    const { port } = httpServer.address() as AddressInfo
    server = {
      url: (route) => `http://127.0.0.1:${port}${route}`,
      close: () => new Promise((resolve) => httpServer.close(() => resolve())),
    }

    host = installHost({ ...backends["tricky-store"], ...packages })
    await freeKeyboxApi.setConfig(server.url(""))
    const started = await freeKeyboxApi.deviceStart()
    expect(started.user_code).toBe("CONT-2026")
    expect((await freeKeyboxApi.devicePoll()).state).toBe("pending")
    expect((await freeKeyboxApi.devicePoll()).state).toBe("authorized")

    const live = await freeKeyboxApi.status(false)
    expect(live.auth_mode).toBe("oauth")
    expect(live.account?.email).toBe("contract@example.com")
    expect(live.access?.state).toBe("ready")
    expect(live.quota?.remaining).toBe(5)

    const redeemed = await freeKeyboxApi.redeem("CARD-CONTRACT")
    expect(redeemed.uses_granted).toBe(5)
    const claimed = await freeKeyboxApi.claimOrder("202611270099")
    expect(claimed.uses_granted).toBe(10)

    const installed = await freeKeyboxApi.fetch()
    expect(installed.cached).toBe(true)
    expect(installed.quota_remaining).toBe(5)

    const reserved = await freeKeyboxApi.reserve()
    expect(reserved.reservation_id).toBe("res-contract-1")
    expect(reserved.quota_remaining).toBe(4)

    const confirmed = await freeKeyboxApi.confirm(reserved.reservation_id)
    expect(confirmed.cached).toBe(false)
    expect(confirmed.quota_remaining).toBe(4)

    const released = await freeKeyboxApi.release("res-contract-2")
    expect(released).toEqual({ released: true, quota_remaining: 5 })
    expect((await freeKeyboxApi.logout()).auth_mode).toBe("none")
  })
})
