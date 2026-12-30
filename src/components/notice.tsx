import { useEffect, useRef, useState, type ReactNode } from "react"
import { Check, X } from "lucide-react"

import { Button } from "@/components/ui/button"
import { Feedback, useFeedbackOrder } from "@/components/feedback"
import { notificationSummary } from "@/lib/notification-summary"

export function Notice({ message, summary, persistent = false, className = "", children, onDismiss }: { message: string; summary?: string; persistent?: boolean; compact?: boolean; className?: string; children?: ReactNode; onDismiss?: () => void }) {
  const [dismissed, setDismissed] = useState<string | null>(null)
  const order = useFeedbackOrder(message)
  const dismiss = useRef(onDismiss)
  dismiss.current = onDismiss
  useEffect(() => { setDismissed(null) }, [message])
  useEffect(() => {
    if (!message) return
    const clear = () => { setDismissed(message); dismiss.current?.() }
    const timer = persistent ? null : window.setTimeout(clear, 8000)
    const navigate = () => clear()
    window.addEventListener("moonpool:navigate", navigate)
    return () => { if (timer !== null) window.clearTimeout(timer); window.removeEventListener("moonpool:navigate", navigate) }
  }, [message, persistent])
  if (dismissed === message) return null
  return <Feedback><div role="status" data-feedback-item data-feedback-kind="notice" data-feedback-order={order} className={`pointer-events-auto grid shrink-0 grid-cols-[16px_minmax(0,1fr)_24px] items-start gap-2 rounded-xl border border-white/10 bg-card/95 p-3 text-xs text-foreground shadow-xl ${className}`}>
    <Check className="size-4 shrink-0 text-theme-accent" /><span className="min-w-0 flex-1 break-words" title={message}>{summary ?? notificationSummary(message)}</span>
    <Button size="icon-xs" variant="ghost" aria-label="Dismiss message" title="Dismiss message" onClick={() => { setDismissed(message); onDismiss?.() }}><X /></Button>
    {children && <div className="col-span-3 flex flex-wrap justify-end gap-2">{children}</div>}
  </div></Feedback>
}
