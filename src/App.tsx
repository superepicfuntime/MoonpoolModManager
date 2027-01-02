import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react"

import { AppSidebar } from "@/components/layout/app-sidebar"
import { AppTopbar } from "@/components/layout/app-topbar"
import { AddModView } from "@/views/add-mod-view"
import { DashboardView } from "@/views/dashboard-view"
import { LibraryView, type DeployTarget } from "@/views/library-view"
import { getGameLaunch, getProfiles, getSettings, getSetupAttention, launchGame, saveGameLaunch, saveSettings, switchProfile, type DeploymentProfile, type GameLaunch, type GameLaunchSettings, type Settings } from "@/lib/settings"
import type { PendingImport, ViewId } from "@/types"
import { classifyImportPath, folderHasChanges, getFolderUpdates, listMods, type CatalogMod, type FolderUpdate } from "@/lib/imports"
import { checkModUpdates, getCachedUpdates, getUpdateChecks, unsupportedUpdate, type UpdateCheck, type UpdateResult } from "@/lib/github"
import { checkVise } from "@/lib/vise"
import { OverlayScrollbars } from "@/components/overlay-scrollbars"
import { coalesce } from "@/lib/coalesce"
import { errorMessage } from "@/lib/errors"
import { AppUpdateCard, useAppUpdate } from "@/components/app-update"
import { ErrorNotice } from "@/components/error-notice"
import { ConfirmationDialog } from "@/components/confirmation-dialog"
import { Notice } from "@/components/notice"
import { useImportDrop } from "@/lib/use-import-drop"
import { FeedbackHost } from "@/components/feedback"
import { getErrors, type ErrorHistoryItem } from "@/lib/history"
import { cleanupOldVersions, cleanupSignificant, getCleanupUsage } from "@/lib/history"
import { latestError, readErrorCursor, unreadErrors } from "@/lib/error-attention"
import { confirmAction as ask } from "@/lib/confirmation"
import { getOwnershipConflicts, isDeploymentActive, subscribeDeploymentActivity } from "@/lib/deployment"
import { getDependencyIssues } from "@/lib/dependencies"
import { isCriticalOperationActive, subscribeCriticalOperations } from "@/lib/critical-operations"

const ActivityView = lazy(() => import("@/views/activity-view").then((module) => ({ default: module.ActivityView })))
const SetupWizard = lazy(() => import("@/components/setup-wizard").then((module) => ({ default: module.SetupWizard })))
const SettingsView = lazy(() => import("@/views/settings-view").then((module) => ({ default: module.SettingsView })))
const DiscoverView = lazy(() => import("@/views/discover-view").then((module) => ({ default: module.DiscoverView })))

function App() {
  const appUpdate = useAppUpdate()
  const [activeView, setActiveView] = useState<ViewId>("dashboard")
  const [navigationHistory, setNavigationHistory] = useState<{ back: ViewId[]; forward: ViewId[] }>({ back: [], forward: [] })
  const [visited, setVisited] = useState<Set<ViewId>>(() => new Set(["dashboard"]))
  const [catalogRevision, setCatalogRevision] = useState(0)
  const [libraryRevision, setLibraryRevision] = useState(0)
  const [librarySearchRequest, setLibrarySearchRequest] = useState(0)
  const [libraryNotice, setLibraryNotice] = useState<string | null>(null)
  const [settings, setSettings] = useState<Settings>({ stagingPath: null, gamePath: null })
  const [loading, setLoading] = useState(true)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [folderError, setFolderError] = useState<string | null>(null)
  const [pendingImport, setPendingImport] = useState<PendingImport | null>(null)
  const [settingsSection, setSettingsSection] = useState<{ id: string; request: number } | null>(null)
  const [discoveryUrl, setDiscoveryUrl] = useState<string | null>(null)
  const [wizard, setWizard] = useState(false)
  const [updates, setUpdates] = useState<Record<string, UpdateResult>>({})
  const [updateChecks, setUpdateChecks] = useState<Record<string, UpdateCheck>>({})
  const [folderChanges, setFolderChanges] = useState<Record<string, FolderUpdate>>({})
  const [catalogVersions, setCatalogVersions] = useState<Record<string, string>>({})
  const folderUpdateCount = Object.entries(folderChanges).filter(([id, change]) => folderHasChanges(change, catalogVersions[id]) && (!updates[id] || !["newer","manual"].includes(updates[id].comparison))).length
  const [checkingUpdates, setCheckingUpdates] = useState(false)
  const [updateError, setUpdateError] = useState<string | null>(null)
  const [pendingDeployments, setPendingDeployments] = useState(0)
  const [loaderId, setLoaderId] = useState("vise")
  const [setupAttention, setSetupAttention] = useState(false)
  const [gameLaunch, setGameLaunch] = useState<GameLaunch | null>(null)
  const [launching, setLaunching] = useState(false)
  const launchRequest = useRef(false)
  const launchTimer = useRef<number | null>(null)
  const [deploying, setDeploying] = useState(false)
  const [critical, setCritical] = useState(false)
  const [profiles, setProfiles] = useState<DeploymentProfile[]>([])
  const [switching, setSwitching] = useState(false)
  const [deployTarget, setDeployTarget] = useState<DeployTarget | null>(null)
  const [newErrors, setNewErrors] = useState(0)
  const errors = useRef<ErrorHistoryItem[]>([])
  const errorCursor = useRef(readErrorCursor(localStorage.getItem("modmanager.activity-errors-seen")))
  const activeViewRef = useRef(activeView)
  activeViewRef.current = activeView
  const startupChecked = useRef(false)
  const checkedMods = useRef(new Map<string, string>())
  const dropRequest = useRef(0)
  const consumePending = useCallback(() => setPendingImport(null), [])
  const markErrorsSeen = useCallback((items: ErrorHistoryItem[]) => {
    const latest = latestError(items)
    if (latest) { errorCursor.current = latest; localStorage.setItem("modmanager.activity-errors-seen", JSON.stringify(latest)) }
    setNewErrors(0)
  }, [])
  const navigate = useCallback((view: ViewId) => {
    activeViewRef.current = view
    if (view !== activeView) window.dispatchEvent(new Event("moonpool:navigate"))
    if (view !== activeView) setNavigationHistory((history) => ({ back: [...history.back, activeView], forward: [] }))
    if (view === "activity") markErrorsSeen(errors.current)
    setActiveView(view)
    setVisited((current) => current.has(view) ? current : new Set([...current, view]))
  }, [activeView, markErrorsSeen])

  const openSettings = useCallback((id: string) => {
    setSettingsSection((current) => ({ id, request: (current?.request ?? 0) + 1 }))
    navigate("settings")
  }, [navigate])

  const goBack = useCallback(() => {
    if (!navigationHistory.back.length) return
    const previous = navigationHistory.back[navigationHistory.back.length - 1]
    setNavigationHistory({ back: navigationHistory.back.slice(0, -1), forward: [activeView, ...navigationHistory.forward] })
    activeViewRef.current = previous
    window.dispatchEvent(new Event("moonpool:navigate"))
    if (previous === "activity") markErrorsSeen(errors.current)
    setActiveView(previous)
  }, [activeView, navigationHistory, markErrorsSeen])

  const goForward = useCallback(() => {
    if (!navigationHistory.forward.length) return
    const next = navigationHistory.forward[0]
    setNavigationHistory({ back: [...navigationHistory.back, activeView], forward: navigationHistory.forward.slice(1) })
    activeViewRef.current = next
    window.dispatchEvent(new Event("moonpool:navigate"))
    if (next === "activity") markErrorsSeen(errors.current)
    setActiveView(next)
  }, [activeView, navigationHistory, markErrorsSeen])

  useEffect(() => {
    const shortcut = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || (event.target instanceof HTMLElement && (event.target.isContentEditable || ["INPUT","TEXTAREA","SELECT"].includes(event.target.tagName)))) return
      if (event.key === "BrowserBack") { event.preventDefault(); goBack() }
      if (event.key === "BrowserForward") { event.preventDefault(); goForward() }
    }
    const mouse = (event: MouseEvent) => {
      if (event.button === 3) { event.preventDefault(); goBack() }
      if (event.button === 4) { event.preventDefault(); goForward() }
    }
    window.addEventListener("keydown", shortcut)
    window.addEventListener("auxclick", mouse)
    return () => { window.removeEventListener("keydown", shortcut); window.removeEventListener("auxclick", mouse) }
  }, [goBack, goForward])

  useEffect(() => {
    let active = true
    const refresh = () => { getErrors().then((items) => {
      if (!active) return
      errors.current = items
      if (activeViewRef.current === "activity") markErrorsSeen(items)
      else setNewErrors(unreadErrors(items, errorCursor.current))
    }).catch((error: unknown) => { if (active) console.error("Could not refresh Activity errors", error) }) }
    refresh()
    window.addEventListener("moonpool:errors", refresh)
    window.addEventListener("focus", refresh)
    return () => { active = false; window.removeEventListener("moonpool:errors", refresh); window.removeEventListener("focus", refresh) }
  }, [markErrorsSeen])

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
    Promise.all([getCachedUpdates(), listMods()]).then(([cached, mods]) => { setUpdates((current) => ({ ...cached, ...current })); setCatalogVersions(Object.fromEntries(mods.map((mod) => [mod.id, mod.version]))); setLoaderId(mods.find((mod) => mod.loader || mod.id === "vise")?.id ?? "vise"); setPendingDeployments(mods.filter((mod) => mod.status === "staged").length) }).catch((error: unknown) => setUpdateError(errorMessage(error)))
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
    const focus = () => { void refreshFolders(false) }
    window.addEventListener("focus", focus)
    return () => window.removeEventListener("focus", focus)
  }, [refreshFolders])

  useEffect(() => {
    let active = true
    const refresh = () => getGameLaunch().then((value) => { if (active) setGameLaunch(value) }).catch((error: unknown) => { if (active) setError(errorMessage(error)) })
    void refresh()
    const timer = window.setInterval(() => void refresh(), 3000)
    window.addEventListener("focus", refresh)
    return () => { active = false; window.clearInterval(timer); window.removeEventListener("focus", refresh) }
  }, [settings.gamePath])

  useEffect(() => subscribeDeploymentActivity(setDeploying), [])
  useEffect(() => subscribeCriticalOperations(setCritical), [])
  useEffect(() => () => { if (launchTimer.current !== null) window.clearTimeout(launchTimer.current) }, [])

  useEffect(() => {
    let active = true
    const refresh = () => {
      if (localStorage.getItem("modmanager.cleanup-automatic") !== "true") return
      getCleanupUsage().then(async (usage) => {
        if (!active || !cleanupSignificant(usage)) return
        const failures = await cleanupOldVersions(true)
        if (active && failures.length) setError(failures.join("; "))
        if (active && failures.length < usage.versions.length) setCatalogRevision((current) => current + 1)
      }).catch((failure: unknown) => { if (active) setError(errorMessage(failure)) })
    }
    refresh()
    window.addEventListener("moonpool:cleanup-settings", refresh)
    return () => { active = false; window.removeEventListener("moonpool:cleanup-settings", refresh) }
  }, [catalogRevision])

  const refreshProfiles = useCallback(async () => {
    try {
      const [items, settings, launch] = await Promise.all([getProfiles(), getSettings(), getGameLaunch()])
      setProfiles(items); setSettings(settings); setGameLaunch(launch)
    } catch (error) { setError(errorMessage(error)) }
  }, [])
  useEffect(() => { void refreshProfiles() }, [refreshProfiles])

  async function changeProfile(id: number) {
    const profile = profiles.find((item) => item.id === id)
    if (!profile || profile.active || switching || deploying) return
    try {
      if (!await ask(`Switch to ${profile.name}? Profiles sharing the same runner or game folder will disable the current profile's mods before deploying this profile's saved selections.`, { title: "Switch deployment profile?", kind: "warning", okLabel: "Switch profile", cancelLabel: "Cancel" })) return
      setSwitching(true)
      const missing = await switchProfile(id, true)
      setSettings(await getSettings())
      setGameLaunch(await getGameLaunch())
      await refreshProfiles()
      await refreshCatalogUpdates()
      if (missing.length) setError(`Profile switched; missing staged versions: ${missing.join(", ")}. Re-import them manually.`)
      else setError(null)
    } catch (error) { setError(errorMessage(error)); await refreshProfiles() }
    finally { setSwitching(false) }
  }

  const refreshUpdates = useCallback(async () => {
    setCheckingUpdates(true)
    setUpdateError(null)
    try {
      const mods = await listMods()
      setCatalogVersions(Object.fromEntries(mods.map((mod) => [mod.id, mod.version])))
      void refreshFolders()
      const loader = mods.find((mod) => mod.loader || mod.id === "vise")
      setLoaderId(loader?.id ?? "vise")
      setPendingDeployments(mods.filter((mod) => mod.status === "staged").length)
      void refreshProfiles()
      const linked = mods.filter((mod) => mod.repository || mod.sourceUrl || mod.loader || mod.id === "vise")
      const result: Record<string, UpdateResult> = {}
      await Promise.allSettled(linked.map(async (mod) => {
        checkedMods.current.set(mod.id, `${mod.repository ?? mod.sourceUrl ?? "vise"}@${mod.version}`)
        try { result[mod.id] = await checkModUpdates(mod.id) } catch (error) { const message = errorMessage(error); if (!unsupportedUpdate(message)) setUpdateError((current) => current ?? message) }
      }))
      if (loader && !linked.some((mod) => mod.id === loader.id)) {
        try {
          const release = await checkVise()
          const cached = await getCachedUpdates()
          if (cached[loader.id]) result[loader.id] = cached[loader.id]
          else if (!release) result[loader.id] = { repository: "letilav0/VISE", release: null, comparison: "none" }
        } catch (error) { setUpdateError(errorMessage(error)) }
      }
      setUpdates((current) => ({ ...current, ...result }))
    } catch (error) { setUpdateError(errorMessage(error)) } finally { setCheckingUpdates(false); void refreshUpdateChecks() }
  }, [refreshFolders, refreshUpdateChecks])

  useEffect(() => {
    if (loading || startupChecked.current) return
    startupChecked.current = true
    void refreshUpdates()
  }, [loading, refreshUpdates])

  async function refreshCatalogUpdates(source: "library" | "external" = "external", knownMods?: CatalogMod[]) {
    setCatalogRevision((current) => current + 1)
    if (source === "external") setLibraryRevision((current) => current + 1)
    try {
      const [cached, mods] = await Promise.all([getCachedUpdates(), knownMods ? Promise.resolve(knownMods) : listMods()])
      setCatalogVersions(Object.fromEntries(mods.map((mod) => [mod.id, mod.version])))
      setUpdates(cached)
      void refreshUpdateChecks()
      void refreshFolders()
      setLoaderId(mods.find((mod) => mod.loader || mod.id === "vise")?.id ?? "vise")
      setPendingDeployments(mods.filter((mod) => mod.status === "staged").length)
      // Newly linked or switched mods have no result for their current state.
      for (const mod of mods.filter((mod) => mod.repository || mod.sourceUrl)) {
        const state = `${mod.repository ?? mod.sourceUrl}@${mod.version}`
        if (!startupChecked.current || checkedMods.current.get(mod.id) === state) continue
        checkedMods.current.set(mod.id, state)
        const update = await checkModUpdates(mod.id)
        setUpdates((current) => ({ ...current, [mod.id]: update }))
      }
    } catch (error) { setUpdateError(errorMessage(error)) }
  }

  async function persistSettings(next: Settings): Promise<boolean> {
    setSaving(true)
    try {
      setSettings(await saveSettings(next))
      setError(null)
      setFolderError(null)
      setSetupAttention(false)
      void refreshCatalogUpdates()
      return true
    } catch (error) {
      const message = errorMessage(error)
      setError(message)
      setFolderError(message)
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
    if (launchRequest.current || gameLaunch?.launching) return
    if (isDeploymentActive() || deploying || gameLaunch?.deploying) { setError("Mods are currently being deployed. Wait for deployment to finish before launching the game."); return }
    if (isCriticalOperationActive() || critical || gameLaunch?.critical) { setError("A mod operation is in progress. Wait for it to finish before launching the game."); return }
    launchRequest.current = true
    setLaunching(true)
    let launched = false
    try {
      const mods = await listMods()
      const staged = mods.filter((mod) => mod.status === "staged")
      if (staged.length && !await ask(`${staged.length} mod${staged.length === 1 ? " is" : "s are"} staged but not deployed: ${staged.map((mod) => mod.name).join(", ")}. Launch anyway?`, { title: "Launch with undeployed mods?", kind: "warning", okLabel: "Launch anyway", cancelLabel: "Cancel" })) return
      const enabled = new Set(mods.filter((mod) => mod.status === "enabled").map((mod) => mod.id))
      const [dependencies, conflicts] = await Promise.all([getDependencyIssues(), getOwnershipConflicts()])
      const warnings = Object.entries(dependencies).filter(([id, issues]) => enabled.has(id) && issues.length).map(([id, issues]) => `${mods.find((mod) => mod.id === id)?.name ?? id}: ${issues.length} dependency issue(s)`)
      const unresolved = conflicts.filter((conflict) => !conflict.resolved && (conflict.owner && enabled.has(conflict.owner.modId) || conflict.claimants.some((claim) => enabled.has(claim.modId) && !conflict.resolvedClaimants?.includes(claim.modId))))
      if (unresolved.length) warnings.push(`${unresolved.length} unresolved ownership conflict(s)`)
      if (warnings.length && !await ask(`Deployed mods have issues: ${warnings.join("; ")}. Launch anyway?`, { title: "Launch with mod issues?", kind: "warning", okLabel: "Launch anyway", cancelLabel: "Cancel" })) return
      if (isDeploymentActive()) { setError("Mods are currently being deployed. Wait for deployment to finish before launching the game."); return }
      if (isCriticalOperationActive()) { setError("A mod operation is in progress. Wait for it to finish before launching the game."); return }
      await launchGame()
      launched = true
      launchTimer.current = window.setTimeout(() => {
        launchTimer.current = null
        launchRequest.current = false
        setLaunching(false)
        void getGameLaunch().then(setGameLaunch).catch((error: unknown) => setError(errorMessage(error)))
      }, 10_000)
      setError(null)
      try { setGameLaunch(await getGameLaunch()) } catch (error) { setError(errorMessage(error)) }
    } catch (error) { setError(errorMessage(error)) } finally {
      if (!launched) { launchRequest.current = false; setLaunching(false) }
    }
  }

  return (
    <FeedbackHost slot><div className="dark min-h-screen bg-background text-foreground" {...importDrop.handlers}>
      <div className="grid min-h-screen grid-cols-[248px_minmax(0,1fr)]">
        <AppSidebar activeView={activeView} onNavigate={navigate} settings={settings} updateCount={Object.values(updates).filter((update) => update.comparison === "newer" || update.comparison === "manual").length + folderUpdateCount} checkingUpdates={checkingUpdates} pendingDeployments={pendingDeployments} newErrors={newErrors} gameAvailable={Boolean(gameLaunch?.available)} gameRunning={Boolean(gameLaunch?.running) && !launching && !gameLaunch?.launching} launching={launching || Boolean(gameLaunch?.launching)} deploying={deploying || Boolean(gameLaunch?.deploying)} critical={critical || Boolean(gameLaunch?.critical)} profiles={profiles} switching={switching} onSwitchProfile={(id) => void changeProfile(id)} onLaunch={() => void startGame()} />
        <div className="min-w-0 bg-[radial-gradient(circle_at_top_right,color-mix(in_oklch,var(--theme-accent)_4%,transparent),transparent_28rem)]">
          <AppTopbar activeView={activeView} onNavigate={navigate} canGoBack={navigationHistory.back.length > 0} canGoForward={navigationHistory.forward.length > 0} onBack={goBack} onForward={goForward} onSearch={() => { navigate("library"); setLibrarySearchRequest((current) => current + 1) }} />
          <main className="mx-auto max-w-[1500px] px-8 pb-10 pt-7">
            {libraryNotice && activeView === "library" && <Notice message={libraryNotice} summary={libraryNotice.split(". ")[0] + (libraryNotice.includes(". ") ? "." : "")} onDismiss={() => setLibraryNotice(null)} />}
            {activeView !== "settings" && <div className="mb-6 empty:hidden"><AppUpdateCard state={appUpdate} /></div>}
            {error && !wizard && !(activeView === "settings" && folderError) && (
              <ErrorNotice source={activeView === "settings" ? "Settings" : "Application"} message={error} onDismiss={() => { setError(null); setFolderError(null) }} className="mb-6" />
            )}
            {visited.has("dashboard") && (
              <div hidden={activeView !== "dashboard"}><DashboardView onNavigate={navigate} onSettingsSection={openSettings} settings={settings} setupAttention={setupAttention} viseUpdate={["newer","manual"].includes(updates[loaderId]?.comparison ?? "")} viseVersion={updates[loaderId]?.release?.tag ?? null} updateCount={Object.values(updates).filter((update) => update.comparison === "newer" || update.comparison === "manual").length + folderUpdateCount} checkingUpdates={checkingUpdates} updateError={updateError} updateChecks={updateChecks} onCheckUpdates={() => { void refreshUpdates(); void appUpdate.check() }} onUpdateChecks={() => void refreshUpdateChecks()} onCatalogChange={() => void refreshCatalogUpdates()} loading={loading} revision={catalogRevision} /></div>
            )}
            {visited.has("library") && <div hidden={activeView !== "library"}><LibraryView onOpenImport={(pending) => { setPendingImport(pending); navigate("add-mod") }} updates={updates} updateChecks={updateChecks} folderChanges={folderChanges} onFolderChanges={setFolderChanges} onUpdatesChecked={(results) => { setUpdates((current) => ({ ...current, ...results })); void refreshUpdateChecks() }} onUpdateChecks={() => void refreshUpdateChecks()} onCheckAppUpdates={() => void appUpdate.check()} onCatalogChange={(mods) => void refreshCatalogUpdates("library", mods)} revision={libraryRevision} searchRequest={librarySearchRequest} deployTarget={deployTarget} /></div>}
            {activeView === "add-mod" && <AddModView key={discoveryUrl ?? "add"} initialRepository={discoveryUrl} stagingConfigured={Boolean(settings.stagingPath)} onSettings={() => openSettings("settings-folders")} onStaged={(message) => { navigate("library"); if (message) setLibraryNotice(message) }} onDeploy={(modId, version) => { navigate("library"); setDeployTarget((current) => ({ modId, version, request: (current?.request ?? 0) + 1 })) }} onCatalogChange={() => void refreshCatalogUpdates("external")} pendingImport={pendingImport} onPendingConsumed={consumePending} />}
            {visited.has("discover") && <div hidden={activeView !== "discover"}><Suspense fallback={<p role="status" className="text-sm text-muted-foreground">Loading discovery...</p>}><DiscoverView onImport={(url) => { setDiscoveryUrl(url); navigate("add-mod") }} /></Suspense></div>}
            {visited.has("activity") && <div hidden={activeView !== "activity"}><Suspense fallback={<p role="status" className="text-sm text-muted-foreground">Loading activity...</p>}><ActivityView revision={catalogRevision} /></Suspense></div>}
            {visited.has("settings") && (
              <div hidden={activeView !== "settings"}><Suspense fallback={<p role="status" className="text-sm text-muted-foreground">Loading settings...</p>}><SettingsView settings={settings} onSave={persistSettings} folderError={wizard ? null : folderError} onDismissFolderError={() => { setFolderError(null); setError(null) }} saving={saving} loading={loading} onOpenWizard={() => setWizard(true)} gameLaunch={gameLaunch} onSaveGameLaunch={persistGameLaunch} onCatalogChange={() => void refreshCatalogUpdates()} onLibrary={(message) => { navigate("library"); if (message) setLibraryNotice(message) }} onUpdateChecks={() => void refreshUpdateChecks()} revision={catalogRevision} appUpdate={appUpdate} profiles={profiles} onProfilesChange={() => void refreshProfiles()} onSwitchProfile={(id) => void changeProfile(id)} switching={switching} section={settingsSection} /></Suspense></div>
            )}
          </main>
        </div>
        {wizard && <Suspense fallback={<p role="status" className="sr-only">Loading setup wizard...</p>}><SetupWizard open settings={settings} folderError={folderError} onDismissFolderError={() => { setFolderError(null); setError(null) }} onClose={() => setWizard(false)} onSave={persistSettings} /></Suspense>}
      </div>
      <OverlayScrollbars />
      <ConfirmationDialog />
      {importDrop.dragging && <div className="pointer-events-none fixed inset-4 z-50 grid place-items-center rounded-2xl border-2 border-dashed border-theme-accent bg-background/90"><p className="rounded-xl bg-card px-6 py-4 text-sm font-medium text-theme-accent-soft">Drop one mod archive, folder, .asi, or .dll to review it</p></div>}
    </div></FeedbackHost>
  )
}

export default App
