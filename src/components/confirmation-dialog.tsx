import { useRef, useSyncExternalStore } from "react"
import { Dialog } from "radix-ui"

import { Button } from "@/components/ui/button"
import { currentConfirmation, settleConfirmation, subscribeConfirmations } from "@/lib/confirmation"

export function ConfirmationDialog() {
  const confirmation = useSyncExternalStore(subscribeConfirmations, currentConfirmation)
  const cancel = useRef<HTMLButtonElement>(null)
  if (!confirmation) return null
  const restore = () => {
    const trigger = confirmation.trigger
    if (!trigger?.isConnected) return
    if (trigger.matches(":disabled")) requestAnimationFrame(() => { if (trigger.isConnected && !trigger.matches(":disabled")) trigger.focus() })
    else trigger.focus()
  }
  return <Dialog.Root key={confirmation.id} open onOpenChange={(open) => { if (!open) settleConfirmation(confirmation, false) }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-[65] bg-black/65 backdrop-blur-sm" />
      <Dialog.Content data-confirmation-dialog data-title={confirmation.title} data-message={confirmation.message} data-ok={confirmation.okLabel} data-cancel={confirmation.cancelLabel} onOpenAutoFocus={(event) => { event.preventDefault(); cancel.current?.focus() }} onCloseAutoFocus={(event) => { event.preventDefault(); restore() }} className="dark fixed left-1/2 top-1/2 z-[70] max-h-[calc(100dvh-48px)] w-[min(480px,calc(100vw-48px))] -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-2xl border border-white/10 bg-popover p-5 text-foreground shadow-2xl outline-none">
        <Dialog.Title className="break-words text-lg font-semibold">{confirmation.title}</Dialog.Title>
        <Dialog.Description className="mt-3 whitespace-pre-wrap break-words text-sm leading-relaxed text-muted-foreground">{confirmation.message}</Dialog.Description>
        <div className="mt-5 flex flex-wrap justify-end gap-2">
          <Button ref={cancel} variant="outline" data-confirmation-cancel onClick={() => settleConfirmation(confirmation, false)}>{confirmation.cancelLabel}</Button>
          <Button data-confirmation-accept onClick={() => settleConfirmation(confirmation, true)}>{confirmation.okLabel}</Button>
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>
}
