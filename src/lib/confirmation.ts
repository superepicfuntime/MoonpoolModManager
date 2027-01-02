import type { ConfirmDialogOptions } from "@tauri-apps/plugin-dialog"

export type Confirmation = { id: number; message: string; title: string; okLabel: string; cancelLabel: string; trigger?: HTMLElement | null }
type PendingConfirmation = Confirmation & { resolve: (accepted: boolean) => void }
const pending: PendingConfirmation[] = []
const listeners = new Set<() => void>()
let lastTrigger: HTMLElement | null = null
let nextId = 0

if (typeof document !== "undefined") {
  document.addEventListener("click", (event) => {
    if (event.target instanceof Element) lastTrigger = event.target.closest<HTMLElement>("button, a, input, select, textarea, [tabindex]")
  }, true)
}

function notify() { listeners.forEach((listener) => listener()) }

export function currentConfirmation(): Confirmation | undefined { return pending[0] }

export function subscribeConfirmations(listener: () => void): () => void {
  listeners.add(listener)
  return () => { listeners.delete(listener) }
}

export function settleConfirmation(confirmation: Confirmation, accepted: boolean): void {
  if (pending[0] !== confirmation) return
  pending.shift()?.resolve(accepted)
  notify()
}

export function confirmAction(message: string, options?: string | ConfirmDialogOptions): Promise<boolean> {
  const settings = typeof options === "string" ? { title: options } : options
  const active = document.activeElement instanceof HTMLElement ? document.activeElement : null
  const trigger = active && active !== document.body ? active : lastTrigger?.isConnected ? lastTrigger : null
  return new Promise((resolve) => {
    pending.push({ id: ++nextId, message, title: settings?.title ?? "Moonpool Mod Manager", okLabel: settings?.okLabel ?? "Yes", cancelLabel: settings?.cancelLabel ?? "No", trigger, resolve })
    notify()
  })
}
