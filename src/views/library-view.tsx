import { Boxes, Search, ShieldAlert } from "lucide-react"
import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react"
import { open } from "@tauri-apps/plugin-dialog"
import { confirmAction as ask } from "@/lib/confirmation"
import { openUrl } from "@tauri-apps/plugin-opener"
import { Tooltip } from "radix-ui"

import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { ClearButton } from "@/components/ui/clear-button"
import { ClearableSelect } from "@/components/ui/clearable-select"
import { classifyImportPath, discardImport, folderHasChanges, getFolderUpdates, getImportDecisions, getModEditData, inspectImport, inspectLoader, listMods, openModFolder, removeMod, stageImport, statusLabel, type CatalogMod, type FolderUpdate, type ModEditData } from "@/lib/imports"
import { applyDeployment, disableMod, getOwnershipConflicts, getStagingIssues, isModDeploying, planDeployment, resetStaging, subscribeModDeployments, verifyDeployments, type DeploymentPlan, type DeploymentResult, type OwnershipConflict, type Resolution, type StagingIssue } from "@/lib/deployment"
import { formatBytes, getRollbackCandidates, getVersions, removeVersion, rollbackMods, type RollbackCandidate, type VersionInfo } from "@/lib/history"
import { removableVersions, removeOldVersions } from "@/lib/version-cleanup"
import { checkModUpdates, downloadGithub, isWebSource, listModReleases, sourceLabel, unsupportedUpdate, type Release, type ReleaseAsset, type UpdateCheck, type UpdateResult } from "@/lib/github"
import { viseAsset } from "@/lib/vise"
import { stageVise } from "@/lib/vise-update"
import { GithubRelease } from "@/components/github-release"
import type { PendingImport } from "@/types"
import { dependencyIssueLabel, getDependencies, getDependencyIssues, setDependencies, type DependencySuggestion, type DependencyWarning } from "@/lib/dependencies"
import { Checkbox } from "@/components/ui/checkbox"
import { Modal } from "@/components/ui/modal"
import { DeployAllDialog, deployConflict, type PlannedDeployment } from "@/components/library/deploy-all-dialog"
import { DeploymentReviewDialog } from "@/components/library/deployment-review-dialog"
import { DisableAllDialog } from "@/components/library/disable-all-dialog"
import { FileReviewDialog } from "@/components/library/file-review-dialog"
import { UpdateAllDialog } from "@/components/library/update-all-dialog"
import { stageUpdate, stageUpdates, UpdateReviewError, type UpdateOperations, type UpdateProgress, type UpdateTarget } from "@/lib/bulk-update"
import { releaseAssetSource } from "@/lib/pending-import"
import { preferredReleaseAsset, rememberedReleaseAsset, rememberReleaseAsset, renameReleaseAssetPreference } from "@/lib/release-selection"
import { deployUpdatedMod, updateDeploymentMessage } from "@/lib/update-deployment"
import { LibraryTable } from "@/components/library/library-table"
import { coalesce } from "@/lib/coalesce"
import { HorizontalScrollHint } from "@/components/horizontal-scroll-hint"
import { librarySort, librarySorts, sortLibraryMods, type LibrarySort } from "@/lib/library-sort"
import { libraryFilters, matchesLibraryFilter, type LibraryFilter } from "@/lib/library-filters"
import { deploySelectedMods, enablePlanned, orderDeployments, runDisableAll } from "@/lib/library-actions"
import { errorMessage } from "@/lib/errors"
import { ErrorNotice } from "@/components/error-notice"
import { Notice } from "@/components/notice"

export type DeployTarget = { modId: string; version: string; request: number }
const DiagnosticsDialog = lazy(() => import("@/components/library/diagnostics-dialog").then((module) => ({ default: module.DiagnosticsDialog })))
const EditModDialog = lazy(() => import("@/components/library/edit-mod-dialog").then((module) => ({ default: module.EditModDialog })))
const ModSettingsDialog = lazy(() => import("@/components/library/mod-settings-dialog").then((module) => ({ default: module.ModSettingsDialog })))

const updateOperations: UpdateOperations = {
  download: downloadGithub, inspect: (path) => inspectImport(path, "archive"), inspectLoader, inspectFolder: (path) => inspectImport(path, "folder"), inspectSource: inspectImport,
  decisions: getImportDecisions, stage: stageImport, discard: discardImport, versions: async (id) => (await getVersions(id)).map((item) => item.version),
  previous: async (id, version) => { const data = await getModEditData(id); return { dependencies: data.dependencies[version] ?? [], exclusions: data.exclusions, destinations: data.destinations[version] ?? [] } },
}

export function LibraryView({ onOpenImport, updates, updateChecks, folderChanges, onFolderChanges, onUpdatesChecked, onUpdateChecks, onCheckAppUpdates, onCatalogChange, revision = 0, searchRequest = 0, deployTarget = null }: { onOpenImport: (pending: PendingImport) => void; updates: Record<string, UpdateResult>; updateChecks: Record<string, UpdateCheck>; folderChanges: Record<string, FolderUpdate>; onFolderChanges: (updates: Record<string, FolderUpdate>) => void; onUpdatesChecked: (updates: Record<string, UpdateResult>) => void; onUpdateChecks: () => void; onCheckAppUpdates: () => void; onCatalogChange: (mods?: CatalogMod[]) => void; revision?: number; searchRequest?: number; deployTarget?: DeployTarget | null }) {
  const [query, setQuery] = useState("")
  const [filter, setFilter] = useState<LibraryFilter>("all")
  const searchInput = useRef<HTMLInputElement>(null)
  const tableScroll = useRef<HTMLDivElement>(null)
  const [sort, setSort] = useState<LibrarySort>(() => librarySort(localStorage.getItem("modmanager.library-sort")))
  const [mods, setMods] = useState<CatalogMod[]>([])
  const [selection, setSelection] = useState<Record<string, boolean>>({})
  const selectionAnchor = useRef<string | null>(null)
  const [bulkScope, setBulkScope] = useState<string[] | null>(null)
  const [dependencyIssues, setDependencyIssues] = useState<Record<string, DependencyWarning[]>>({})
  const [ownershipConflicts, setOwnershipConflicts] = useState<OwnershipConflict[]>([])
  const [diagnosticsOpen, setDiagnosticsOpen] = useState(false)
  const [diagnosticsLoading, setDiagnosticsLoading] = useState(true)
  const [diagnosticsError, setDiagnosticsError] = useState<string | null>(null)
  const [verification, setVerification] = useState<Record<string, string[]>>({})
  const [verifying, setVerifying] = useState(false)
  const verificationRequest = useRef(0)
  const verificationMounted = useRef(true)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [bulkCheckError, setBulkCheckError] = useState<string | null>(null)
  const [plan, setPlan] = useState<DeploymentPlan | null>(null)
  const [fileReview, setFileReview] = useState<{ mod: CatalogMod; version: string } | null>(null)
  const [stagingIssues, setStagingIssues] = useState<StagingIssue[]>([])
  const [fileReviewLoading, setFileReviewLoading] = useState(false)
  const [fileReviewError, setFileReviewError] = useState<string | null>(null)
  const [choices, setChoices] = useState<Record<string, Resolution>>({})
  const [busy, setBusy] = useState(false)
  const [deployingMods, setDeployingMods] = useState<ReadonlySet<string>>(new Set())
  useEffect(() => subscribeModDeployments(setDeployingMods), [])
  const [notice, setNotice] = useState<string | null>(null)
  const [keepEdits, setKeepEdits] = useState(false)
  const [versionMod, setVersionMod] = useState<CatalogMod | null>(null)
  const [versions, setVersions] = useState<VersionInfo[]>([])
  const [selectedVersion, setSelectedVersion] = useState("")
  const [rollbackCandidate, setRollbackCandidate] = useState<RollbackCandidate | null>(null)
  const [versionNotice, setVersionNotice] = useState<string | null>(null)
  const [sourceMod, setSourceMod] = useState<CatalogMod | null>(null)
  const [editingMod, setEditingMod] = useState<CatalogMod | null>(null)
  const [settingsMod, setSettingsMod] = useState<CatalogMod | null>(null)
  const editCheckError = useRef<string | null>(null)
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
  const [updateTargets, setUpdateTargets] = useState<UpdateTarget[] | null>(null)
  const [updateSelected, setUpdateSelected] = useState<Record<string, boolean>>({})
  const [updateProgress, setUpdateProgress] = useState<Record<string, UpdateProgress>>({})
  const [updating, setUpdating] = useState(false)
  const [enableProgress, setEnableProgress] = useState<{ done: number; total: number } | null>(null)
  const handledDeploy = useRef(0)
  const availableUpdates = mods.filter((mod) => ["newer", "manual"].includes(updates[mod.id]?.comparison ?? "") && updates[mod.id]?.release || folderHasChanges(folderChanges[mod.id], mod.version))
  const selectedMods = mods.filter((mod) => selection[mod.id])
  const selectedOnly = selectedMods.length > 0
  const selectedUpdates = availableUpdates.filter((mod) => !selectedOnly || selection[mod.id])
  const scoped = (items: CatalogMod[]) => bulkScope ? items.filter((mod) => bulkScope.includes(mod.id)) : items
  const conflictMods = useMemo(() => Object.fromEntries(ownershipConflicts.filter((conflict) => !conflict.resolved).flatMap((conflict) => [...(conflict.owner ? [conflict.owner.modId] : []), ...conflict.claimants.filter((claim) => !conflict.resolvedClaimants?.includes(claim.modId)).map((claim) => claim.modId)].map((id) => [id, true]))), [ownershipConflicts])
  const diagnosticsCount = ownershipConflicts.filter((conflict) => !conflict.resolved).length + Object.values(dependencyIssues).reduce((count, issues) => count + issues.length, 0)
  useEffect(() => {
    const current = new Set(mods.map((mod) => mod.id))
    if (selectionAnchor.current && !current.has(selectionAnchor.current)) selectionAnchor.current = null
    setSelection((previous) => Object.keys(previous).some((id) => !current.has(id)) ? Object.fromEntries(Object.entries(previous).filter(([id]) => current.has(id))) : previous)
  }, [mods])
  const verifyFiles = useMemo(() => coalesce(async () => {
    const request = ++verificationRequest.current
    setVerifying(true)
    try {
      const result = await verifyDeployments()
      if (verificationMounted.current && request === verificationRequest.current) setVerification(result ?? {})
    } catch (error) {
      if (verificationMounted.current && request === verificationRequest.current) setError(errorMessage(error))
    } finally {
      if (verificationMounted.current && request === verificationRequest.current) setVerifying(false)
    }
  }), [])
  useEffect(() => {
    let active = true
    verificationMounted.current = true
    listMods().then((result) => { if (active) setMods(result) }).catch((error: unknown) => { if (active) setError(errorMessage(error)) }).finally(() => { if (active) setLoading(false) })
    getDependencyIssues().then((issues) => { if (active) setDependencyIssues(issues) }).catch((error: unknown) => { if (active) setError(errorMessage(error)) })
    getOwnershipConflicts().then((conflicts) => { if (active) setOwnershipConflicts(conflicts) }).catch((error: unknown) => { if (active) { const message = errorMessage(error); setError(message); setDiagnosticsError(message) } }).finally(() => { if (active) setDiagnosticsLoading(false) })
    void verifyFiles(false)
    const onFocus = () => { void verifyFiles(false) }
    window.addEventListener("focus", onFocus)
    return () => { active = false; verificationMounted.current = false; window.removeEventListener("focus", onFocus) }
  }, [])
  useEffect(() => {
    if (!revision) return
    editCache.current = {}
    listMods(true).then(setMods).catch((error: unknown) => setError(errorMessage(error)))
    getDependencyIssues().then(setDependencyIssues).catch((error: unknown) => setError(errorMessage(error)))
    setDiagnosticsLoading(true)
    getOwnershipConflicts().then((conflicts) => { setOwnershipConflicts(conflicts); setDiagnosticsError(null) }).catch((error: unknown) => { const message = errorMessage(error); setError(message); setDiagnosticsError(message) }).finally(() => setDiagnosticsLoading(false))
    void verifyFiles()
  }, [revision])
  useEffect(() => { if (searchRequest) searchInput.current?.focus() }, [searchRequest])
  useEffect(() => {
    const mod = mods.find((mod) => mod.id === deployTarget?.modId)
    if (!deployTarget || !mod || handledDeploy.current === deployTarget.request) return
    handledDeploy.current = deployTarget.request
    void deploy(mod, deployTarget.version)
  }, [deployTarget, mods])
  const filtered = useMemo(() => {
    const normalized = query.trim().toLowerCase()
    return sortLibraryMods(mods.filter((mod) => [mod.name, mod.id, mod.source].join(" ").toLowerCase().includes(normalized) && matchesLibraryFilter(mod, filter, updates, folderChanges, dependencyIssues, verification, conflictMods)), sort, updates, (mod) => sourceLabel(mod.repository, mod.source), { ...folderChanges, ...dependencyIssues, ...conflictMods, ...Object.fromEntries(Object.entries(verification).filter(([, issues]) => issues.length)) })
  }, [mods, query, filter, sort, updates, folderChanges, dependencyIssues, verification, conflictMods])

  function selectMods(ids: string[], checked: boolean, range = false) {
    if (range && ids.length === 1) {
      const index = filtered.findIndex((mod) => mod.id === ids[0])
      const anchor = filtered.findIndex((mod) => mod.id === selectionAnchor.current)
      if (index >= 0 && anchor >= 0) ids = filtered.slice(Math.min(index, anchor), Math.max(index, anchor) + 1).map((mod) => mod.id)
      else selectionAnchor.current = ids[0]
    } else if (ids.length === 1) {
      if (checked) selectionAnchor.current = ids[0]
      else if (selectionAnchor.current === ids[0]) selectionAnchor.current = null
    } else selectionAnchor.current = null
    setSelection((current) => ({ ...current, ...Object.fromEntries(ids.map((id) => [id, checked])) }))
  }

  async function refresh() {
    const result = await listMods(true)
    setMods(result)
    try { setDependencyIssues(await getDependencyIssues()) } catch (error) { setError(errorMessage(error)) }
    try { setOwnershipConflicts(await getOwnershipConflicts()); setDiagnosticsError(null) } catch (error) { const message = errorMessage(error); setError(message); setDiagnosticsError(message) }
    void verifyFiles()
    onCatalogChange(result)
  }

  async function removeSelected() {
    if (!selectedMods.length) return
    setNotice(null)
    try {
      const confirmed = await ask(`Remove ${selectedMods.length} selected mod(s) and all their staged versions? ${selectedMods.map((mod) => mod.name).join(", ")}. Verified managed files will be disabled and restored; backups and configurations are kept. This cannot be undone from the catalog.`, { title: "Remove selected mods?", kind: "warning", okLabel: "Remove permanently", cancelLabel: "Cancel" })
      if (!confirmed) return
      setBusy(true)
      const failures = await runDisableAll(selectedMods.map((mod) => mod.id), (id) => removeMod(id, true, false), () => {})
      if (failures.length) setError(failures.map(({ id, error }) => `${mods.find((mod) => mod.id === id)?.name ?? id}: ${error}`).join("; "))
      else { setError(null); setNotice(`Removed ${selectedMods.length} mod(s). Original backups and configurations were kept.`) }
    } catch (error) { setError(errorMessage(error)) }
    finally { await recheck(); setBusy(false) }
  }

  /** Runs after every action, including failed ones: a rollback can also change state. */
  async function recheck() {
    try { await refresh() } catch (error) { setError((current) => [current, errorMessage(error)].filter(Boolean).join("; ")) }
  }

  async function openSource(repository: string) {
    try { await openUrl(repository); setError(null) } catch (error) { setError(errorMessage(error)) }
  }

  async function openFolder(mod: CatalogMod, source = false) {
    try { await openModFolder(mod.id, mod.version, source); setError(null) } catch (error) { setError(errorMessage(error)) }
  }

  async function useDependency(mod: CatalogMod, warning: DependencyWarning, suggestion: DependencySuggestion) {
    try {
      const dependencies = await getDependencies(mod.id, mod.version)
      if (!dependencies.some((item) => item.id.toLowerCase() === warning.id.toLowerCase())) throw new Error("This dependency changed; reopen the diagnostics to refresh it.")
      if (dependencies.some((item) => item.id.toLowerCase() === suggestion.modId.toLowerCase() && item.id.toLowerCase() !== warning.id.toLowerCase())) throw new Error("That dependency is already declared.")
      await setDependencies(mod.id, mod.version, dependencies.map((item) => item.id.toLowerCase() === warning.id.toLowerCase() ? { ...item, id: suggestion.modId } : item))
      setDiagnosticsError(null)
      setNotice(`Updated ${mod.name} to use dependency ${suggestion.modId}.`)
      await recheck()
    } catch (error) { setDiagnosticsError(errorMessage(error)) }
  }

  async function review(mod: CatalogMod, version = mod.version) {
    setBusy(true)
    setNotice(null)
    try {
      setPlan(await planDeployment(mod.id, version))
      setError(null)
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

  async function deploy(mod: CatalogMod, version = mod.version) {
    if (isModDeploying(mod.id)) { setError(`${mod.name} is already being deployed.`); return }
    setBusy(true)
    setNotice(null)
    try {
      const planned = await planDeployment(mod.id, version)
      if (deployConflict({ mod, plan: planned })) {
        setError(null)
        setPlan(planned)
        setChoices({})
        setKeepEdits(false)
        setVersionMod(null)
        setSourceMod(null)
        setEditingMod(null)
        setBusy(false)
        return
      }
      const result = await applyDeployment({ modId: mod.id, version, resolutions: [] })
      setError(null)
      applied(mod.name, version, result)
      setVersionMod(null)
    } catch (error) {
      const message = errorMessage(error)
      if (message.includes("staged file")) void openFileReview(mod, version, message)
      else setError(message)
    }
    await recheck()
    setBusy(false)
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
      const count = await resetStaging(fileReview.mod.id, fileReview.version, true)
      setStagingIssues(await getStagingIssues(fileReview.mod.id, fileReview.version))
      setFileReviewError(null)
      setNotice(`Reset ${count} staging file(s) to their recorded hashes.`)
    } catch (error) { setFileReviewError(errorMessage(error)) }
    await recheck()
    setBusy(false)
  }

  async function showVersions(mod: CatalogMod) {
    setBusy(true)
    setVersionNotice(null)
    setRollbackCandidate(null)
    try {
      const result = await getVersions(mod.id)
      const candidates = await getRollbackCandidates(mod.id)
      setRollbackCandidate(candidates[0] ?? null)
      setError(null)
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

  async function rollbackMod() {
    if (!versionMod || !rollbackCandidate) return
    if (!await ask(`Roll back ${versionMod.name} from ${rollbackCandidate.current} to ${rollbackCandidate.previous}? Conflicts will be reported without overwriting files.`, { title: "Roll back mod?", kind: "warning", okLabel: "Roll back", cancelLabel: "Cancel" })) return
    setBusy(true)
    try {
      const result = await rollbackMods(versionMod.id, true)
      if (result.failures.length) setError(result.failures.join("; "))
      else { setNotice(`Rolled back ${versionMod.name} to ${rollbackCandidate.previous}.`); setVersionMod(null) }
      await recheck()
    } catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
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
    renameReleaseAssetPreference(previousId, saved.id)
    setEditingMod(saved)
    setMods((current) => current.map((mod) => mod.id === previousId ? saved : mod))
    setNotice(previousId !== saved.id ? `Mod ID changed to ${saved.id}. Dependency references were updated.` : "Mod changes saved.")
    void refresh().catch((error: unknown) => setError(errorMessage(error)))
  }

  function applied(name: string, version: string, result: DeploymentResult) {
    const { hardLinks, copies, symlinks, removed } = result
    setNotice(hardLinks + copies + symlinks + removed === 0 ? `${name} ${version} is already applied; no files changed.` : `Applied ${name} ${version}. Hard links: ${hardLinks}; copies: ${copies}; symbolic links: ${symlinks}; removed: ${removed}.`)
  }

  async function apply() {
    if (!plan) return
    setBusy(true)
    try {
      const result = await applyDeployment({
        modId: plan.modId, version: plan.version,
        resolutions: plan.files.filter((file) => choices[file.destination]).map((file) => ({ destination: file.destination, action: choices[file.destination], observedHash: file.existingHash })),
      })
      setError(null)
      if (result.hardLinks + result.copies + result.symlinks + result.removed === 0 && plan.files.some((file) => file.status === "other_mod" && choices[file.destination] === "skip")) setNotice("Conflict resolution saved. The current owner was kept.")
      else applied(plan.modId, plan.version, result)
      setPlan(null)
    } catch (error) { setError(errorMessage(error)) }
    await recheck()
    setBusy(false)
  }

  /** Enables a mod directly, unless its plan needs a decision. */
  async function enable(mod: CatalogMod) {
    if (isModDeploying(mod.id)) { setError(`${mod.name} is already being deployed.`); return }
    setBusy(true)
    setNotice(null)
    try {
      const planned = await planDeployment(mod.id, mod.version)
      if (deployConflict({ mod, plan: planned })) {
        setError(null)
        setChoices({})
        setPlan(planned)
        setBusy(false)
        return
      }
      await applyDeployment({ modId: mod.id, version: mod.version, resolutions: [] })
      setError(null)
      setNotice(`Enabled ${mod.name} ${mod.version}.`)
    } catch (error) {
      const message = errorMessage(error)
      if (message.includes("staged file")) void openFileReview(mod, mod.version, message)
      else setError(message)
    }
    await recheck()
    setBusy(false)
  }

  async function enableAll() {
    const candidates = mods.filter((mod) => mod.status === "disabled" && (!selectedOnly || selection[mod.id]))
    setBusy(true)
    setNotice(null)
    setEnableProgress({ done: 0, total: candidates.length })
    const items: PlannedDeployment[] = []
    for (const mod of candidates) {
      try { items.push({ mod, plan: await planDeployment(mod.id, mod.version) }) } catch (error) { items.push({ mod, error: errorMessage(error) }) }
    }
    const { applied, failures } = await enablePlanned(items, async ({ mod }) => { await applyDeployment({ modId: mod.id, version: mod.version, resolutions: [] }) }, (item) => item.error ?? (deployConflict(item) ? "has a file conflict; use Enable to review it" : null), (done, total) => setEnableProgress({ done, total }))
    if (applied) setNotice(`Enabled ${applied} mod(s).`)
    if (failures.length) setError(failures.map(({ id, error }) => `${mods.find((mod) => mod.id === id)?.name ?? id}: ${error}`).join("; "))
    else setError(null)
    await recheck()
    setEnableProgress(null)
    setBusy(false)
  }

  async function disable(mod: CatalogMod) {
    setBusy(true)
    setNotice(null)
    try {
      await disableMod(mod.id, keepEdits)
      setError(null)
      setNotice(`Disabled ${mod.name}. Staged versions were retained.`)
      setKeepEdits(false)
    } catch (error) { setError(errorMessage(error)) }
    await recheck()
    setBusy(false)
  }

  async function disableAll() {
    const candidates = scoped(mods.filter((mod) => mod.status !== "disabled"))
    setBusy(true)
    setDisabling(true)
    setDisableFailures([])
    setNotice(null)
    try {
      const failures = await runDisableAll(candidates.map((mod) => mod.id), (id) => disableMod(id, keepEdits), (done, total) => setDisableProgress({ done, total }))
      setDisableFailures(failures)
      if (failures.length) setError(`${failures.length} mod(s) could not be disabled. The others were disabled; review the errors below.`)
      else { setError(null); setNotice(`Disabled ${candidates.length} mod(s). Staged versions were retained.`); setDisableAllOpen(false) }
      setKeepEdits(false)
    } finally {
      await recheck()
      setBusy(false)
      setDisabling(false)
    }
  }

  async function remove(mod: CatalogMod) {
    setNotice(null)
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
      setError(null)
      setNotice(`Removed ${mod.name}. Original backups and its configuration files were kept.`)
      setKeepEdits(false)
    } catch (error) { setError(errorMessage(error)) }
    await recheck()
    setBusy(false)
  }

  async function selectVersion(version: string) {
    if (!versionMod) return
    setSelectedVersion(version)
    setError(null)
    setVersionNotice(null)
  }

  async function deleteVersion() {
    if (!versionMod || !selectedVersion) return
    try {
      const confirmed = await ask(`Remove staged version ${selectedVersion} of ${versionMod.name}? This cannot be undone. Backups and history are retained.`, { title: "Remove version?", kind: "warning", okLabel: "Remove version", cancelLabel: "Cancel" })
      if (!confirmed) return
      setBusy(true)
      await removeVersion(versionMod.id, selectedVersion, true)
      setError(null)
      const remaining = await getVersions(versionMod.id)
      setVersions(remaining)
      setSelectedVersion(remaining.some((item) => item.version === selectedVersion) ? selectedVersion : remaining[0]?.version ?? "")
      setVersionNotice(`Removed version ${selectedVersion}.`)
    } catch (error) { setError(errorMessage(error)) }
    await recheck()
    setBusy(false)
  }

  async function deleteOldVersions() {
    if (!versionMod) return
    const candidates = removableVersions(versions, selectedVersion)
    if (!candidates.length) return
    setVersionNotice(null)
    try {
      const protectedVersions = [selectedVersion, ...versions.filter((item) => item.status === "enabled" && item.version !== selectedVersion).map((item) => item.version)]
      const confirmed = await ask(`Remove ${candidates.length} other staged version(s) of ${versionMod.name}? Keep ${protectedVersions.join(", ")}. Backups and history are retained. This cannot be undone.`, { title: "Remove old versions?", kind: "warning", okLabel: `Remove ${candidates.length} version(s)`, cancelLabel: "Cancel" })
      if (!confirmed) return
      setBusy(true)
      const failures = await removeOldVersions(versionMod.id, candidates, removeVersion)
      const removed = candidates.length - failures.length
      if (removed) setVersionNotice(`Removed ${removed} staged version(s).`)
      if (failures.length) setError(failures.map(({ version, error }) => `${version}: ${error}`).join("; "))
      else setError(null)
      const remaining = await getVersions(versionMod.id)
      setVersions(remaining)
      if (!remaining.some((item) => item.version === selectedVersion)) setSelectedVersion(remaining[0]?.version ?? "")
    } catch (error) { setError(errorMessage(error)) }
    await recheck()
    setBusy(false)
  }

  async function checkUpdate(mod: CatalogMod) {
      setBusy(true)
      setNotice(null)
      setBulkCheckError(null)
      onCheckAppUpdates()
      try {
        const result = await checkModUpdates(mod.id)
        setError(null)
        setUpdate(result)
        onUpdatesChecked({ [mod.id]: result })
        if (!result.release) setNotice("No stable release found, or the repository is unavailable.")
        else if (editingMod) setNotice(result.comparison === "newer" || result.comparison === "manual" ? `Update available: ${result.release.tag}.` : `Latest stable release: ${result.release.tag}.`)
      } catch (error) {
        const message = errorMessage(error)
        if (unsupportedUpdate(message)) { setError(null); return }
        if (editingMod) editCheckError.current = message
        setError(message)
      } finally { setBusy(false); onUpdateChecks() }
  }

  function openUpdate(mod: CatalogMod) {
    const result = updates[mod.id]
    if (!result?.release) { if (folderHasChanges(folderChanges[mod.id], mod.version)) void reviewFolder(mod); else void checkUpdate(mod); return }
    if (mod.loader && viseAsset(result.release)) { void updateVise(mod, result.release); return }
    const preferred = preferredReleaseAsset(result.release.assets, null, rememberedReleaseAsset(mod.id))
    if (preferred) { void downloadUpdate(preferred, false, mod, result); return }
    showUpdate(mod)
  }

  function showUpdate(mod: CatalogMod) {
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

  async function updateVise(mod: CatalogMod, release: Release, selected?: ReleaseAsset) {
    setBusy(true)
    setError(null)
    try {
      const result = await stageVise(release, mod, selected)
      const deployment = await deployUpdatedMod(mod.id, result.version, mod.status === "enabled")
      setNotice(updateDeploymentMessage("VISE", result.version, deployment))
      setSourceMod(null)
      await recheck()
    } catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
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

  function openUpdateAll() {
    const targets = selectedUpdates.map((mod): UpdateTarget => {
      const linked = ["newer", "manual"].includes(updates[mod.id]?.comparison ?? "") && updates[mod.id]?.release
      const folder = folderHasChanges(folderChanges[mod.id], mod.version) && !linked ? folderChanges[mod.id] : undefined
      return { mod, update: linked ? updates[mod.id] : { repository: "", release: null, comparison: "newer" }, ...(folder ? { folder } : {}) }
    })
    setError(null)
    setBulkCheckError(null)
    setNotice(null)
    setUpdateTargets(targets)
    setUpdateSelected(Object.fromEntries(targets.map(({ mod }) => [mod.id, true])))
    setUpdateProgress({})
  }

  async function updateAll() {
    const targets = (updateTargets ?? []).filter(({ mod }) => updateSelected[mod.id] && updateProgress[mod.id]?.status !== "staged")
    setUpdating(true)
    setBusy(true)
    setError(null)
    let deployed = 0
    let conflicts = 0
    let failedDeployments = 0
    const disabled = new Set<string>()
    const staged = await stageUpdates(targets, updateOperations, (id, progress) => {
      if (progress.status === "staged" && targets.some(({ mod }) => mod.id === id && mod.status === "disabled")) disabled.add(id)
      setUpdateProgress((current) => ({ ...current, [id]: progress }))
    }, async (mod, result) => {
      if (targets.some((target) => target.mod.id === mod.id && target.folder)) clearFolderChange(mod.id)
      try {
        const deployment = await deployUpdatedMod(mod.id, result.version, mod.status === "enabled")
        if (deployment.deployed) deployed++
        if (deployment.conflict) conflicts++
        return deployment.deployed ? "deployed" : deployment.conflict ? `staged; review conflicts for ${deployment.detail}` : "staged"
      } catch (error) { failedDeployments++; throw error }
    })
    if (staged) {
      setNotice(`Updated ${staged} mod(s): ${deployed} deployed automatically; ${staged - deployed - disabled.size} remain staged${disabled.size ? `; ${disabled.size} remain disabled` : ""}.${conflicts ? " Review conflicts." : ""}${failedDeployments ? " Deployment failed for some mods." : ""}`)
    }
    await recheck()
    setUpdating(false)
    setBusy(false)
    if (staged === targets.length) setUpdateTargets(null)
  }

  function clearFolderChange(id: string) {
    const next = { ...folderChanges }
    delete next[id]
    onFolderChanges(next)
  }

  async function checkAll() {
      setBusy(true)
      setNotice(null)
      setBulkCheckError(null)
      onCheckAppUpdates()
      try {
        const linked = mods.filter((mod) => (mod.repository || mod.loader || mod.id === "vise" || mod.sourceUrl) && (!selectedOnly || selection[mod.id]))
        const [foldersResult, results] = await Promise.all([Promise.allSettled([getFolderUpdates()]), Promise.allSettled(linked.map(async (mod) => [mod.id, await checkModUpdates(mod.id)] as const))])
        const folders = foldersResult[0].status === "fulfilled" ? foldersResult[0].value : {}
        const relevant = Object.fromEntries(Object.entries(folders).filter(([id]) => !selectedOnly || selection[id]))
        onFolderChanges(selectedOnly ? { ...Object.fromEntries(Object.entries(folderChanges).filter(([id]) => !selection[id])), ...relevant } : folders)
        const successes = results.flatMap((result) => result.status === "fulfilled" ? [result.value] : [])
        const failures: Array<{ id: string; name: string; message: string } | string> = results.flatMap((result, index) => result.status === "rejected" ? [{ id: linked[index].id, name: linked[index].name, message: errorMessage(result.reason) }] : [])
        if (foldersResult[0].status === "rejected") failures.push(errorMessage(foldersResult[0].reason))
        onUpdatesChecked(Object.fromEntries(successes))
        setNotice(`${successes.filter(([, result]) => result.release && (result.comparison === "newer" || result.comparison === "manual")).length} mod update(s) and ${Object.values(relevant).filter((update) => folderHasChanges(update)).length} folder change(s) to review.`)
        const actionable = failures.filter((failure) => typeof failure === "string" || !unsupportedUpdate(failure.message))
        if (actionable.length) {
          const message = actionable.map((failure) => typeof failure === "string" ? failure : `${failure.name}: ${failure.message}`).join("; ")
          setError(message)
          setBulkCheckError(message)
        }
        else setError(null)
      } catch (error) { const message = errorMessage(error); setError(message); setBulkCheckError(message) } finally { setBusy(false) }
  }

  async function downloadUpdate(asset: ReleaseAsset, explicit = false, target = sourceMod, current = update) {
      if (!current?.release || !target) { setError("Select an update before downloading."); return }
      if (target.loader) { await updateVise(target, current.release, asset); return }
      const mod = target
      setBusy(true)
      try {
        if (explicit) rememberReleaseAsset(mod.id, asset)
        const staged = await stageUpdate({ mod, update: current }, updateOperations, asset)
        setSourceMod(null)
        const deployment = await deployUpdatedMod(mod.id, staged.version, mod.status === "enabled")
        setNotice(updateDeploymentMessage(mod.name, staged.version, deployment, mod.status === "disabled"))
        await recheck()
      } catch (error) {
        const message = errorMessage(error)
        if (error instanceof UpdateReviewError) {
          setSourceMod(null)
          onOpenImport({ asset, source: releaseAssetSource(asset.name), modId: mod.id, name: mod.name, repository: current.release?.repository ?? current.repository, version: current.release?.tag ?? "", loader: mod.loader })
        } else setError(message)
      } finally { setBusy(false) }
  }

  async function manualUpdate() {
    if (!sourceMod || !update?.release) return
    setBusy(true); setError(null)
    try {
      const path = await open({ title: "Choose downloaded mod file", multiple: false, filters: [{ name: "Mod files", extensions: ["zip", "vmod", "7z", "rar", "asi", "dll"] }] })
      if (typeof path !== "string") return
      const source = await classifyImportPath(path)
      if (source === "folder") throw new Error("Choose a downloaded archive or native mod file.")
      const mod = sourceMod
      const repository = update.release.repository ?? update.repository
      const sourceUrl = isWebSource(update.release.url) ? update.release.url : mod.sourceUrl ?? undefined
      onOpenImport({ path, source, modId: mod.id, name: mod.name, repository, version: update.release.tag, loader: mod.loader, sourceUrl })
      setSourceMod(null)
    } catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  async function reviewFolder(mod: CatalogMod) {
    const update = folderChanges[mod.id]
    if (!folderHasChanges(update, mod.version)) { setError(update?.error ?? "No folder changes to review."); return }
    setBusy(true); setError(null)
    try {
      const staged = await stageUpdate({ mod, update: { repository: "", release: null, comparison: "newer" }, folder: update }, updateOperations)
      clearFolderChange(mod.id)
      const deployment = await deployUpdatedMod(mod.id, staged.version, mod.status === "enabled")
      setNotice(updateDeploymentMessage(mod.name, staged.version, deployment, mod.status === "disabled"))
      await recheck()
    } catch (error) {
      if (error instanceof UpdateReviewError) onOpenImport({ path: update.path, source: "folder", modId: mod.id, name: mod.name, repository: "", version: update.suggestedVersion ?? "", currentVersion: mod.version })
      else setError(errorMessage(error))
    } finally { setBusy(false) }
  }

  async function openDeployAll() {
    const request = ++deployRequest.current
    setBulkScope(selectedOnly ? selectedMods.map((mod) => mod.id) : null)
    setDeployAllOpen(true)
    setDeployLoading(true)
    setBusy(true)
    setError(null)
    const candidates = mods.filter((mod) => mod.status === "staged" && (!selectedOnly || selection[mod.id]))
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
      setError(null)
      setNotice("Selected mods deployed.")
      setDeployAllOpen(false)
      await refresh()
    } catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  const enabledMods = mods.filter((mod) => mod.status === "enabled")
  const disableCandidates = mods.filter((mod) => mod.status !== "disabled")
  const selectedEnabled = disableCandidates.filter((mod) => selection[mod.id])
  const selectedStaged = selectedMods.filter((mod) => mod.status === "staged")
  const selectedDisabled = selectedMods.filter((mod) => mod.status === "disabled")
  const enabling = Boolean(plan && mods.find((mod) => mod.id === plan.modId)?.status === "disabled")
  const toolbarButton = "h-7 px-1 text-xs min-[1400px]:px-2.5"

  return <Tooltip.Provider delayDuration={250}><div className="space-y-6">
    {error && !plan && !deployAllOpen && !disableAllOpen && !editingMod && !sourceMod && !versionMod && !fileReview && !updateTargets && <ErrorNotice source="Library" message={error} record={bulkCheckError !== error && editCheckError.current !== error} onDismiss={() => { setError(null); setBulkCheckError(null) }} />}
    {notice && !editingMod && !diagnosticsOpen && <Notice message={notice} onDismiss={() => setNotice(null)} />}
    {Object.keys(dependencyIssues).length > 0 && <div role="status" className="space-y-1 rounded-xl border border-amber-300/20 bg-amber-300/8 px-4 py-3 text-sm text-amber-100"><p className="font-medium">Deployment issues: missing or unavailable dependencies</p>{mods.filter((mod) => dependencyIssues[mod.id]?.length).map((mod) => <p key={mod.id} className="text-xs text-amber-100/80">{mod.name}: {dependencyIssues[mod.id].map((warning) => `${dependencyIssueLabel(warning)}: ${warning.id}`).join("; ")}. Open {mod.status === "disabled" ? "Enable" : mod.status === "enabled" ? "Versions" : "Deploy"} to review.</p>)}</div>}
    <Card className="border-white/7 bg-card/70">
      <CardHeader className="flex gap-2 border-b border-white/6 sm:flex-row sm:items-center sm:justify-between">
        <div className="shrink-0"><CardTitle>Mod Library</CardTitle><CardDescription><Button size="xs" variant="ghost" className="h-5 gap-1 px-0 text-xs font-normal text-muted-foreground" aria-label="Review conflicts and dependencies" title={`Review conflicts and dependencies${diagnosticsCount ? ` (${diagnosticsCount})` : ""}`} onClick={() => { setNotice(null); setDiagnosticsOpen(true) }}>{loading ? "Loading..." : `${filtered.length} of ${mods.length} mods`}<ShieldAlert className={diagnosticsCount ? "text-amber-200" : "text-muted-foreground"} /></Button></CardDescription></div>
        <div data-library-toolbar className="flex min-w-0 flex-1 flex-nowrap items-center gap-px overflow-x-auto py-1 min-[1100px]:gap-[3px] min-[1400px]:gap-2">
          <div className={`relative shrink-0 ${selectedOnly ? "w-20 min-[1400px]:w-44" : "w-20 min-[1250px]:w-44"}`}><Search className="pointer-events-none absolute left-2 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" /><Input ref={searchInput} aria-label="Search mods" value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search..." className="h-7 pl-7 pr-7 text-xs" />{query && <ClearButton label="Clear library search" title="Clear search" className="right-0.5 size-5" onClear={() => { setQuery(""); searchInput.current?.focus() }} />}</div>
          <select aria-label="Sort mods" title={librarySorts.find((option) => option.value === sort)?.label} value={sort} style={{ width: `${Math.max(64, (librarySorts.find((option) => option.value === sort)?.label.length ?? 0) * 6 + 32)}px` }} onChange={(event) => { const next = librarySort(event.target.value); setSort(next); localStorage.setItem("modmanager.library-sort", next) }} className="h-7 shrink-0 rounded-lg border border-input bg-card px-1 text-xs">{librarySorts.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}</select>
          <ClearableSelect aria-label="Filter mods" value={filter} defaultValue="all" clearLabel="Clear mod filter" onClear={() => setFilter("all")} onChange={(event) => setFilter(libraryFilters.find((option) => option.value === event.target.value)?.value ?? "all")} className={`h-7 shrink-0 px-1 ${filter === "all" ? "w-[72px]" : "w-[100px]"}`}>{libraryFilters.map((option) => <option key={option.value} value={option.value}>{option.value === "all" ? "All mods" : option.label}</option>)}</ClearableSelect>
          <Button variant="outline" size="xs" className={`${toolbarButton} ml-auto`} title="Check all update sources" disabled={busy || !mods.some((mod) => mod.repository || mod.sourceUrl || mod.loader || mod.id === "vise" || mod.source === "folder")} onClick={() => void checkAll()} aria-label="Check All Updates">Check All</Button>
          {(selectedOnly ? selectedUpdates.length > 0 : availableUpdates.length > 0) && <Button variant="outline" size="xs" className={toolbarButton} title={selectedOnly ? "Update selected mods" : "Update all mods"} aria-label={selectedOnly ? `Update Selected (${selectedUpdates.length})` : `Update All (${availableUpdates.length})`} disabled={busy} onClick={openUpdateAll}>{selectedOnly ? <>Update<span className="hidden min-[1400px]:inline"> ({selectedUpdates.length})</span></> : `Update All (${availableUpdates.length})`}</Button>}
          {(!selectedOnly || selectedStaged.length > 0) && <Button variant="outline" size="xs" className={toolbarButton} title={selectedOnly ? "Deploy selected mods" : "Deploy all staged mods"} aria-label={selectedOnly ? `Deploy Selected (${selectedStaged.length})` : "Deploy All"} disabled={busy || !(selectedOnly ? selectedStaged.length : mods.some((mod) => mod.status === "staged"))} onClick={() => void openDeployAll()}>{selectedOnly ? <>Deploy<span className="hidden min-[1400px]:inline"> ({selectedStaged.length})</span></> : "Deploy All"}</Button>}
          {((selectedOnly ? selectedDisabled.length > 0 : (enabledMods.length === 0 && mods.some((mod) => mod.status === "disabled"))) || enableProgress) && <Button variant="outline" size="xs" className={toolbarButton} title={selectedOnly ? "Enable selected mods" : "Enable all disabled mods"} aria-label={enableProgress ? `Enabling... ${enableProgress.done}/${enableProgress.total}` : selectedOnly ? `Enable Selected (${selectedDisabled.length})` : "Enable All"} disabled={busy} onClick={() => void enableAll()}>{enableProgress ? `Enabling ${enableProgress.done}/${enableProgress.total}` : selectedOnly ? <>Enable<span className="hidden min-[1400px]:inline"> ({selectedDisabled.length})</span></> : "Enable All"}</Button>}
          {((!selectedOnly && disableCandidates.length > 0) || (selectedOnly && selectedEnabled.length > 0)) && <Button variant="outline" size="xs" className={toolbarButton} title={selectedOnly ? "Disable selected mods" : "Disable all enabled or staged mods"} aria-label={selectedOnly ? `Disable Selected (${selectedEnabled.length})` : "Disable All"} disabled={busy || !(selectedOnly ? selectedEnabled.length : disableCandidates.length)} onClick={() => { setBulkScope(selectedOnly ? selectedMods.map((mod) => mod.id) : null); setKeepEdits(false); setDisableFailures([]); setDisableProgress({ done: 0, total: 0 }); setDisableAllOpen(true) }}>{selectedOnly ? <>Disable<span className="hidden min-[1400px]:inline"> ({selectedEnabled.length})</span></> : "Disable All"}</Button>}
          {selectedOnly && <Button variant="outline" size="xs" className={toolbarButton} title="Remove selected mods" aria-label={`Remove Selected (${selectedMods.length})`} disabled={busy} onClick={() => void removeSelected()}>Remove<span className="hidden min-[1400px]:inline"> ({selectedMods.length})</span></Button>}
          <Button variant="outline" size="xs" className={toolbarButton} title="Verify deployed files" aria-label={verifying ? "Verifying..." : "Verify Files"} disabled={busy || verifying || enabledMods.length === 0} onClick={() => void verifyFiles()}>{verifying ? "Verifying" : "Verify"}</Button>
        </div>
      </CardHeader>
      {selectedOnly && <div className="flex items-center gap-3 border-b border-white/6 px-4 py-2 text-xs text-muted-foreground"><span role="status">{selectedMods.length} mod(s) selected</span><Button size="sm" variant="ghost" disabled={busy} onClick={() => { selectionAnchor.current = null; setSelection({}) }}>Clear selection</Button></div>}
      <HorizontalScrollHint target={tableScroll} label="Scroll horizontally for more columns and mod actions." />
      <CardContent ref={tableScroll} data-scroll-overlay="library-table" className="overflow-x-auto p-0">
        {filtered.length > 0 && <LibraryTable
          mods={filtered}
          busy={busy || deployingMods.size > 0}
          updates={updates}
          updateChecks={updateChecks}
          folderChanges={folderChanges}
          verification={verification}
          dependencyIssues={dependencyIssues}
          conflicts={conflictMods}
          selected={selection}
          onSelect={selectMods}
          onOpenSource={(url) => void openSource(url)}
          onOpenFolder={(mod, source) => void openFolder(mod, source)}
          onReviewFolder={(mod) => void reviewFolder(mod)}
          onUpdate={openUpdate}
          onDeploy={(mod) => void (mod.status === "disabled" ? enable(mod) : deploy(mod))}
          onReviewFiles={(mod) => void openFileReview(mod)}
          onEdit={openEdit}
          onSettings={setSettingsMod}
          onVersions={(mod) => void showVersions(mod)}
          onDisable={(mod) => void disable(mod)}
          onRemove={(mod) => void remove(mod)}
        />}
        {!loading && filtered.length === 0 && <div className="py-16 text-center"><Boxes className="mx-auto mb-3 size-7 text-muted-foreground" /><p className="text-sm font-medium">{mods.length ? "No matching mods" : "No mods staged yet"}</p><p className="mt-1 text-xs text-muted-foreground">{mods.length ? "Try another name, ID, source, or filter." : "Use Add Mod to stage your first mod."}</p>{(query || filter !== "all") && <Button className="mt-3" variant="outline" onClick={() => { setQuery(""); setFilter("all") }}>{filter === "all" ? "Clear Search" : "Clear Search and Filters"}</Button>}</div>}
      </CardContent>
    </Card>
    {diagnosticsOpen && <Suspense fallback={<div role="status" className="text-sm text-muted-foreground">Loading diagnostics…</div>}><DiagnosticsDialog ownership={ownershipConflicts} issues={dependencyIssues} mods={mods} loading={diagnosticsLoading} error={diagnosticsError} notice={notice} onEdit={(mod) => { setDiagnosticsOpen(false); openEdit(mod) }} onReview={(mod, version) => { setDiagnosticsOpen(false); void review(mod, version) }} onDeploy={(mod, version) => { setDiagnosticsOpen(false); void deploy(mod, version) }} onUse={(mod, warning, suggestion) => void useDependency(mod, warning, suggestion)} onDismissNotice={() => setNotice(null)} onClose={() => setDiagnosticsOpen(false)} /></Suspense>}
    <DisableAllDialog
      open={disableAllOpen}
      mods={mods}
      selectedOnly={Boolean(bulkScope)}
      enabledCount={scoped(disableCandidates).length}
      error={error}
      disabling={disabling}
      progress={disableProgress}
      failures={disableFailures}
      keepEdits={keepEdits}
      onKeepEdits={setKeepEdits}
      onConfirm={() => void disableAll()}
      onClose={() => { setKeepEdits(false); setDisableAllOpen(false) }}
    />
    {updateTargets && <UpdateAllDialog
      targets={updateTargets}
      selectedOnly={selectedOnly}
      selected={updateSelected}
      progress={updateProgress}
      running={updating}
      error={error}
      onSelect={(selection) => setUpdateSelected((current) => ({ ...current, ...selection }))}
      onReview={(mod) => { setUpdateTargets(null); if (folderHasChanges(folderChanges[mod.id], mod.version) && !updates[mod.id]?.release) { const folder = folderChanges[mod.id]; onOpenImport({ path: folder.path, source: "folder", modId: mod.id, name: mod.name, repository: "", version: folder.suggestedVersion ?? "", currentVersion: mod.version }) } else showUpdate(mod) }}
      onUpdate={() => void updateAll()}
      onClose={() => setUpdateTargets(null)}
    />}
    <DeployAllDialog
      open={deployAllOpen}
      selectedOnly={Boolean(bulkScope)}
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
    {editingMod && <Suspense fallback={<div role="status" className="text-sm text-muted-foreground">Loading mod editor…</div>}><EditModDialog
      mod={editingMod}
      mods={mods}
      cache={editCache}
      busy={busy}
      error={error}
      notice={notice}
      onBusy={setBusy}
      onError={setError}
      onDismissNotice={() => setNotice(null)}
      onCheckUpdate={(mod) => void checkUpdate(mod)}
      onReviewUpdate={updates[editingMod.id]?.release ? (mod) => { setEditingMod(null); showUpdate(mod) } : undefined}
      onSaved={editSaved}
      onClose={() => setEditingMod(null)}
    /></Suspense>}
    {settingsMod && <Suspense fallback={<div role="status" className="text-sm text-muted-foreground">Loading mod settings…</div>}><ModSettingsDialog mod={settingsMod} onClose={() => setSettingsMod(null)} onChange={() => void recheck()} /></Suspense>}
    {sourceMod && <Modal open title={`Update: ${sourceMod.name}`} description="Review a release before downloading it." onClose={() => setSourceMod(null)}><div className="space-y-3">{error && <ErrorNotice source="Library updates" modId={sourceMod.id} message={error} onDismiss={() => setError(null)} />}{update && <p className="text-xs text-muted-foreground">{update.comparison === "manual" ? "The release tag is not semantic; review it manually." : update.comparison === "newer" ? "A newer release is available." : update.comparison === "same" ? "This release matches the current version." : update.comparison === "older" ? "This release is older than the current version." : "No stable release found."}</p>}{update?.release && <><div className="flex flex-wrap items-center gap-3"><label className="flex items-center gap-2 text-xs"><span>Release version</span><select aria-label="Release version" value={update.release.tag} disabled={releasesBusy} onChange={(event) => { const selected = releases.find((release) => release.tag === event.target.value); if (selected) setUpdate((current) => current ? { ...current, release: selected } : current) }} className="h-8 rounded-lg border border-input bg-card px-2 text-xs">{releases.map((release) => <option key={release.tag} value={release.tag}>{release.tag}{release.prerelease ? " (prerelease)" : ""}</option>)}</select></label><label className="flex items-center gap-2 text-xs"><Checkbox checked={includePrereleases} disabled={releasesBusy} onChange={(event) => { setIncludePrereleases(event.target.checked); void loadReleases(sourceMod.id, event.target.checked) }} />Include prereleases</label></div><GithubRelease key={update.release.url} release={update.release} preferred={preferredReleaseAsset(update.release.assets, null, rememberedReleaseAsset(sourceMod.id))} busy={busy} onDownload={(asset, explicit) => void downloadUpdate(asset, explicit)} onManual={() => void manualUpdate()} /></>}</div></Modal>}
    {versionMod && <Modal open title={`Versions: ${versionMod.name}`} description="Choose a staged version to deploy or remove. Versions are immutable." onClose={() => { if (!busy) setVersionMod(null) }}><div className="space-y-3">
      {error && <ErrorNotice source="Library" modId={versionMod.id} message={error} onDismiss={() => setError(null)} />}
      {versionNotice && <Notice message={versionNotice} onDismiss={() => setVersionNotice(null)} />}
      <div className="flex flex-wrap gap-2"><select aria-label="Staged version" value={selectedVersion} onChange={(event) => void selectVersion(event.target.value)} className="h-8 rounded-lg border border-input bg-card px-2 text-xs">{versions.map((version) => <option key={version.version} value={version.version}>{version.version} · {statusLabel(version.status)}{version.sizeBytes !== undefined ? ` · ${formatBytes(version.sizeBytes)}` : ""}</option>)}</select><Button variant="outline" disabled={busy || !selectedVersion} onClick={() => void deploy(versionMod, selectedVersion)}>Deploy selected version</Button><Button variant="outline" disabled={busy || !rollbackCandidate} title={rollbackCandidate ? `Last successfully deployed: ${rollbackCandidate.previous}` : "No previous successfully deployed version is available."} onClick={() => void rollbackMod()}>Roll back to previous</Button><Button variant="outline" disabled={busy || !selectedVersion} onClick={() => void openFileReview(versionMod, selectedVersion)}>Review / reset staging</Button><Button variant="destructive" disabled={busy || versions.length <= 1 || versions.find((version) => version.version === selectedVersion)?.status === "enabled"} title={versions.length <= 1 ? "Keep at least one version; use Remove Mod to remove the entire mod." : "Disable or switch away from this version before removing it."} onClick={() => void deleteVersion()}>Remove Version</Button></div>
      {versions.some((version) => version.sizeBytes !== undefined) && <p className="text-xs text-muted-foreground">Old versions available to remove: {formatBytes(versions.filter((version) => removableVersions(versions, selectedVersion).includes(version.version)).reduce((total, version) => total + (version.sizeBytes ?? 0), 0))} in staged payloads.</p>}
      <div className="space-y-2 border-t border-white/8 pt-3"><p className="text-xs text-muted-foreground">Remove old versions keeps the selected version and any enabled version. All other staged versions are removed together.</p><Button variant="destructive" disabled={busy || !removableVersions(versions, selectedVersion).length} onClick={() => void deleteOldVersions()}>Remove old versions ({removableVersions(versions, selectedVersion).length})</Button>{removableVersions(versions, selectedVersion).length > 0 && <details className="text-xs text-muted-foreground"><summary className="cursor-pointer">Versions to remove</summary><ul className="mt-1 list-inside list-disc">{removableVersions(versions, selectedVersion).map((version) => <li key={version}>{version}</li>)}</ul></details>}</div>
    </div></Modal>}
    {fileReview && <FileReviewDialog
      mod={fileReview.mod}
      version={fileReview.version}
      loading={fileReviewLoading}
      busy={busy}
      error={fileReviewError}
      deploymentIssues={verification[fileReview.mod.id] ?? []}
      stagingIssues={stagingIssues}
      onReset={() => void resetFiles()}
      onReviewDeployment={() => { setFileReview(null); void deploy(fileReview.mod, fileReview.version) }}
      onClose={() => setFileReview(null)}
    />}
    {plan && <DeploymentReviewDialog
      plan={plan}
      name={mods.find((mod) => mod.id === plan.modId)?.name ?? plan.modId}
      enabling={enabling}
      busy={busy}
      error={error}
      choices={choices}
      ownerNames={Object.fromEntries(mods.map((mod) => [mod.id, mod.name]))}
      onChoose={(destination, resolution) => setChoices((current) => ({ ...current, [destination]: resolution }))}
      onDeployAll={() => { setPlan(null); void openDeployAll() }}
      onApply={() => void apply()}
      onClose={() => setPlan(null)}
    />}
    {error?.includes("was edited") && <label className="flex items-center gap-2 text-xs text-muted-foreground"><Checkbox checked={keepEdits} onChange={(event) => setKeepEdits(event.target.checked)} />Keep edited files and disable; originals remain in backups.</label>}
  </div></Tooltip.Provider>
}
