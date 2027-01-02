import { useEffect, useRef, useState } from "react"
import { openUrl } from "@tauri-apps/plugin-opener"
import { LoaderCircle } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { ClearButton } from "@/components/ui/clear-button"
import { ClearableSelect } from "@/components/ui/clearable-select"
import { RunnerCompatibility } from "@/components/runner-compatibility"
import { discoverMods, discoveryBrowserUrl, discoveryCategory, discoveryRequirements, filterDiscovery, type DiscoveryFilters, type DiscoveryResult } from "@/lib/discovery"
import { errorMessage } from "@/lib/errors"
import { listMods, type CatalogMod } from "@/lib/imports"
import { getGameLaunch } from "@/lib/settings"

export function DiscoverView({ onImport }: { onImport: (url: string) => void }) {
  const [query, setQuery] = useState("")
  const [search, setSearch] = useState("")
  const [request, setRequest] = useState(0)
  const [page, setPage] = useState(1)
  const [response, setResponse] = useState<{ key: string; value: DiscoveryResult } | null>(null)
  const [loading, setLoading] = useState(true)
  const [failure, setFailure] = useState<{ key: string; message: string } | null>(null)
  const [filters, setFilters] = useState<DiscoveryFilters>({ source: "", category: "", sort: "source" })
  const [installed, setInstalled] = useState<Record<string, { version: string }>>({})
  const [runner,setRunner]=useState<string|null>(null)
  const searchInput = useRef<HTMLInputElement>(null)
  const installedRequest = useRef<Promise<CatalogMod[]> | null>(null)
  const discoveryRequests = useRef(new Map<string, Promise<DiscoveryResult>>())
  const key = JSON.stringify([request, search, page, filters.source])
  const result = response?.key === key ? response.value : null
  const error = failure?.key === key ? failure.message : null
  const setError = (message: string | null) => setFailure(message ? { key, message } : null)
  useEffect(() => {
    let active = true
    installedRequest.current ??= listMods()
    installedRequest.current.then((mods) => { if (active) setInstalled(Object.fromEntries(mods.filter((mod) => mod.repository || mod.sourceUrl).map((mod) => [(mod.repository ?? mod.sourceUrl ?? "").toLowerCase(), { version: mod.version }]))) }).catch((failure: unknown) => { if (active) setError(errorMessage(failure)) })
    return () => { active = false }
  }, [])
  useEffect(()=>{let active=true; getGameLaunch().then((launch)=>{if(active)setRunner(launch.target)}).catch((error:unknown)=>console.warn("Could not determine runner compatibility",error)); return()=>{active=false}},[])
  useEffect(() => {
    let active = true
    if (!discoveryRequests.current.has(key)) {
      if (discoveryRequests.current.size >= 12) discoveryRequests.current.delete(discoveryRequests.current.keys().next().value!)
      discoveryRequests.current.set(key, discoverMods(search, page, filters.source))
    }
    setLoading(true); setError(null)
    discoveryRequests.current.get(key)!.then((value) => { if (active) setResponse({ key, value }) }).catch((failure: unknown) => { if (active) { discoveryRequests.current.delete(key); setError(errorMessage(failure)) } }).finally(() => { if (active) setLoading(false) })
    return () => { active = false }
  }, [key, search, page, filters.source])
  const pending = !result && (loading || !error)
  const items = filterDiscovery(result?.mods ?? [], filters, installed)
  const options = (key: "source" | "category") => key === "source" ? ["VISE", "GTA6Mods", "GTA6 Mods FR", "GTA6-Mods.io", "Git repositories"] : [...new Set([...(result?.mods ?? []).map((mod) => discoveryCategory(mod.category)), "Audio", "Characters", "Gameplay", "Interface", "Maps", "Other", "Plugins", "Presets", "Scripts", "Textures", "Tools", "Tuning", "Vehicles", "Weapons"].filter(Boolean))].sort()
  return <div className="space-y-5">
    <Card className="border-white/7 bg-card/70"><CardHeader><CardTitle>Discover mods</CardTitle><CardDescription>Experimental. Results are not vetted or endorsed; verify mods before installing.</CardDescription></CardHeader><CardContent className="space-y-3">
      <form className="flex gap-2" onSubmit={(event) => { event.preventDefault(); setPage(1); setSearch(query.trim()); setRequest((current) => current + 1) }}><div className="relative min-w-0 flex-1"><Input ref={searchInput} aria-label="Search mod websites" placeholder="Search mods across supported websites" value={query} maxLength={100} onChange={(event) => setQuery(event.target.value)} className="pr-9" />{(query || search) && <ClearButton label="Clear search" size="icon-sm" iconClassName="size-4" className="right-1" onClear={() => { setQuery(""); setSearch(""); setPage(1); setRequest((current) => current + 1); searchInput.current?.focus() }} />}</div><Button type="submit">Search</Button></form>
      <div className="flex flex-wrap gap-2">
        <ClearableSelect aria-label="Filter by source" value={filters.source} clearLabel="Clear source filter" onClear={() => { setPage(1); setFilters({ ...filters, source: "" }) }} onChange={(event) => { setPage(1); setFilters({ ...filters, source: event.target.value }) }}><option value="">All sources</option>{options("source").map((value) => <option key={value}>{value}</option>)}</ClearableSelect>
        <ClearableSelect aria-label="Filter by category" value={filters.category} clearLabel="Clear category filter" onClear={() => setFilters({ ...filters, category: "" })} onChange={(event) => setFilters({ ...filters, category: event.target.value })}><option value="">All categories</option>{options("category").map((value) => <option key={value}>{value}</option>)}</ClearableSelect>
        <ClearableSelect aria-label="Sort discovery results" value={filters.sort} defaultValue="source" clearLabel="Reset discovery sort" onClear={() => setFilters({ ...filters, sort: "source" })} onChange={(event) => setFilters({ ...filters, sort: event.target.value })}><option value="source">Source order</option><option value="popular">Popularity</option><option value="name">Name</option><option value="added">Date added</option><option value="updated">Recently updated</option><option value="status">Installed status</option></ClearableSelect>
      </div>
    </CardContent></Card>
    {pending && <p role="status" className="flex items-center gap-2 text-sm text-muted-foreground"><LoaderCircle aria-hidden="true" className="size-4 animate-spin" />{page > 1 ? `Loading page ${page}...` : "Loading mods..."}</p>}
    {error && <p role="alert" className="text-sm text-destructive">{error}</p>}
    {result?.errors.map((failure) => <p key={failure} role="alert" className="text-sm text-amber-100">{failure}</p>)}
    {result && !items.length && <p role="status" className="text-sm text-muted-foreground">No mods found.</p>}
    <div data-discovery-grid className="grid gap-3 md:grid-cols-2 2xl:grid-cols-3">{items.map((mod) => { const requirements = discoveryRequirements(mod); return <Card key={mod.id} className="flex h-full flex-col border-white/7 bg-card/70"><CardHeader className="min-h-16"><CardTitle className="line-clamp-2">{mod.name}</CardTitle><CardDescription className="flex items-center gap-1.5"><RunnerCompatibility runners={mod.runners} target={runner} /><span>{mod.sources?.length ? mod.sources.join(" · ") : mod.source}{mod.version ? ` · ${mod.version}` : ""}{mod.category ? ` · ${discoveryCategory(mod.category)}` : ""}</span></CardDescription></CardHeader><CardContent className="flex flex-1 flex-col gap-3"><div className="h-36 w-full shrink-0 overflow-hidden rounded-lg bg-white/5">{mod.thumbnail && <img src={mod.thumbnail} alt="" loading="lazy" referrerPolicy="no-referrer" className="size-full object-cover" onError={(event) => { event.currentTarget.hidden = true }} />}</div><p className="line-clamp-3 min-h-15 text-sm text-muted-foreground">{mod.summary || "No description provided."}</p>{requirements.length > 0 && <p className="text-xs text-muted-foreground">Requirements: {requirements.map((item)=>`${item.id}${item.range ? ` ${item.range}` : ""}`).join(", ")}</p>}<p className="min-h-4 text-xs text-muted-foreground">{mod.downloads != null ? `${mod.downloads.toLocaleString()} downloads` : ""}{mod.installedId || installed[mod.url.toLowerCase()] ? ` · ${mod.installedStatus === "enabled" ? "Deployed" : mod.installedStatus === "disabled" ? "Disabled" : "Staged"}` : ""}</p>{mod.urls && mod.urls.length > 1 && <details className="text-xs text-muted-foreground"><summary className="cursor-pointer">Available sources ({mod.urls.length})</summary><div className="mt-1 flex flex-wrap gap-2">{mod.urls.map((url, index) => <Button key={url} size="xs" variant="ghost" onClick={() => { void openUrl(url).catch((failure: unknown) => setError(errorMessage(failure))) }}>{mod.sources?.[index] ?? "Source"}</Button>)}</div></details>}<div className="mt-auto flex flex-wrap gap-2"><Button size="sm" variant="outline" onClick={() => onImport(mod.repository ?? mod.url)}>Add Mod</Button><Button size="sm" variant="ghost" onClick={() => { void openUrl(discoveryBrowserUrl(mod)).catch((failure: unknown) => setError(errorMessage(failure))) }}>Open in browser</Button></div></CardContent></Card> })}</div>
    {(page > 1 || result?.hasMore) && <div className="flex items-center justify-center gap-3"><Button size="sm" variant="outline" disabled={page === 1 || loading} onClick={() => setPage((current) => current - 1)}>Previous page</Button><span className="text-xs text-muted-foreground">Page {page}</span><Button size="sm" variant="outline" disabled={!result?.hasMore || loading || !items.length} onClick={() => setPage((current) => current + 1)}>Next page</Button></div>}
  </div>
}
