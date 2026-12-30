import { useEffect, useState } from "react"
import { CircleAlert, X } from "lucide-react"

import { Button } from "@/components/ui/button"
import { errorMessage, minorError } from "@/lib/errors"
import { recordError } from "@/lib/history"
import { Feedback, useFeedbackOrder } from "@/components/feedback"
import { notificationSummary } from "@/lib/notification-summary"

export function ErrorRecorder({ message, source, modId, minor = false }: { message: string; source: string; modId?: string; minor?: boolean }) {
  useEffect(() => {
    let active = true
    void recordError(source, message, modId, minor).then(() => { if (active) window.dispatchEvent(new Event("moonpool:errors")) }).catch((error: unknown) => { if (active) console.error("Could not record the error in Activity", error) })
    return () => { active = false }
  }, [message, source, modId, minor])
  return null
}

export function ErrorNotice({ message, source = "Application", modId, record = true, minor, onDismiss, onRevert, className = "" }: { message: string; source?: string; modId?: string; record?: boolean; minor?: boolean; onDismiss?: () => void; onRevert?: () => void; className?: string }) {
  const [copied, setCopied] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [dismissed, setDismissed] = useState<string | null>(null)
  const [expanded, setExpanded] = useState(false)
  const order = useFeedbackOrder(message)
  useEffect(() => { setCopied(false); setError(null); setDismissed(null) }, [message])
  useEffect(() => { setExpanded(false) }, [message])
  async function copy() {
    try { const { writeText } = await import("@tauri-apps/plugin-clipboard-manager"); await writeText(message); setCopied(true); setError(null) } catch (error) { setError(errorMessage(error)) }
  }
  if (dismissed === message) return null
  const summary = notificationSummary(message)
  return <>{record && <ErrorRecorder message={message} source={source} modId={modId} minor={minor ?? minorError(message)} />}<Feedback><div role="alert" data-feedback-item data-feedback-kind="error" data-feedback-order={order} className={`pointer-events-auto shrink-0 space-y-2 rounded-xl border border-white/10 bg-card/95 p-3 text-xs text-foreground shadow-xl ${className}`}>
    <div className="flex items-start gap-2"><CircleAlert className="mt-0.5 size-4 shrink-0 text-destructive" /><span className="min-w-0 flex-1 break-words" title={message}>{summary}</span><Button size="icon-xs" variant="ghost" aria-label="Dismiss error" title="Dismiss error" onClick={() => { setDismissed(message); onDismiss?.() }}><X /></Button></div>
    {expanded && <p className="max-h-28 overflow-y-auto whitespace-pre-wrap break-words text-muted-foreground">{message}</p>}
    <div className="flex flex-wrap justify-end gap-1">{summary !== message && <Button size="xs" variant="ghost" aria-expanded={expanded} onClick={() => setExpanded((current) => !current)}>{expanded ? "Less" : "Details"}</Button>}<Button size="xs" variant="outline" aria-label={copied ? "Error copied" : "Copy error"} aria-live="polite" onClick={() => void copy()}>{copied ? "Copied" : "Copy error"}</Button>{onRevert && <Button size="xs" variant="outline" onClick={onRevert}>Revert</Button>}</div>
    {error && <span className="w-full text-xs">Could not copy the error: {error}</span>}
  </div></Feedback></>
}
