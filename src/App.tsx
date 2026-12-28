import { useCallback, useEffect, useMemo, useRef, useState } from "react"

import { AppSidebar } from "@/components/layout/app-sidebar"
import { AppTopbar } from "@/components/layout/app-topbar"
import { ActivityView } from "@/views/activity-view"
import { AddModView } from "@/views/add-mod-view"
import { DashboardView } from "@/views/dashboard-view"
import { LibraryView, type DeployTarget } from "@/views/library-view"
import { SettingsView } from "@/views/settings-view"
import { getGameLaunch, getSettings, getSetupAttention, launchGame, saveGameLaunch, saveSettings, type GameLaunch, type GameLaunchSettings, type Settings } from "@/lib/settings"
import type { PendingImport, ViewId } from "@/types"
import { classifyImportPath, folderHasChanges, getFolderUpdates, listMods, type FolderUpdate } from "@/lib/imports"
import { checkModUpdates, getCachedUpdates, getUpdateChecks, type UpdateCheck, type UpdateResult } from "@/lib/github"
import { SetupWizard } from "@/components/setup-wizard"
import { checkVise } from "@/lib/vise"
import { OverlayScrollbars } from "@/components/overlay-scrollbars"
import { coalesce } from "@/lib/coalesce"
import { errorMessage } from "@/lib/errors"
import { AppUpdateCard, useAppUpdate } from "@/components/app-update"
import { ErrorNotice } from "@/components/error-notice"
import { useImportDrop } from "@/lib/use-import-drop"

function App() {
  const appUpdate = useAppUpdate()
  const [activeView, setActiveView] = useState<ViewId>("dashboard")
  const [visited, setVisited] = useState<Set<ViewId>>(() => new Set(["dashboard"]))
  const [catalogRevision, setCatalogRevision] = useState(0)
  const [libraryRevision, setLibraryRevision] = useState(0)
  const [librarySearchRequest, setLibrarySearchRequest] = useState(0)
  const [settings, setSettings] = useState<Settings>({ stagingPath: null, gamePath: null })
  const [loading, setLoading] = useState(true)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [pendingImport, setPendingImport] = useState<PendingImport | null>(null)
  const [wizard, setWizard] = useState(false)
  const [updates, setUpdates] = useState<Record<string, UpdateResult>>({})
  const [updateChecks, setUpdateChecks] = useState<Record<string, UpdateCheck>>({})
  const [folderChanges, setFolderChanges] = useState<Record<string, FolderUpdate>>({})
  const folderUpdateCount = Object.entries(folderChanges).filter(([id, change]) => folderHasChanges(change) && (!updates[id] || !["newer","manual"].includes(updates[id].comparison))).length
  const [checkingUpdates, setCheckingUpdates] = useState(false)
  const [updateError, setUpdateError] = useState<string | null>(null)
  const [pendingDeployments, setPendingDeployments] = useState(0)
  const [loaderId, setLoaderId] = useState("vise")
  const [setupAttention, setSetupAttention] = useState(false)
  const [gameLaunch, setGameLaunch] = useState<GameLaunch | null>(null)
  const [launching, setLaunching] = useState(false)
  const [deployTarget, setDeployTarget] = useState<DeployTarget | null>(null)
  const startupChecked = useRef(false)
  const checkedMods = useRef(new Map<string, string>())
  const dropRequest = useRef(0)
  const consumePending = useCallback(() => setPendingImport(null), [])
  const navigate = useCallback((view: ViewId) => {
    setActiveView(view)
    setVisited((current) => current.has(view) ? current : new Set([...current, view]))
  }, [])

  const handleDrop = useCallback(async (paths: string[]) => {
    if (paths.length !== 1) { setError(paths.length ? "Drop one mod at a time." : "Your browser did not provide a filesystem path. Use Choose archive, Choose folder, or Choose file instead."); return }
    setError(null)
    try {
      const source = await classifyImportPath(paths[0])
      setPendingImport({ path: paths[0], source, repository: "", version: "", request: ++dropRequest.current })
      navigate("add-mod")
    } catch (error) { setError(errorMessage(error)) }
  }, [navigate])
  const importDrop = useImportDrop(activeView === "library" || activeView === "add-mod", (paths) => void handleDrop(paths))

  useEffect(() => {
    let active = true
    Promise.all([getSettings(), getSetupAttention()])
      .then(([saved, attention]) => {
        if (active) {
          setSettings(saved)
          setSetupAttention(attention)
          if ((!saved.stagingPath || !saved.gamePath) && !localStorage.getItem("modmanager.setup-complete") || new URLSearchParams(window.location.search).has("setup")) setWizard(true)
        }
      })
      .catch((error: unknown) => {
        if (active) setError(errorMessage(error))
      })
      .finally(() => {
        if (active) setLoading(false)
      })
    return () => { active = false }
  }, [])

  useEffect(() => {
    Promise.all([getCachedUpdates(), listMods()]).then(([cached, mods]) => { setUpdates((current) => ({ ...cached, ...current })); setLoaderId(mods.find((mod) => mod.loader || mod.id === "vise")?.id ?? "vise"); setPendingDeployments(mods.filter((mod) => mod.status === "staged").length) }).catch((error: unknown) => setUpdateError(errorMessage(error)))
  }, [])

  const refreshFolders = useMemo(() => coalesce(async () => {
    try { setFolderChanges(await getFolderUpdates()) } catch (error) { setUpdateError(errorMessage(error)) }
  }), [])

  const refreshUpdateChecks = useCallback(async () => {
    try { setUpdateChecks(await getUpdateChecks()) } catch (error) { setUpdateError(errorMessage(error)) }
  }, [])

  useEffect(() => { void refreshUpdateChecks() }, [refreshUpdateChecks])

  useEffect(() => {
    void refreshFolders()
    const focus = () => { void refreshFolders() }
    window.addEventListener("focus", focus)
    return () => window.removeEventListener("focus", focus)
  }, [refreshFolders])

  useEffect(() => {
    let active = true
    const refresh = () => getGameLaunch().then((value) => { if (active) setGameLaunch(value) }).catch((error: unknown) => { if (active) setError(errorMessage(error)) })
    void refresh()
    const timer = window.setInterval(() => void refresh(), 3000)
    return () => { active = false; window.clearInterval(timer) }
  }, [settings.gamePath])

  const refreshUpdates = useCallback(async () => {
    setCheckingUpdates(true)
    setUpdateError(null)
    try {
      const mods = await listMods()
      void refreshFolders()
      const loader = mods.find((mod) => mod.loader || mod.id === "vise")
      setLoaderId(loader?.id ?? "vise")
      setPendingDeployments(mods.filter((mod) => mod.status === "staged").length)
      const linked = mods.filter((mod) => mod.repository && mod.status !== "disabled")
      const result: Record<string, UpdateResult> = {}
      for (const mod of linked) {
        checkedMods.current.set(mod.id, `${mod.repository}@${mod.version}`)
        try { result[mod.id] = await checkModUpdates(mod.id) } catch (error) { setUpdateError(errorMessage(error)) }
      }
      if (loader && !linked.some((mod) => mod.id === loader.id)) {
        try {
          const release = await checkVise()
          const cached = await getCachedUpdates()
          if (cached[loader.id]) result[loader.id] = cached[loader.id]
          else if (!release) result[loader.id] = { repository: "letilav0/VISE", release: null, comparison: "none" }
        } catch (error) { setUpdateError(errorMessage(error)) }
      }
      setUpdates((current) => { const next = { ...current }; for (const mod of mods.filter((mod) => mod.status === "disabled")) delete next[mod.id]; return { ...next, ...result } })
    } catch (error) { setUpdateError(errorMessage(error)) } finally { setCheckingUpdates(false); void refreshUpdateChecks() }
  }, [refreshFolders, refreshUpdateChecks])

  useEffect(() => {
    if (loading || startupChecked.current) return
    startupChecked.current = true
    void refreshUpdates()
  }, [loading, refreshUpdates])

  async function refreshCatalogUpdates(source: "library" | "external" = "external") {
    setCatalogRevision((current) => current + 1)
    if (source === "external") setLibraryRevision((current) => current + 1)
    try {
      const [cached, mods] = await Promise.all([getCachedUpdates(), listMods()])
      setUpdates(cached)
      void refreshUpdateChecks()
      void refreshFolders()
      setLoaderId(mods.find((mod) => mod.loader || mod.id === "vise")?.id ?? "vise")
      setPendingDeployments(mods.filter((mod) => mod.status === "staged").length)
      // Newly linked, enabled, or switched mods have no result for their current state.
      for (const mod of mods.filter((mod) => mod.repository && mod.status !== "disabled")) {
        const state = `${mod.repository}@${mod.version}`
        if (!startupChecked.current || checkedMods.current.get(mod.id) === state) continue
        checkedMods.current.set(mod.id, state)
        const update = await checkModUpdates(mod.id)
        setUpdates((current) => ({ ...current, [mod.id]: update }))
      }
    } catch (error) { setUpdateError(errorMessage(error)) }
  }

  async function persistSettings(next: Settings): Promise<boolean> {
    setSaving(true)
    setError(null)
    try {
      setSettings(await saveSettings(next))
      setSetupAttention(false)
      void refreshCatalogUpdates()
      return true
    } catch (error) {
      setError(errorMessage(error))
      return false
    } finally {
      setSaving(false)
    }
  }

  async function persistGameLaunch(settings: GameLaunchSettings) {
    const saved = await saveGameLaunch(settings)
    setGameLaunch(saved)
  }

  async function startGame() {
    setLaunching(true)
    setError(null)
    try { await launchGame(); setGameLaunch(await getGameLaunch()) } catch (error) { setError(errorMessage(error)) } finally { setLaunching(false) }
  }

  return (
    <div className="dark min-h-screen bg-background text-foreground" {...importDrop.handlers}>
      <div className="grid min-h-screen grid-cols-[248px_minmax(0,1fr)]">
        <AppSidebar activeView={activeView} onNavigate={navigate} settings={settings} updateCount={Object.values(updates).filter((update) => update.comparison === "newer" || update.comparison === "manual").length + folderUpdateCount} checkingUpdates={checkingUpdates} pendingDeployments={pendingDeployments} gameAvailable={Boolean(gameLaunch?.available)} gameRunning={Boolean(gameLaunch?.running)} launching={launching} onLaunch={() => void startGame()} />
        <div className="min-w-0 bg-[radial-gradient(circle_at_top_right,color-mix(in_oklch,var(--theme-accent)_4%,transparent),transparent_28rem)]">
          <AppTopbar activeView={activeView} onNavigate={navigate} onSearch={() => { navigate("library"); setLibrarySearchRequest((current) => current + 1) }} />
          <main className="mx-auto max-w-[1500px] px-8 pb-10 pt-7">
            {activeView !== "settings" && <div className="mb-6 empty:hidden"><AppUpdateCard state={appUpdate} /></div>}
            {error && (
              <ErrorNotice message={error} className="mb-6" />
            )}
            {visited.has("dashboard") && (
              <div hidden={activeView !== "dashboard"}><DashboardView onNavigate={navigate} settings={settings} setupAttention={setupAttention} viseUpdate={["newer","manual"].includes(updates[loaderId]?.comparison ?? "")} viseVersion={updates[loaderId]?.release?.tag ?? null} updateCount={Object.values(updates).filter((update) => update.comparison === "newer" || update.comparison === "manual").length + folderUpdateCount} checkingUpdates={checkingUpdates} updateError={updateError} updateChecks={updateChecks} onCheckUpdates={() => void refreshUpdates()} onUpdateChecks={() => void refreshUpdateChecks()} loading={loading} onOpenImport={(pending) => { setPendingImport(pending); navigate("add-mod") }} revision={catalogRevision} /></div>
            )}
            {visited.has("library") && <div hidden={activeView !== "library"}><LibraryView onOpenImport={(pending) => { setPendingImport(pending); navigate("add-mod") }} updates={updates} updateChecks={updateChecks} folderChanges={folderChanges} onFolderChanges={setFolderChanges} onUpdatesChecked={(results) => { setUpdates((current) => ({ ...current, ...results })); void refreshUpdateChecks() }} onUpdateChecks={() => void refreshUpdateChecks()} onCatalogChange={() => void refreshCatalogUpdates("library")} revision={libraryRevision} searchRequest={librarySearchRequest} deployTarget={deployTarget} /></div>}
            {activeView === "add-mod" && <AddModView stagingConfigured={Boolean(settings.stagingPath)} onSettings={() => navigate("settings")} onStaged={() => navigate("library")} onDeploy={(modId, version) => { navigate("library"); setDeployTarget((current) => ({ modId, version, request: (current?.request ?? 0) + 1 })) }} onCatalogChange={() => void refreshCatalogUpdates("external")} pendingImport={pendingImport} onPendingConsumed={consumePending} />}
            {visited.has("activity") && <div hidden={activeView !== "activity"}><ActivityView revision={catalogRevision} /></div>}
            {visited.has("settings") && (
              <div hidden={activeView !== "settings"}><SettingsView settings={settings} onSave={persistSettings} saving={saving} loading={loading} onOpenImport={(pending) => { setPendingImport(pending); navigate("add-mod") }} onOpenWizard={() => setWizard(true)} gameLaunch={gameLaunch} onSaveGameLaunch={persistGameLaunch} onCatalogChange={() => void refreshCatalogUpdates()} onUpdateChecks={() => void refreshUpdateChecks()} revision={catalogRevision} appUpdate={appUpdate} /></div>
            )}
          </main>
        </div>
        {wizard && <SetupWizard open settings={settings} onClose={() => setWizard(false)} onSave={persistSettings} />}
      </div>
      <OverlayScrollbars />
      {importDrop.dragging && <div className="pointer-events-none fixed inset-4 z-50 grid place-items-center rounded-2xl border-2 border-dashed border-theme-accent bg-background/90"><p className="rounded-xl bg-card px-6 py-4 text-sm font-medium text-theme-accent-soft">Drop one mod archive, folder, .asi, or .dll to review it</p></div>}
    </div>
  )
}

export default App
