import { X } from "lucide-react"
import { Dialog } from "radix-ui"
import type { ReactNode } from "react"

import { Button } from "@/components/ui/button"
import { FeedbackHost } from "@/components/feedback"

export function Modal({ open, title, description, onClose, onCloseAutoFocus, children }: { open: boolean; title: string; description?: string; onClose: () => void; onCloseAutoFocus?: () => void; children: ReactNode }) {
  return <Dialog.Root open={open} onOpenChange={(next) => { if (!next) onClose() }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-40 bg-black/65 backdrop-blur-sm" />
      <Dialog.Content data-scroll-overlay="modal" onCloseAutoFocus={onCloseAutoFocus ? (event) => { event.preventDefault(); onCloseAutoFocus() } : undefined} className="dark fixed left-1/2 top-1/2 z-50 max-h-[calc(100dvh-48px)] w-[min(960px,calc(100vw-48px))] -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-2xl border border-white/10 bg-popover p-5 text-foreground shadow-2xl outline-none">
        <div className="sticky top-[-20px] z-10 -mx-5 -mt-5 mb-4 flex items-start justify-between gap-4 border-b border-white/8 bg-popover px-5 pb-3 pt-5"><div className="min-w-0 flex-1"><Dialog.Title className="break-words text-lg font-semibold capitalize">{title}</Dialog.Title>{description && <Dialog.Description className="mt-1 break-words text-sm text-muted-foreground">{description}</Dialog.Description>}</div><Dialog.Close asChild><Button variant="ghost" size="icon" aria-label="Close" className="shrink-0"><X /></Button></Dialog.Close></div>
        <FeedbackHost modal>{children}</FeedbackHost>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>
}
