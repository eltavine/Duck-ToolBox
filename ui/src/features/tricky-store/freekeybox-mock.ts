import type { MockModule } from "@/core/mock"
import { MockFailure } from "@/core/mock"

import type { FreeKeyboxStatus } from "./freekeybox-api"

const DEFAULT_BASE_URL = "https://keybox.eltavine.com"

function initialState(): FreeKeyboxStatus {
  const mode = new URLSearchParams(location.search).get("fkb")
  const base: FreeKeyboxStatus = {
    base_url: DEFAULT_BASE_URL,
    default_base_url: DEFAULT_BASE_URL,
    auth_mode: "none",
    api_key_prefix: null,
    account: null,
    pending_device: null,
    registration: null,
    access: null,
    quota: null,
    subscriptions: [],
    remote_error_code: null,
    remote_error: null,
  }
  if (mode === "expired") {
    return {
      ...base,
      remote_error_code: "freekeybox_token_expired",
      remote_error: "session expired; sign in again",
    }
  }
  if (mode === "gate-required") {
    return {
      ...base,
      auth_mode: "oauth",
      account: { id: "acc-demo", name: "Duck Demo", email: "demo@eltavine.com" },
      registration: { policy: "required", pending: true },
    }
  }
  if (mode === "gate-optional") {
    return {
      ...base,
      auth_mode: "oauth",
      account: { id: "acc-demo", name: "Duck Demo", email: "demo@eltavine.com" },
      registration: { policy: "optional", pending: true },
      access: {
        state: "inactive",
        entitled: false,
        subscription_start_unix: null,
        subscription_expire_unix: null,
        keybox_expire_unix: null,
        quota_remaining: 0,
        uses_quota: false,
      },
      quota: { remaining: 0, granted: 0, used: 0, next_expire_unix: null },
    }
  }
  return base
}

let state: FreeKeyboxStatus = initialState()
let devicePolls = 0

function cloneState(): FreeKeyboxStatus {
  return structuredClone(state)
}

export function freeKeyboxMockHandlers(
  installed: (source: string) => Record<string, unknown>,
): MockModule["handlers"] {
  return {
    "tricky-store.keybox.freekeybox.status": () => cloneState(),
    "tricky-store.keybox.freekeybox.config": (_args, _flags, input) => {
      const raw = String((input as { base_url?: string }).base_url ?? "").trim()
      const nextUrl = raw ? raw.replace(/\/+$/, "") : DEFAULT_BASE_URL
      if (!/^https?:\/\/[^/\s]+$/.test(nextUrl)) {
        throw new MockFailure("freekeybox_invalid_endpoint", "invalid BudapestKeybox server URL")
      }
      if (nextUrl !== state.base_url) {
        state = {
          ...state,
          base_url: nextUrl,
          auth_mode: "none",
          api_key_prefix: null,
          account: null,
          pending_device: null,
          registration: null,
          access: null,
          quota: null,
          subscriptions: [],
          remote_error_code: null,
          remote_error: null,
        }
      }
      return cloneState()
    },
    "tricky-store.keybox.freekeybox.api-key": (_args, _flags, input) => {
      const key = String((input as { api_key?: string }).api_key ?? "").trim()
      if (!key.startsWith("fk_key_") || key.length <= 11 || /\s/.test(key)) {
        throw new MockFailure(
          "freekeybox_invalid_api_key",
          "invalid API key: expected a personal API key starting with `fk_key_`",
        )
      }
      state = {
        ...state,
        auth_mode: "api_key",
        api_key_prefix: key.slice(0, 12),
        account: null,
        pending_device: null,
        registration: null,
        access: null,
        quota: null,
        subscriptions: [],
        remote_error_code: null,
        remote_error: null,
      }
      return cloneState()
    },
    "tricky-store.keybox.freekeybox.device-start": () => {
      devicePolls = 0
      const pending = {
        user_code: "DUCK-2026",
        verification_uri: `${state.base_url}/client/device`,
        verification_uri_complete: `${state.base_url}/client/device?user_code=DUCK-2026`,
        expires_at_unix: Math.floor(Date.now() / 1000) + 600,
        interval_seconds: 1,
      }
      state = { ...state, pending_device: pending, remote_error_code: null, remote_error: null }
      return pending
    },
    "tricky-store.keybox.freekeybox.device-poll": () => {
      if (!state.pending_device) {
        throw new MockFailure("freekeybox_no_pending_device", "no active device sign-in session")
      }
      devicePolls += 1
      if (devicePolls < 2) {
        return {
          state: "pending",
          interval_seconds: state.pending_device.interval_seconds,
          expires_at_unix: state.pending_device.expires_at_unix,
        }
      }
      const now = Math.floor(Date.now() / 1000)
      state = {
        ...state,
        auth_mode: "oauth",
        api_key_prefix: null,
        account: { id: "acc-demo", name: "Duck Demo", email: "demo@eltavine.com" },
        pending_device: null,
        registration: { policy: "optional", pending: false },
        access: {
          state: "ready",
          entitled: true,
          subscription_start_unix: null,
          subscription_expire_unix: null,
          keybox_expire_unix: now + 86_400 * 30,
          quota_remaining: 3,
          uses_quota: true,
        },
        quota: { remaining: 3, granted: 5, used: 2, next_expire_unix: null },
        subscriptions: [],
        remote_error_code: null,
        remote_error: null,
      }
      return { state: "authorized", interval_seconds: null, expires_at_unix: null }
    },
    "tricky-store.keybox.freekeybox.device-cancel": () => {
      state = { ...state, pending_device: null }
      return { cancelled: true }
    },
    "tricky-store.keybox.freekeybox.logout": () => {
      state = {
        ...state,
        auth_mode: "none",
        api_key_prefix: null,
        account: null,
        pending_device: null,
        registration: null,
        access: null,
        quota: null,
        subscriptions: [],
        remote_error_code: null,
        remote_error: null,
      }
      return cloneState()
    },
    "tricky-store.keybox.freekeybox.skip-registration": () => {
      if (state.registration) state.registration = { ...state.registration, pending: false }
      return cloneState()
    },
    "tricky-store.keybox.freekeybox.assign-profile": () => {
      const next = {
        ...(state.access ?? {
          state: "ready" as const,
          entitled: true,
          subscription_start_unix: null,
          subscription_expire_unix: null,
          keybox_expire_unix: null,
          quota_remaining: 3,
          uses_quota: true,
        }),
        state: "ready" as const,
      }
      state = { ...state, access: next }
      return next
    },
    "tricky-store.keybox.freekeybox.redeem": (_args, _flags, input) => {
      const code = String((input as { code?: string }).code ?? "").trim()
      if (!code || code.toLowerCase().includes("bad")) {
        throw new MockFailure("freekeybox_card_invalid", "invalid card key")
      }
      const nextRemaining = (state.quota?.remaining ?? 0) + 5
      state = {
        ...state,
        registration: state.registration ? { ...state.registration, pending: false } : null,
        quota: {
          remaining: nextRemaining,
          granted: (state.quota?.granted ?? 0) + 5,
          used: state.quota?.used ?? 0,
          next_expire_unix: state.quota?.next_expire_unix ?? null,
        },
        access: state.access
          ? { ...state.access, entitled: true, quota_remaining: nextRemaining }
          : {
              state: "ready",
              entitled: true,
              subscription_start_unix: null,
              subscription_expire_unix: null,
              keybox_expire_unix: null,
              quota_remaining: nextRemaining,
              uses_quota: true,
            },
      }
      return { plan_name: "5 Uses Pack", uses_granted: 5, subscription: null }
    },
    "tricky-store.keybox.freekeybox.claim-order": (_args, _flags, input) => {
      const order = String((input as { order_number?: string }).order_number ?? "").trim()
      if (!order || order.toLowerCase().includes("missing")) {
        throw new MockFailure("freekeybox_order_not_found", "order not found")
      }
      const nextRemaining = (state.quota?.remaining ?? 0) + 10
      state = {
        ...state,
        registration: state.registration ? { ...state.registration, pending: false } : null,
        quota: {
          remaining: nextRemaining,
          granted: (state.quota?.granted ?? 0) + 10,
          used: state.quota?.used ?? 0,
          next_expire_unix: state.quota?.next_expire_unix ?? null,
        },
        access: state.access
          ? { ...state.access, entitled: true, quota_remaining: nextRemaining }
          : {
              state: "ready",
              entitled: true,
              subscription_start_unix: null,
              subscription_expire_unix: null,
              keybox_expire_unix: null,
              quota_remaining: nextRemaining,
              uses_quota: true,
            },
      }
      return {
        order_number: order,
        plan_name: "10 Uses Pack",
        uses_granted: 10,
        subscription_id: null,
        start_unix: null,
        expire_unix: null,
      }
    },
    "tricky-store.keybox.freekeybox.fetch": () => {
      if (state.auth_mode === "none") {
        throw new MockFailure("freekeybox_not_signed_in", "BudapestKeybox is not signed in")
      }
      const remaining = state.quota ? Math.max(0, state.quota.remaining - 1) : 2
      if (state.quota) {
        const spent = state.quota.remaining > 0 ? 1 : 0
        state = {
          ...state,
          quota: { ...state.quota, remaining, used: state.quota.used + spent },
          access: state.access ? { ...state.access, quota_remaining: remaining } : null,
        }
      }
      return {
        ...installed("freekeybox"),
        cached: false,
        quota_remaining: remaining,
      }
    },
    "tricky-store.keybox.freekeybox.reserve": () => {
      if (state.auth_mode === "none") {
        throw new MockFailure("freekeybox_not_signed_in", "BudapestKeybox is not signed in")
      }
      if (state.quota && state.quota.remaining <= 0) {
        throw new MockFailure("freekeybox_quota_exhausted", "no Keybox uses remain")
      }
      const remaining = state.quota ? Math.max(0, state.quota.remaining - 1) : 2
      if (state.quota) {
        state = {
          ...state,
          quota: { ...state.quota, remaining },
          access: state.access ? { ...state.access, quota_remaining: remaining } : null,
        }
      }
      const now = Math.floor(Date.now() / 1000)
      return {
        reservation_id: "mock-res-001",
        expires_at_unix: now + 600,
        keybox_expires_at_unix: now + 30 * 86400,
        quota_remaining: remaining,
      }
    },
    "tricky-store.keybox.freekeybox.confirm": () => {
      if (state.auth_mode === "none") {
        throw new MockFailure("freekeybox_not_signed_in", "BudapestKeybox is not signed in")
      }
      const remaining = state.quota ? state.quota.remaining : 2
      if (state.quota) {
        state = {
          ...state,
          quota: { ...state.quota, used: state.quota.used + 1 },
        }
      }
      return {
        ...installed("freekeybox"),
        cached: false,
        quota_remaining: remaining,
      }
    },
    "tricky-store.keybox.freekeybox.release": () => {
      if (state.auth_mode === "none") {
        throw new MockFailure("freekeybox_not_signed_in", "BudapestKeybox is not signed in")
      }
      const remaining = state.quota ? state.quota.remaining + 1 : 3
      if (state.quota) {
        state = {
          ...state,
          quota: { ...state.quota, remaining },
          access: state.access ? { ...state.access, quota_remaining: remaining } : null,
        }
      }
      return { released: true, quota_remaining: remaining }
    },
  }
}
