import { CircleAlert, Clock3 } from "lucide-react"
import { useEffect, useState } from "react"
import { confirmAction as ask } from "@/lib/confirmation"

import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Button } from "@/components/ui/button"
import { ClearableSelect } from "@/components/ui/clearable-select"
import { actionLabel, clearError, clearErrors, getErrors, getHistory, historyTime, modActionLabel, type ErrorHistoryItem, type HistoryItem } from "@/lib/history"
import { listMods, type CatalogMod } from "@/lib/imports"
import { errorMessage } from "@/lib/errors"
import { ErrorNotice } from "@/components/error-notice"
import { errorGuidance } from "@/lib/error-guidance"

export function ActivityView({ revision = 0 }: { revision?: number }) {
  const [items, setItems] = useState<HistoryItem[]>([])
  const [mods, setMods] = useState<CatalogMod[]>([])
  const [modId, setModId] = useState("")
  const [error, setError] = useState<string | null>(null)
  const [loading, setLoading] = useState(true)
  const [knownIds, setKnownIds] = useState<string[]>([])
  const [errors, setErrors] = useState<ErrorHistoryItem[]>([])
  const [errorHistoryError, setErrorHistoryError] = useState<string | null>(null)
  const [loadingErrors, setLoadingErrors] = useState(true)
  const [clearing, setClearing] = useState(false)
  const [expandedErrors, setExpandedErrors] = useState<Record<number, boolean>>({})

  useEffect(() => {
    listMods().then(setMods).catch((error: unknown) => setError(errorMessage(error)))
  }, [revision])

  useEffect(() => {
    let active = true
    setLoading(true)
    getHistory(modId || null).then((result) => { if (active) { setItems(result); if (!modId) setKnownIds([...new Set(result.flatMap((item) => item.modId ? [item.modId] : []))]) } }).catch((error: unknown) => { if (active) setError(errorMessage(error)) }).finally(() => { if (active) setLoading(false) })
    return () => { active = false }
  }, [modId, revision])

  useEffect(() => {
    let active = true
    setLoadingErrors(true)
    const refresh = () => { getErrors().then((result) => { if (active) { setErrors(result); setErrorHistoryError(null) } }).catch((error: unknown) => { if (active) setErrorHistoryError(errorMessage(error)) }).finally(() => { if (active) setLoadingErrors(false) }) }
    refresh()
    window.addEventListener("moonpool:errors", refresh)
    window.addEventListener("focus", refresh)
    return () => { active = false; window.removeEventListener("moonpool:errors", refresh); window.removeEventListener("focus", refresh) }
  }, [revision])

  async function clear() {
    try {
      if (!await ask("Clear the saved error history? This does not change your mods or clear successful activity.", { title: "Clear error history?", kind: "warning", okLabel: "Clear errors", cancelLabel: "Cancel" })) return
      setClearing(true)
      await clearErrors()
      setErrors([])
      setExpandedErrors({})
      setErrorHistoryError(null)
      window.dispatchEvent(new Event("moonpool:errors"))
    } catch (error) { setErrorHistoryError(errorMessage(error)) } finally { setClearing(false) }
  }

  async function clearOne(id:number) {
    try { await clearError(id); setErrors((current)=>current.filter((item)=>item.id!==id)); setExpandedErrors((current)=>{const next={...current};delete next[id];return next}); setErrorHistoryError(null); window.dispatchEvent(new Event("moonpool:errors")) }
    catch(error) { setErrorHistoryError(errorMessage(error)) }
  }

  return <div className="space-y-6">
    {error && <ErrorNotice source="Activity" message={error} onDismiss={() => setError(null)} />}
    <Card size="sm" className="border-white/7 bg-card/70">
      <CardHeader className="flex flex-col gap-3 border-b border-white/6 pb-2 sm:flex-row sm:items-center sm:justify-between">
        <div className="min-w-0 flex-1"><CardTitle className="flex items-center gap-2"><CircleAlert className="size-4 text-destructive" />Errors</CardTitle><CardDescription className="text-xs">Recent errors are saved here, even after dismissal or restart. Repeats are combined.</CardDescription></div>
        <div className="flex shrink-0 flex-wrap gap-2">{errors.length > 1 && <Button size="sm" variant="outline" onClick={() => setExpandedErrors(Object.fromEntries(errors.map((item) => [item.id, !errors.every((entry, index) => expandedErrors[entry.id] ?? index === 0)])))}>{errors.every((item, index) => expandedErrors[item.id] ?? index === 0) ? "Collapse all" : "Expand all"}</Button>}<Button size="sm" variant="outline" disabled={clearing || !errors.length} onClick={() => void clear()}>{clearing ? "Clearing..." : "Clear errors"}</Button></div>
      </CardHeader>
      <CardContent>
        {errorHistoryError && <ErrorNotice source="Activity" message={errorHistoryError} record={false} onDismiss={() => setErrorHistoryError(null)} />}
        {loadingErrors && <p role="status" className="py-6 text-center text-sm text-muted-foreground">Loading errors...</p>}
        {errors.map((item, index) => <div key={item.id} className="space-y-1 border-b border-white/5 py-2 text-xs last:border-0">
          <div className="flex flex-wrap items-center gap-2"><span className="font-medium">{item.source}{item.modId ? ` · ${mods.find((mod) => mod.id === item.modId)?.name ?? item.modId}` : ""}</span><time className="text-muted-foreground" title={item.createdAt}>{historyTime(item.lastSeenAt)}</time>{item.occurrences > 1 && <span className="text-muted-foreground">{item.occurrences} occurrences</span>}<Button size="xs" variant="ghost" aria-label={`Clear error ${item.id}`} onClick={()=>void clearOne(item.id)} className="ml-auto">Clear</Button></div>
          <p className="whitespace-pre-wrap break-words text-destructive">{item.message}</p>
          <details open={expandedErrors[item.id] ?? index === 0} onToggle={(event) => { const open = event.currentTarget.open; if (open !== (expandedErrors[item.id] ?? index === 0)) setExpandedErrors((current) => ({ ...current, [item.id]: open })) }} className="text-muted-foreground"><summary className="cursor-pointer text-foreground">Details & possible fixes</summary><div className="mt-2 space-y-2"><p>First seen: {historyTime(item.createdAt)}. Last seen: {historyTime(item.lastSeenAt)}.{item.modId ? ` Mod ID: ${item.modId}.` : ""}</p><ul className="list-inside list-disc">{errorGuidance(item.source, item.message).map((guidance) => <li key={guidance}>{guidance}</li>)}</ul></div></details>
        </div>)}
        {!loadingErrors && !errorHistoryError && errors.length === 0 && <p className="py-6 text-center text-sm text-muted-foreground">No errors recorded.</p>}
      </CardContent>
    </Card>
    <Card size="sm" className="border-white/7 bg-card/70">
      <CardHeader className="flex flex-col gap-3 border-b border-white/6 pb-2 sm:flex-row sm:items-center sm:justify-between">
        <div className="min-w-0 flex-1"><CardTitle className="flex items-center gap-2"><Clock3 className="size-4 text-muted-foreground" />Profile History</CardTitle><CardDescription className="text-xs">Imports, deployments, settings, and rollbacks.</CardDescription></div>
        <ClearableSelect aria-label="Filter history by mod" value={modId} onClear={() => setModId("")} clearLabel="Clear history filter" onChange={(event) => setModId(event.target.value)}><option value="">All mods and settings</option>{[...new Set([...mods.map((mod) => mod.id), ...knownIds])].map((id) => <option key={id} value={id}>{mods.find((mod) => mod.id === id)?.name ?? `${id} (removed)`}</option>)}</ClearableSelect>
      </CardHeader>
      <CardContent>
        <div>
          {items.map((item) => <div key={item.id} className="grid grid-cols-[20px_minmax(0,1fr)_auto] items-center gap-2 border-b border-white/5 px-2 py-1.5 text-xs last:border-0 hover:bg-white/[0.025]">
            <Clock3 className="size-3.5 text-muted-foreground" />
            <div className="min-w-0 truncate"><span className="font-medium">{modActionLabel(item) ?? actionLabel(item.action)}</span><span className="ml-2 text-muted-foreground" title={item.detail}>{item.detail}</span></div><time className="whitespace-nowrap text-[11px] text-muted-foreground/70" title={item.createdAt}>{historyTime(item.createdAt)}</time>
          </div>)}
          {!loading && items.length === 0 && <p className="py-12 text-center text-sm text-muted-foreground">No activity yet.</p>}
        </div>
      </CardContent>
    </Card>
  </div>
}
