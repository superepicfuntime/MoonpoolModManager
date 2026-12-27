import { Clock3 } from "lucide-react"
import { useEffect, useState } from "react"

import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { actionLabel, getHistory, historyTime, type HistoryItem } from "@/lib/history"
import { listMods, type CatalogMod } from "@/lib/imports"
import { errorMessage } from "@/lib/errors"

export function ActivityView({ revision = 0 }: { revision?: number }) {
  const [items, setItems] = useState<HistoryItem[]>([])
  const [mods, setMods] = useState<CatalogMod[]>([])
  const [modId, setModId] = useState("")
  const [error, setError] = useState<string | null>(null)
  const [loading, setLoading] = useState(true)
  const [knownIds, setKnownIds] = useState<string[]>([])

  useEffect(() => {
    listMods().then(setMods).catch((error: unknown) => setError(errorMessage(error)))
  }, [revision])

  useEffect(() => {
    let active = true
    setLoading(true)
    getHistory(modId || null).then((result) => { if (active) { setItems(result); if (!modId) setKnownIds([...new Set(result.flatMap((item) => item.modId ? [item.modId] : []))]) } }).catch((error: unknown) => { if (active) setError(errorMessage(error)) }).finally(() => { if (active) setLoading(false) })
    return () => { active = false }
  }, [modId, revision])

  return <div className="space-y-6">
    {error && <div role="alert" className="rounded-xl border border-destructive/25 bg-destructive/10 px-4 py-3 text-sm text-destructive">{error}</div>}
    <Card size="sm" className="border-white/7 bg-card/70">
      <CardHeader className="gap-3 border-b border-white/6 pb-2 sm:flex-row sm:items-center sm:justify-between">
        <div><CardTitle className="flex items-center gap-2"><Clock3 className="size-4 text-muted-foreground" />Profile History</CardTitle><CardDescription className="text-xs">Imports, deployments, settings, and rollbacks.</CardDescription></div>
        <select aria-label="Filter history by mod" value={modId} onChange={(event) => setModId(event.target.value)} className="h-8 rounded-lg border border-input bg-card px-2 text-xs"><option value="">All mods and settings</option>{[...new Set([...mods.map((mod) => mod.id), ...knownIds])].map((id) => <option key={id} value={id}>{mods.find((mod) => mod.id === id)?.name ?? `${id} (removed)`}</option>)}</select>
      </CardHeader>
      <CardContent>
        <div>
          {items.map((item) => <div key={item.id} className="grid grid-cols-[20px_minmax(0,1fr)_auto] items-center gap-2 border-b border-white/5 px-2 py-1.5 text-xs last:border-0 hover:bg-white/[0.025]">
            <Clock3 className="size-3.5 text-muted-foreground" />
            <div className="min-w-0 truncate"><span className="font-medium">{actionLabel(item.action)}</span><span className="ml-2 text-muted-foreground" title={item.detail}>{item.detail}</span></div><time className="whitespace-nowrap text-[11px] text-muted-foreground/70" title={item.createdAt}>{historyTime(item.createdAt)}</time>
          </div>)}
          {!loading && items.length === 0 && <p className="py-12 text-center text-sm text-muted-foreground">No activity yet.</p>}
        </div>
      </CardContent>
    </Card>
  </div>
}
