import { Boxes, Search } from "lucide-react"
import { useEffect, useMemo, useRef, useState } from "react"
import { ask } from "@tauri-apps/plugin-dialog"
import { openUrl } from "@tauri-apps/plugin-opener"
import { Tooltip } from "radix-ui"

import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { folderHasChanges, getFolderUpdates, listMods, removeMod, statusLabel, type CatalogMod, type FolderUpdate, type ModEditData } from "@/lib/imports"
import { applyDeployment, disableMod, getStagingIssues, planDeployment, resetStaging, verifyDeployments, type DeploymentPlan, type Resolution, type StagingIssue } from "@/lib/deployment"
import { getVersions, removeVersion, type VersionInfo } from "@/lib/history"
import { checkModUpdates, listModReleases, sourceLabel, type Release, type UpdateResult } from "@/lib/github"
import { GithubRelease } from "@/components/github-release"
import type { PendingImport } from "@/types"
import { dependencyIssueLabel, getDependencyIssues, type DependencyWarning } from "@/lib/dependencies"
import { Checkbox } from "@/components/ui/checkbox"
import { Modal } from "@/components/ui/modal"
import { DeployAllDialog, deployConflict, type PlannedDeployment } from "@/components/library/deploy-all-dialog"
import { DeploymentReviewDialog } from "@/components/library/deployment-review-dialog"
import { DisableAllDialog } from "@/components/library/disable-all-dialog"
import { EditModDialog } from "@/components/library/edit-mod-dialog"
import { FileReviewDialog } from "@/components/library/file-review-dialog"
import { LibraryTable } from "@/components/library/library-table"
import { coalesce } from "@/lib/coalesce"
import { HorizontalScrollHint } from "@/components/horizontal-scroll-hint"
import { librarySort, librarySorts, sortLibraryMods, type LibrarySort } from "@/lib/library-sort"
import { deploySelectedMods, orderDeployments, runDisableAll } from "@/lib/library-actions"
import { errorMessage } from "@/lib/errors"

export function LibraryView({ onOpenImport, updates, folderChanges, onFolderChanges, onUpdatesChecked, onCatalogChange, revision = 0, searchRequest = 0 }: { onOpenImport: (pending: PendingImport) => void; updates: Record<string, UpdateResult>; folderChanges: Record<string, FolderUpdate>; onFolderChanges: (updates: Record<string, FolderUpdate>) => void; onUpdatesChecked: (updates: Record<string, UpdateResult>) => void; onCatalogChange: () => void; revision?: number; searchRequest?: number }) {
  const [query, setQuery] = useState("")
  const searchInput = useRef<HTMLInputElement>(null)
  const tableScroll = useRef<HTMLDivElement>(null)
  const [sort, setSort] = useState<LibrarySort>(() => librarySort(localStorage.getItem("modmanager.library-sort")))
  const [mods, setMods] = useState<CatalogMod[]>([])
  const [dependencyIssues, setDependencyIssues] = useState<Record<string, DependencyWarning[]>>({})
  const [verification, setVerification] = useState<Record<string, string[]>>({})
  const [verifying, setVerifying] = useState(false)
  const verificationRequest = useRef(0)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [plan, setPlan] = useState<DeploymentPlan | null>(null)
  const [fileReview, setFileReview] = useState<{ mod: CatalogMod; version: string } | null>(null)
  const [stagingIssues, setStagingIssues] = useState<StagingIssue[]>([])
  const [fileReviewLoading, setFileReviewLoading] = useState(false)
  const [fileReviewError, setFileReviewError] = useState<string | null>(null)
  const [choices, setChoices] = useState<Record<string, Resolution>>({})
  const [busy, setBusy] = useState(false)
  const [notice, setNotice] = useState<string | null>(null)
  const [keepEdits, setKeepEdits] = useState(false)
  const [versionMod, setVersionMod] = useState<CatalogMod | null>(null)
  const [versions, setVersions] = useState<VersionInfo[]>([])
  const [selectedVersion, setSelectedVersion] = useState("")
  const [sourceMod, setSourceMod] = useState<CatalogMod | null>(null)
  const [editingMod, setEditingMod] = useState<CatalogMod | null>(null)
  const editCache = useRef<Record<string, ModEditData>>({})
  const [update, setUpdate] = useState<UpdateResult | null>(null)
  const [releases, setReleases] = useState<Release[]>([])
  const [includePrereleases, setIncludePrereleases] = useState(false)
  const [releasesBusy, setReleasesBusy] = useState(false)
  const [deployAllOpen, setDeployAllOpen] = useState(false)
  const [deployLoading, setDeployLoading] = useState(false)
  const [deployProgress, setDeployProgress] = useState({ done: 0, total: 0 })
  const deployRequest = useRef(0)
  const [deployPlans, setDeployPlans] = useState<PlannedDeployment[]>([])
  const [deploySelected, setDeploySelected] = useState<Record<string, boolean>>({})
  const [deployApplied, setDeployApplied] = useState<Record<string, boolean>>({})
  const [deployErrors, setDeployErrors] = useState<Record<string, string>>({})
  const [disableAllOpen, setDisableAllOpen] = useState(false)
  const [disableProgress, setDisableProgress] = useState({ done: 0, total: 0 })
  const [disabling, setDisabling] = useState(false)
  const [disableFailures, setDisableFailures] = useState<Array<{ id: string; error: string }>>([])
  const [updateAllOpen, setUpdateAllOpen] = useState(false)
  const [updateQueue, setUpdateQueue] = useState<string[]>(() => sessionStorage.getItem("modmanager.update-queue")?.split(",").filter(Boolean) ?? [])
  const availableUpdates = mods.filter((mod) => mod.status !== "disabled" && ["newer", "manual"].includes(updates[mod.id]?.comparison ?? "") && updates[mod.id]?.release)
  const verifyFiles = useMemo(() => coalesce(async () => {
    const request = ++verificationRequest.current
    setVerifying(true)
    try {
      const result = await verifyDeployments()
      if (request === verificationRequest.current) setVerification(result ?? {})
    } catch (error) {
      if (request === verificationRequest.current) setError(errorMessage(error))
    } finally {
      if (request === verificationRequest.current) setVerifying(false)
    }
  }), [])
  useEffect(() => {
    let active = true
    listMods().then((result) => { if (active) setMods(result) }).catch((error: unknown) => { if (active) setError(errorMessage(error)) }).finally(() => { if (active) setLoading(false) })
    getDependencyIssues().then((issues) => { if (active) setDependencyIssues(issues) }).catch((error: unknown) => { if (active) setError(errorMessage(error)) })
    void verifyFiles()
    const onFocus = () => { void verifyFiles() }
    window.addEventListener("focus", onFocus)
    return () => { active = false; verificationRequest.current++; window.removeEventListener("focus", onFocus) }
  }, [])
  useEffect(() => {
    if (!revision) return
    editCache.current = {}
    listMods().then(setMods).catch((error: unknown) => setError(errorMessage(error)))
    getDependencyIssues().then(setDependencyIssues).catch((error: unknown) => setError(errorMessage(error)))
    void verifyFiles()
  }, [revision])
  useEffect(() => { if (searchRequest) searchInput.current?.focus() }, [searchRequest])
  const filtered = useMemo(() => {
    const normalized = query.trim().toLowerCase()
    return sortLibraryMods(mods.filter((mod) => [mod.name, mod.id, mod.source].join(" ").toLowerCase().includes(normalized)), sort, updates, (mod) => sourceLabel(mod.repository, mod.source), Object.fromEntries(Object.entries(folderChanges).filter(([, change]) => folderHasChanges(change))))
  }, [mods, query, sort, updates, folderChanges])

  async function refresh() {
    const result = await listMods()
    setMods(result)
    try { setDependencyIssues(await getDependencyIssues()) } catch (error) { setError(errorMessage(error)) }
    void verifyFiles()
    onCatalogChange()
  }

  async function openSource(repository: string) {
    try { await openUrl(repository) } catch (error) { setError(errorMessage(error)) }
  }

  async function review(mod: CatalogMod, version = mod.version) {
    setBusy(true)
    setError(null)
    setNotice(null)
    try {
      setPlan(await planDeployment(mod.id, version))
      setVersionMod(null)
      setSourceMod(null)
      setEditingMod(null)
      setChoices({})
      setKeepEdits(false)
    } catch (error) {
      const message = errorMessage(error)
      if (message.includes("staged file")) { void openFileReview(mod, version, message) }
      else setError(message)
    } finally { setBusy(false) }
  }

  async function openFileReview(mod: CatalogMod, version = mod.version, initialError: string | null = null) {
    setFileReview({ mod, version })
    setFileReviewLoading(true)
    setFileReviewError(initialError)
    setStagingIssues([])
    setPlan(null)
    setVersionMod(null)
    setEditingMod(null)
    setSourceMod(null)
    try { setStagingIssues(await getStagingIssues(mod.id, version)) } catch (error) { setFileReviewError(errorMessage(error)) } finally { setFileReviewLoading(false) }
  }

  async function resetFiles() {
    if (!fileReview) return
    try {
      const confirmed = await ask(`Reset changed staging files for ${fileReview.mod.name} ${fileReview.version} to their recorded hashes? This only restores matching known-good copies; it does not overwrite game files.`, { title: "Reset staging files?", kind: "warning", okLabel: "Reset staging", cancelLabel: "Cancel" })
      if (!confirmed) return
      setBusy(true)
      setFileReviewError(null)
      const count = await resetStaging(fileReview.mod.id, fileReview.version, true)
      setStagingIssues(await getStagingIssues(fileReview.mod.id, fileReview.version))
      setNotice(`Reset ${count} staging file(s) to their recorded hashes.`)
      await refresh()
    } catch (error) { setFileReviewError(errorMessage(error)) } finally { setBusy(false) }
  }

  async function showVersions(mod: CatalogMod) {
    setBusy(true)
    setError(null)
    try {
      const result = await getVersions(mod.id)
      setVersionMod(mod)
      setPlan(null)
      setSourceMod(null)
      setEditingMod(null)
      setVersions(result)
      setSelectedVersion(mod.version)
    } catch (error) {
      setError(errorMessage(error))
    } finally { setBusy(false) }
  }

  function openEdit(mod: CatalogMod) {
    setError(null)
    setNotice(null)
    setPlan(null)
    setSourceMod(null)
    setVersionMod(null)
    setEditingMod(mod)
  }

  function editSaved(previousId: string, saved: CatalogMod) {
    setEditingMod(saved)
    setMods((current) => current.map((mod) => mod.id === previousId ? saved : mod))
    setNotice(previousId !== saved.id ? `Mod ID changed to ${saved.id}. Dependency references were updated.` : "Mod changes saved.")
    void refresh().catch((error: unknown) => setError(errorMessage(error)))
  }

  async function apply() {
    if (!plan) return
    setBusy(true)
    setError(null)
    try {
      const result = await applyDeployment({
        modId: plan.modId, version: plan.version,
        resolutions: plan.files.filter((file) => choices[file.destination]).map((file) => ({ destination: file.destination, action: choices[file.destination], observedHash: file.existingHash })),
      })
      setNotice(result.hardLinks + result.copies + result.symlinks + result.removed === 0 ? `${plan.modId} ${plan.version} is already applied; no files changed.` : `Applied ${plan.modId} ${plan.version}. Hard links: ${result.hardLinks}; copies: ${result.copies}; symbolic links: ${result.symlinks}; removed: ${result.removed}.`)
      setPlan(null)
      await refresh()
    } catch (error) {
      setError(errorMessage(error))
    } finally { setBusy(false) }
  }

  async function disable(mod: CatalogMod) {
    setBusy(true)
    setError(null)
    setNotice(null)
    try {
      await disableMod(mod.id, keepEdits)
      setNotice(`Disabled ${mod.name}. Staged versions were retained.`)
      setKeepEdits(false)
      await refresh()
    } catch (error) {
      setError(errorMessage(error))
    } finally { setBusy(false) }
  }

  async function disableAll() {
    const candidates = mods.filter((mod) => mod.status === "enabled")
    setBusy(true)
    setDisabling(true)
    setDisableFailures([])
    setError(null)
    setNotice(null)
    try {
      const failures = await runDisableAll(candidates.map((mod) => mod.id), (id) => disableMod(id, keepEdits), (done, total) => setDisableProgress({ done, total }))
      setDisableFailures(failures)
      if (failures.length) setError(`${failures.length} mod(s) could not be disabled. The others were disabled; review the errors below.`)
      else { setNotice(`Disabled ${candidates.length} mod(s). Staged versions were retained.`); setDisableAllOpen(false) }
      setKeepEdits(false)
    } finally {
      try { await refresh() } catch (error) { setError((current) => [current, errorMessage(error)].filter(Boolean).join("; ")) }
      setBusy(false)
      setDisabling(false)
    }
  }

  async function remove(mod: CatalogMod) {
    setError(null)
    try {
      const confirmed = await ask(`Remove ${mod.name} and all staged versions? Verified managed files will be disabled and restored; backups will be retained. This cannot be undone from the catalog.`, { title: "Remove mod?", kind: "warning", okLabel: "Remove permanently", cancelLabel: "Cancel" })
      if (!confirmed) return
    } catch (error) {
      setError(errorMessage(error))
      return
    }
    setBusy(true)
    try {
      await removeMod(mod.id, true, keepEdits)
      setNotice(`Removed ${mod.name}. Original backups were retained.`)
      setKeepEdits(false)
      await refresh()
    } catch (error) {
      setError(errorMessage(error))
    } finally { setBusy(false) }
  }

  async function selectVersion(version: string) {
    if (!versionMod) return
    setSelectedVersion(version)
    setError(null)
  }

  async function deleteVersion() {
    if (!versionMod || !selectedVersion) return
    try {
      const confirmed = await ask(`Remove staged version ${selectedVersion} of ${versionMod.name}? This cannot be undone. Backups and history are retained.`, { title: "Remove version?", kind: "warning", okLabel: "Remove version", cancelLabel: "Cancel" })
      if (!confirmed) return
      setBusy(true)
      await removeVersion(versionMod.id, selectedVersion, true)
      const remaining = await getVersions(versionMod.id)
      setVersions(remaining)
      setSelectedVersion(remaining[0]?.version ?? "")
      setNotice(`Removed version ${selectedVersion}.`)
      await refresh()
    } catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  async function checkUpdate(mod: CatalogMod) {
      setBusy(true)
      setError(null)
      try {
        const result = await checkModUpdates(mod.id)
        setUpdate(result)
        onUpdatesChecked({ [mod.id]: result })
        if (!result.release) setNotice("No stable release found, or the repository is unavailable.")
        else if (editingMod) setNotice(result.comparison === "newer" || result.comparison === "manual" ? `Update available: ${result.release.tag}.` : `Latest stable release: ${result.release.tag}.`)
      } catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  function openUpdate(mod: CatalogMod) {
    const result = updates[mod.id]
    if (!result?.release) { void checkUpdate(mod); return }
    setSourceMod(mod)
    setUpdate(result)
    setReleases(result.release ? [result.release] : [])
    setIncludePrereleases(false)
    void loadReleases(mod.id, false)
    setPlan(null)
    setVersionMod(null)
    setEditingMod(null)
  }

  async function loadReleases(modId: string, include: boolean) {
    setReleasesBusy(true)
    try {
      const result = await listModReleases(modId, include)
      setReleases((current) => result.length ? result : current.filter((release) => !release.prerelease))
      setUpdate((current) => {
        if (!current?.release) return current
        const selected = result.find((release) => release.tag === current.release?.tag)
        return selected ? { ...current, release: selected } : result[0] ? { ...current, release: result[0] } : !include && current.release.prerelease ? { ...current, release: null } : current
      })
    } catch (error) { setError(errorMessage(error)) } finally { setReleasesBusy(false) }
  }

  function reviewNextUpdate() {
    const next = updateQueue.find((id) => updates[id]?.release)
    if (!next) return
    const remaining = updateQueue.filter((id) => id !== next)
    setUpdateQueue(remaining)
    sessionStorage.setItem("modmanager.update-queue", remaining.join(","))
    const mod = mods.find((mod) => mod.id === next)
    if (mod) { setUpdateAllOpen(false); openUpdate(mod) }
  }

  async function checkAll() {
      setBusy(true)
      setError(null)
      try {
        const linked = mods.filter((mod) => mod.repository && mod.status !== "disabled")
        const folders = await getFolderUpdates()
        onFolderChanges(folders)
        const results = await Promise.allSettled(linked.map(async (mod) => [mod.id, await checkModUpdates(mod.id)] as const))
        const successes = results.flatMap((result) => result.status === "fulfilled" ? [result.value] : [])
        const failures = results.flatMap((result) => result.status === "rejected" ? [errorMessage(result.reason)] : [])
        onUpdatesChecked(Object.fromEntries(successes))
        setNotice(`${successes.filter(([, result]) => result.comparison === "newer" || result.comparison === "manual").length} repository update(s) and ${Object.values(folders).filter(folderHasChanges).length} folder change(s) to review.`)
        if (failures.length) setError(failures.join("; "))
      } catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  async function downloadUpdate(asset: { id: number; name: string }) {
      if (!update?.release || !sourceMod) { setError("Select an update before downloading."); return }
      setSourceMod(null)
      onOpenImport({ asset, modId: sourceMod.id, name: sourceMod.name, repository: update.repository, version: update.release.tag, loader: sourceMod.loader })
  }

  function reviewFolder(mod: CatalogMod) {
    const update = folderChanges[mod.id]
    if (!update || update.error) { setError(update?.error ?? "No folder changes to review."); return }
    onOpenImport({ path: update.path, source: "folder", modId: mod.id, name: mod.name, repository: "", version: update.suggestedVersion ?? "", currentVersion: mod.version })
  }

  async function openDeployAll() {
    const request = ++deployRequest.current
    setDeployAllOpen(true)
    setDeployLoading(true)
    setBusy(true)
    setError(null)
    const candidates = mods.filter((mod) => mod.status === "staged")
    setDeployPlans(candidates.map((mod) => ({ mod })))
    setDeploySelected({})
    setDeployApplied({})
    setDeployErrors({})
    setDeployProgress({ done: 0, total: candidates.length })
    const issues = await getDependencyIssues().catch((error: unknown) => { if (request === deployRequest.current) setError(errorMessage(error)); return null })
    if (issues && request === deployRequest.current) setDependencyIssues(issues)
    let done = 0
    for (const mod of candidates) {
      let item: PlannedDeployment
      try { item = { mod, plan: await planDeployment(mod.id, mod.version) } } catch (error) { item = { mod, error: errorMessage(error) } }
      if (request !== deployRequest.current) return
      setDeployPlans((current) => current.map((entry) => entry.mod.id === mod.id ? item : entry))
      if (!deployConflict(item)) setDeploySelected((current) => ({ ...current, [mod.id]: true }))
      done += 1
      setDeployProgress({ done, total: candidates.length })
    }
    setDeployLoading(false)
    setBusy(false)
  }

  async function deployAll() {
    setBusy(true)
    setError(null)
    setDeployErrors({})
    try {
      const items = orderDeployments(deployPlans.filter((item) => !deployConflict(item) && !deployApplied[item.mod.id]), deploySelected)
      const failure = await deploySelectedMods(items, deployApplied, async (item) => { await applyDeployment({ modId: item.mod.id, version: item.mod.version, resolutions: [] }) }, (id) => {
        setDeployApplied((current) => ({ ...current, [id]: true }))
        setDeploySelected((current) => ({ ...current, [id]: false }))
      })
      if (failure) {
        const mod = items.find((item) => item.mod.id === failure.id)?.mod
        setDeployErrors({ [failure.id]: failure.error })
        setError(`${mod?.name ?? failure.id}: ${failure.error}. Previously deployed mods were kept; retry after resolving this error.`)
        await refresh().catch((refreshError: unknown) => setError(`${mod?.name ?? failure.id}: ${failure.error}. Could not refresh the catalog: ${errorMessage(refreshError)}`))
        return
      }
      setNotice("Selected mods deployed.")
      setDeployAllOpen(false)
      await refresh()
    } catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  const enabledMods = mods.filter((mod) => mod.status === "enabled")
  const enabling = Boolean(plan && mods.find((mod) => mod.id === plan.modId)?.status === "disabled")

  return <Tooltip.Provider delayDuration={250}><div className="space-y-6">
    {error && !plan && !deployAllOpen && !disableAllOpen && !editingMod && !sourceMod && !versionMod && !fileReview && !updateAllOpen && <div role="alert" className="rounded-xl border border-destructive/25 bg-destructive/10 px-4 py-3 text-sm text-destructive">{error}</div>}
    {notice && <div role="status" className="rounded-xl border border-theme-accent/20 bg-theme-accent/8 px-4 py-3 text-sm text-theme-accent-soft">{notice}</div>}
    {Object.keys(dependencyIssues).length > 0 && <div role="status" className="space-y-1 rounded-xl border border-amber-300/20 bg-amber-300/8 px-4 py-3 text-sm text-amber-100"><p className="font-medium">Deployment issues: missing or unavailable dependencies</p>{mods.filter((mod) => dependencyIssues[mod.id]?.length).map((mod) => <p key={mod.id} className="text-xs text-amber-100/80">{mod.name}: {dependencyIssues[mod.id].map((warning) => `${dependencyIssueLabel(warning)}: ${warning.id}`).join("; ")}. Open {mod.status === "disabled" ? "Enable" : mod.status === "enabled" ? "Versions to review the deployed version" : "Deploy"} to review.</p>)}</div>}
    <Card className="border-white/7 bg-card/70">
      <CardHeader className="gap-4 border-b border-white/6 sm:flex-row sm:items-center sm:justify-between">
        <div><CardTitle>Mod Library</CardTitle><CardDescription>{loading ? "Loading..." : `${filtered.length} of ${mods.length} mods`}</CardDescription></div>
        <div className="flex flex-wrap items-center gap-2"><div className="relative w-56"><Search className="absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" /><Input ref={searchInput} aria-label="Search mods" value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search mods..." className="pl-9" /></div><select aria-label="Sort mods" value={sort} onChange={(event) => { const next = librarySort(event.target.value); setSort(next); localStorage.setItem("modmanager.library-sort", next) }} className="h-8 rounded-lg border border-input bg-card px-2 text-xs">{librarySorts.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}</select><Button variant="outline" disabled={busy || !mods.some((mod) => mod.status !== "disabled" && (mod.repository || mod.source === "folder"))} onClick={() => void checkAll()}>Check Updates</Button>{availableUpdates.length > 0 && <Button variant="outline" onClick={() => { const queue = availableUpdates.map((mod) => mod.id); setUpdateQueue(queue); sessionStorage.setItem("modmanager.update-queue", queue.join(",")); setUpdateAllOpen(true) }}>Update All ({availableUpdates.length})</Button>}{updateQueue.some((id) => updates[id]?.release && mods.find((mod) => mod.id === id)?.status !== "disabled") && <Button variant="outline" onClick={() => setUpdateAllOpen(true)}>Continue Updates ({updateQueue.filter((id) => updates[id]?.release && mods.find((mod) => mod.id === id)?.status !== "disabled").length})</Button>}<Button variant="outline" disabled={busy || !mods.some((mod) => mod.status === "staged")} onClick={() => void openDeployAll()}>Deploy All</Button><Button variant="outline" disabled={busy || enabledMods.length === 0} onClick={() => { setKeepEdits(false); setDisableFailures([]); setDisableProgress({ done: 0, total: 0 }); setDisableAllOpen(true) }}>Disable All</Button><Button variant="outline" disabled={busy || verifying || enabledMods.length === 0} onClick={() => void verifyFiles()}>{verifying ? "Verifying..." : "Verify Files"}</Button></div>
      </CardHeader>
      <HorizontalScrollHint target={tableScroll} label="Scroll horizontally for more columns and mod actions." />
      <CardContent ref={tableScroll} data-scroll-overlay="library-table" className="overflow-x-auto p-0">
        {filtered.length > 0 && <LibraryTable
          mods={filtered}
          busy={busy}
          updates={updates}
          folderChanges={folderChanges}
          verification={verification}
          dependencyIssues={dependencyIssues}
          onOpenSource={(url) => void openSource(url)}
          onReviewFolder={reviewFolder}
          onUpdate={openUpdate}
          onDeploy={(mod) => void review(mod)}
          onReviewFiles={(mod) => void openFileReview(mod)}
          onEdit={openEdit}
          onVersions={(mod) => void showVersions(mod)}
          onDisable={(mod) => void disable(mod)}
          onRemove={(mod) => void remove(mod)}
        />}
        {!loading && filtered.length === 0 && <div className="py-16 text-center"><Boxes className="mx-auto mb-3 size-7 text-muted-foreground" /><p className="text-sm font-medium">{mods.length ? "No matching mods" : "No mods staged yet"}</p><p className="mt-1 text-xs text-muted-foreground">{mods.length ? "Try another name, ID, or source." : "Use Add Mod to stage your first mod."}</p>{query && <Button className="mt-3" variant="outline" onClick={() => setQuery("")}>Clear Search</Button>}</div>}
      </CardContent>
    </Card>
    <DisableAllDialog
      open={disableAllOpen}
      mods={mods}
      enabledCount={enabledMods.length}
      error={error}
      disabling={disabling}
      progress={disableProgress}
      failures={disableFailures}
      keepEdits={keepEdits}
      onKeepEdits={setKeepEdits}
      onConfirm={() => void disableAll()}
      onClose={() => { setKeepEdits(false); setDisableAllOpen(false) }}
    />
    <Modal open={updateAllOpen} title="Update All Mods" description="Review each selected update before staging it." onClose={() => setUpdateAllOpen(false)}>
      <div className="space-y-2">{availableUpdates.map((mod) => <label key={mod.id} className="flex items-center gap-2 rounded-lg border border-white/8 p-2 text-sm"><Checkbox checked={updateQueue.includes(mod.id)} onChange={(event) => { const next = event.target.checked ? [...new Set([...updateQueue, mod.id])] : updateQueue.filter((id) => id !== mod.id); setUpdateQueue(next); sessionStorage.setItem("modmanager.update-queue", next.join(",")) }} />{mod.name} · {updates[mod.id].release?.tag}</label>)}{availableUpdates.length === 0 && <p className="text-sm text-muted-foreground">No updates available.</p>}</div>
      <div className="mt-4 flex justify-end"><Button disabled={!updateQueue.some((id) => updates[id]?.release)} onClick={reviewNextUpdate}>Review Next Update</Button></div>
    </Modal>
    <DeployAllDialog
      open={deployAllOpen}
      plans={deployPlans}
      selected={deploySelected}
      applied={deployApplied}
      errors={deployErrors}
      error={error}
      planning={deployLoading}
      progress={deployProgress}
      busy={busy}
      onSelect={(selection) => setDeploySelected((current) => ({ ...current, ...selection }))}
      onReview={(mod) => { setDeployAllOpen(false); void review(mod) }}
      onDeploy={() => void deployAll()}
      onClose={() => { deployRequest.current++; setDeployAllOpen(false); setDeployLoading(false); setBusy(false) }}
    />
    {editingMod && <EditModDialog
      mod={editingMod}
      cache={editCache}
      busy={busy}
      error={error}
      notice={notice}
      onBusy={setBusy}
      onError={setError}
      onCheckUpdate={(mod) => void checkUpdate(mod)}
      onSaved={editSaved}
      onClose={() => setEditingMod(null)}
    />}
    {sourceMod && <Modal open title={`Update: ${sourceMod.name}`} description="Review a release before downloading it." onClose={() => setSourceMod(null)}><div className="space-y-3">{update && <p className="text-xs text-muted-foreground">{update.comparison === "manual" ? "The release tag is not semantic; review it manually." : update.comparison === "newer" ? "A newer release is available." : update.comparison === "same" ? "This release matches the current version." : update.comparison === "older" ? "This release is older than the current version." : "No stable release found."}</p>}{update?.release && <><div className="flex flex-wrap items-center gap-3"><label className="flex items-center gap-2 text-xs"><span>Release version</span><select aria-label="Release version" value={update.release.tag} disabled={releasesBusy} onChange={(event) => { const selected = releases.find((release) => release.tag === event.target.value); if (selected) setUpdate((current) => current ? { ...current, release: selected } : current) }} className="h-8 rounded-lg border border-input bg-card px-2 text-xs">{releases.map((release) => <option key={release.tag} value={release.tag}>{release.tag}{release.prerelease ? " (prerelease)" : ""}</option>)}</select></label><label className="flex items-center gap-2 text-xs"><Checkbox checked={includePrereleases} disabled={releasesBusy} onChange={(event) => { setIncludePrereleases(event.target.checked); void loadReleases(sourceMod.id, event.target.checked) }} />Include prereleases</label></div><GithubRelease key={update.release.url} release={update.release} busy={busy} onDownload={(asset) => void downloadUpdate(asset)} /></>}</div></Modal>}
    {versionMod && <Modal open title={`Versions: ${versionMod.name}`} description="Choose a staged version to review or remove. Versions are immutable." onClose={() => { if (!busy) setVersionMod(null) }}><div className="space-y-3"><div className="flex gap-2"><select aria-label="Staged version" value={selectedVersion} onChange={(event) => void selectVersion(event.target.value)} className="h-8 rounded-lg border border-input bg-card px-2 text-xs">{versions.map((version) => <option key={version.version} value={version.version}>{version.version} · {statusLabel(version.status)}</option>)}</select><Button variant="outline" disabled={busy || !selectedVersion} onClick={() => void review(versionMod, selectedVersion)}>Review selected version</Button><Button variant="outline" disabled={busy || !selectedVersion} onClick={() => void openFileReview(versionMod, selectedVersion)}>Review / reset staging</Button><Button variant="destructive" disabled={busy || versions.length <= 1 || versions.find((version) => version.version === selectedVersion)?.status === "enabled"} title={versions.length <= 1 ? "Keep at least one version; use Remove Mod to remove the entire mod." : "Disable or switch away from this version before removing it."} onClick={() => void deleteVersion()}>Remove Version</Button></div></div></Modal>}
    {fileReview && <FileReviewDialog
      mod={fileReview.mod}
      version={fileReview.version}
      loading={fileReviewLoading}
      busy={busy}
      error={fileReviewError}
      deploymentIssues={verification[fileReview.mod.id] ?? []}
      stagingIssues={stagingIssues}
      onReset={() => void resetFiles()}
      onReviewDeployment={() => { setFileReview(null); void review(fileReview.mod, fileReview.version) }}
      onClose={() => setFileReview(null)}
    />}
    {plan && <DeploymentReviewDialog
      plan={plan}
      name={mods.find((mod) => mod.id === plan.modId)?.name ?? plan.modId}
      enabling={enabling}
      busy={busy}
      error={error}
      choices={choices}
      onChoose={(destination, resolution) => setChoices((current) => ({ ...current, [destination]: resolution }))}
      onDeployAll={() => { setPlan(null); void openDeployAll() }}
      onApply={() => void apply()}
      onClose={() => setPlan(null)}
    />}
    {error?.includes("was edited") && <label className="flex items-center gap-2 text-xs text-muted-foreground"><Checkbox checked={keepEdits} onChange={(event) => setKeepEdits(event.target.checked)} />Keep edited files and disable; originals remain in backups.</label>}
  </div></Tooltip.Provider>
}
