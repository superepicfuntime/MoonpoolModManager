import { useEffect, useState } from "react"
import { confirmAction as ask } from "@/lib/confirmation"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { errorMessage } from "@/lib/errors"
import { cleanupOldVersions, formatBytes, getCleanupUsage, type CleanupUsage } from "@/lib/history"

export function VersionCleanup({ revision = 0, onChanged, settings = false, compact = false }: { revision?: number; onChanged: () => void; settings?: boolean; compact?: boolean }) {
  const [usage, setUsage] = useState<CleanupUsage | null>(null)
  const [automatic, setAutomatic] = useState(() => localStorage.getItem("modmanager.cleanup-automatic") === "true")
  const [busy, setBusy] = useState(false)
  const [message, setMessage] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => { getCleanupUsage().then(setUsage).catch((failure: unknown) => setError(errorMessage(failure))) }, [revision])
  useEffect(() => {
    const refresh = () => { getCleanupUsage().then(setUsage).catch((failure: unknown) => setError(errorMessage(failure))) }
    window.addEventListener("focus", refresh)
    return () => window.removeEventListener("focus", refresh)
  }, [])
  useEffect(() => {
    const changed = () => setAutomatic(localStorage.getItem("modmanager.cleanup-automatic") === "true")
    window.addEventListener("moonpool:cleanup-settings", changed)
    return () => window.removeEventListener("moonpool:cleanup-settings", changed)
  }, [])
  async function cleanup() {
    if (!usage?.versions.length) return
    try {
      if (!await ask(`Remove ${usage.versions.length} old staged version(s), freeing ${formatBytes(usage.oldBytes)}? The latest version and versions selected or enabled in any profile are kept. This cannot be undone.`, { title: "Clean up old versions?", kind: "warning", okLabel: "Remove old versions", cancelLabel: "Cancel" })) return
      setBusy(true)
      const errors = await cleanupOldVersions(true)
      if (errors.length) setError(errors.join("; "))
      else setMessage(`Removed ${usage.versions.length} old staged version(s).`)
      setUsage(await getCleanupUsage())
      onChanged()
    } catch (failure) { setError(errorMessage(failure)) } finally { setBusy(false) }
  }
  return <div className="space-y-2">{!compact && <p className="text-xs text-muted-foreground">{usage ? `${formatBytes(usage.oldBytes)} in ${usage.versions.length} removable old version(s); ${formatBytes(usage.totalBytes)} staged in total.` : "Checking staged version usage..."}</p>}{settings && <label className="flex items-center gap-2 text-xs"><Checkbox checked={automatic} onChange={(event) => { setAutomatic(event.target.checked); localStorage.setItem("modmanager.cleanup-automatic", String(event.target.checked)); window.dispatchEvent(new Event("moonpool:cleanup-settings")) }} />Automatically clean up old versions when the threshold is exceeded</label>}{settings && <p className="text-xs text-muted-foreground">Threshold: 1 GB removable, or 50% of staged space when at least 100 MB is removable. Latest and profile-selected or enabled versions are kept.</p>}<Button variant="outline" size="sm" disabled={busy || !usage?.versions.length} onClick={() => void cleanup()}>{busy ? "Cleaning..." : "Clean up old versions"}</Button>{message && <p role="status" className="text-xs text-muted-foreground">{message}</p>}{error && <p role="alert" className="text-xs text-destructive">{error}</p>}</div>
}
