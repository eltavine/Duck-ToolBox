import { toast } from "vue-sonner"

import { bridge } from "@/core/bridge"
import { duckd } from "@/core/duckd"
import { i18n } from "@/core/i18n"

export const REPOSITORY_URL = "https://github.com/eltavine/Duck-ToolBox"

/**
 * Opens a link in the system browser. The manager's WebView cannot leave the app, so this
 * goes through `am start` (`duckd system open-url`) and falls back to `window.open`.
 */
export async function openExternal(url: string): Promise<void> {
  if (bridge().available) {
    try {
      await duckd(["system", "open-url", url])
      return
    } catch {
      // Fall through to the browser.
    }
  }
  window.open(url, "_blank", "noopener")
}

export function useCopy() {
  return async (text: string) => {
    try {
      await writeClipboard(text)
      toast.success(i18n.global.t("core.actions.copied"))
    } catch {
      toast.error(i18n.global.t("core.actions.copyFailed"))
    }
  }
}

async function writeClipboard(text: string) {
  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text)
      return
    } catch {
      // The manager's WebView may reject the async clipboard API.
    }
  }
  const focused = document.activeElement
  const input = document.createElement("textarea")
  input.value = text
  input.readOnly = true
  input.style.position = "fixed"
  input.style.opacity = "0"
  document.body.appendChild(input)
  try {
    input.select()
    if (!document.execCommand("copy")) throw new Error("Clipboard write was rejected")
  } finally {
    input.remove()
    if (focused instanceof HTMLElement) focused.focus({ preventScroll: true })
  }
}
