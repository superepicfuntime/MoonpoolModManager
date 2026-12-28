import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { errorMessage } from "@/lib/errors"

export function ErrorNotice({ message, className = "" }: { message: string; className?: string }) {
  const [copied, setCopied] = useState(false)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => { setCopied(false); setError(null) }, [message])
  async function copy() {
    try { const { writeText } = await import("@tauri-apps/plugin-clipboard-manager"); await writeText(message); setCopied(true); setError(null) } catch (error) { setError(errorMessage(error)) }
  }
  return <div role="alert" className={`flex flex-wrap items-center justify-between gap-2 rounded-xl border border-destructive/25 bg-destructive/10 px-4 py-3 text-sm text-destructive ${className}`}>
    <span className="min-w-0 flex-1">{message}</span>
    <Button size="xs" variant="outline" aria-label={copied ? "Error copied" : "Copy error"} aria-live="polite" onClick={() => void copy()}>{copied ? "Copied" : "Copy error"}</Button>
    {error && <span className="w-full text-xs">Could not copy the error: {error}</span>}
  </div>
}
