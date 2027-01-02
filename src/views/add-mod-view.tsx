import {
  ArrowRight,
  Check,
  FileArchive,
  FolderOpen,
  GitBranch,
  Info,
  X,
} from "lucide-react"
import { useEffect, useRef, useState } from "react"
import { open } from "@tauri-apps/plugin-dialog"

import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { cn } from "@/lib/utils"
import { compatMatch, discardImport, getImportDecisions, getModEditData, inspectImport, inspectLoader, listMods, modIdConflict, stageImport, type CatalogMod, type Inspection, type SourceKind } from "@/lib/imports"
import { Input } from "@/components/ui/input"
import { GithubRelease } from "@/components/github-release"
import { folderVersion, importVersion } from "@/lib/versions"
import { getVersions } from "@/lib/history"
import { checkRepository, cleanRepositoryInput, downloadGithub, isWebSource, repositoryFromSource, setRepository, type Release, type ReleaseAsset } from "@/lib/github"
import type { PendingImport } from "@/types"
import { formatDependencies, parseDependencies } from "@/lib/dependencies"
import { DependencyEditor } from "@/components/lazy-dependency-editor"
import { Checkbox } from "@/components/ui/checkbox"
import { clearImportFiles, directoryOverride, importDirectories, importDirectoryState, importFileExcluded, setImportDirectory, visibleImportFile } from "@/lib/import-exclusions"
import { releaseAssetSource, resolvePendingImport } from "@/lib/pending-import"
import { rememberReleaseAsset } from "@/lib/release-selection"
import { errorMessage } from "@/lib/errors"
import { ErrorNotice } from "@/components/error-notice"
import { Notice } from "@/components/notice"
import { automaticConfig, configFile, isManifest, isViseRuntimeData } from "@/lib/config-files"
import { metadataChanges, type PreviousMetadata } from "@/lib/metadata"
import { parseExclusions } from "@/lib/exclusions"
import { modSafetyNotice } from "@/lib/mod-safety"
import { deployUpdatedMod, updateDeploymentMessage } from "@/lib/update-deployment"
import { isModDeploying, subscribeModDeployments } from "@/lib/deployment"
import { manualImportMod } from "@/lib/manual-import"

type SourceId = SourceKind | "github"

const sources = [
  {
    id: "github",
    icon: GitBranch,
    title: "Git repository or mod page",
    detail: "GitHub, GitLab, Gitea, Forgejo, Codeberg, or a supported mod website.",
  },
  {
    id: "archive",
    icon: FileArchive,
    title: "Archive",
    detail: "Import a .zip, .vmod, .7z, or .rar archive.",
  },
  {
    id: "folder",
    icon: FolderOpen,
    title: "Local folder",
    detail: "Review an unpacked mod before staging it.",
  },
  {
    id: "standalone",
    icon: FileArchive,
    title: "Standalone file",
    detail: "Review the destination for a .asi or .dll file.",
  },
] satisfies Array<{
  id: SourceId
  icon: typeof FileArchive
  title: string
  detail: string
}>

type AddModViewProps = {
  stagingConfigured: boolean
  onSettings: () => void
  onStaged: (message?: string) => void
  onDeploy: (modId: string, version: string) => void
  onCatalogChange: () => void
  pendingImport: PendingImport | null
  onPendingConsumed: () => void
  initialRepository?: string | null
}

export function AddModView({ stagingConfigured, onSettings, onStaged, onDeploy, onCatalogChange, pendingImport, onPendingConsumed, initialRepository }: AddModViewProps) {
  const [source, setSource] = useState<SourceId>("github")
  const [inspection, setInspection] = useState<Inspection | null>(null)
  const [id, setId] = useState("")
  const [knownMods, setKnownMods] = useState<CatalogMod[]>([])
  const [name, setName] = useState("")
  const [version, setVersion] = useState("")
  const [destinations, setDestinations] = useState<Record<string, string>>({})
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [success, setSuccess] = useState<{ mod: CatalogMod; state: "staged" | "deploying" | "deployed" } | null>(null)
  const [deployingMods, setDeployingMods] = useState<ReadonlySet<string>>(new Set())
  useEffect(() => subscribeModDeployments(setDeployingMods), [])
  const inspectionToken = useRef<string | null>(null)
  const selectedAsset = useRef<ReleaseAsset | null>(null)
  const pendingRequest = useRef<{ key: string; promise: Promise<Inspection>; active: boolean; discarded: boolean } | null>(null)
  const repositoryRequest = useRef(0)
  const [repository, setRepositoryValue] = useState(initialRepository ?? "")
  const [release, setRelease] = useState<Release | null>(null)
  const [linkedRepository, setLinkedRepository] = useState<string | null>(null)
  const [linkedVersion, setLinkedVersion] = useState<string | null>(null)
  const [manualLink, setManualLink] = useState("")
  const [dependencyText, setDependencyText] = useState("")
  const [excludedFiles, setExcludedFiles] = useState<Record<string, boolean>>({})
  const [excludedDirs, setExcludedDirs] = useState<Record<string, boolean>>({})
  const [configOverrides, setConfigOverrides] = useState<Record<string, boolean>>({})
  const [modExclusions, setModExclusions] = useState<string | null>(null)
  const [metadataChangesList, setMetadataChangesList] = useState<string[]>([])
  const [showExcluded, setShowExcluded] = useState(false)
  const [showAutomatic, setShowAutomatic] = useState(false)
  const [compatChoices,setCompatChoices]=useState<Record<string,boolean>>({})
  const [pendingFailed, setPendingFailed] = useState(false)
  const [retry, setRetry] = useState(0)
  const [updatingModId, setUpdatingModId] = useState<string | null>(null)
  const [checkedSource, setCheckedSource] = useState<{ url: string; repository: string | null } | null>(null)
  const idConflict = modIdConflict(id, knownMods, updatingModId ?? undefined)

  useEffect(() => {
    let active = true
    listMods().then((mods) => { if (active) setKnownMods(mods) }).catch((error: unknown) => { if (active) setError(errorMessage(error)) })
    return () => { active = false }
  }, [inspection?.token])

  async function applyDecisions(result: Inspection, modId: string | null) {
    const destinations = Object.fromEntries(result.files.map((file) => [file.path, file.destination ?? ""]))
    const exclusions: Record<string, boolean> = {}
    const configs: Record<string, boolean> = Object.fromEntries(result.files.filter((file) => file.config).map((file) => [file.path, true]))
    if (modId) {
      try {
        const decisions = await getImportDecisions(modId, result.files.map((file) => file.path))
        for (const [path, decision] of Object.entries(decisions)) {
          if (decision.exclude) exclusions[path] = true
          else if (decision.destination) { destinations[path] = decision.destination; exclusions[path] = false }
          if (decision.configOverride != null) configs[path] = decision.configOverride
        }
      } catch (error) { setError(errorMessage(error)) }
    }
    setDestinations(destinations)
    setCompatChoices(Object.fromEntries((result.compatOptions??[]).map((option)=>[option.id,option.default])))
    setExcludedFiles(exclusions)
    setConfigOverrides(configs)
    const previous = await previousMetadata(modId)
    setDependencyText(formatDependencies(result.metadata?.dependencies ?? previous?.dependencies ?? result.dependencies))
    setModExclusions(result.metadata?.exclusions ? result.metadata.exclusions.join("\n") : previous ? previous.exclusions.join("\n") : null)
    setMetadataChangesList(previous ? metadataChanges(result, previous) : [])
  }

  async function previousMetadata(modId: string | null): Promise<PreviousMetadata | undefined> {
    if (!modId) return undefined
    const mod = (await listMods()).find((item) => item.id.toLowerCase() === modId.toLowerCase())
    if (!mod) return undefined
    const data = await getModEditData(mod.id)
    return { dependencies: data.dependencies[mod.version] ?? [], exclusions: data.exclusions, destinations: data.destinations[mod.version] ?? [] }
  }

  async function reviewImport(result: Inspection, source?: { url: string; repository: string | null } | null) {
    const mods = await listMods()
    setKnownMods(mods)
    const existing = manualImportMod(result, mods, source ?? undefined)
    inspectionToken.current = result.token
    setInspection(result)
    setUpdatingModId(existing?.id ?? null)
    setId(existing?.id ?? result.id ?? "")
    setName(existing?.name ?? result.name ?? "")
    setVersion(importVersion(result.version, source ? release?.tag ?? linkedVersion : null))
    await applyDecisions(result, existing?.id ?? result.id)
    return existing
  }

  async function useExisting(mod: CatalogMod) {
    if (!inspection) return
    setUpdatingModId(mod.id); setId(mod.id); setName(mod.name)
    await applyDecisions(inspection, mod.id)
  }

  function chooseCompat(id:string,enabled:boolean) {
    const option=inspection?.compatOptions?.find((item)=>item.id===id)
    if(!option||!inspection)return
    setCompatChoices((current)=>({...current,[id]:enabled}))
    for(const file of inspection.files.filter((file)=>option.files.some((pattern)=>compatMatch(pattern,file.path)))) {
      if (file.path.toLowerCase().endsWith(".so")) continue
      const destination=option.destinations[file.path] ?? file.suggestedDestination ?? `plugins/${file.path.split("/").slice(-1)[0]}`
      setExcludedFiles((current)=>({...current,[file.path]:!enabled}))
      if(enabled)setDestinations((current)=>({...current,[file.path]:destination}))
    }
  }

  async function pickManual() {
    setSource("archive")
    setBusy(true)
    try {
      const selection = await open({ title: "Choose downloaded mod archive", multiple: false, filters: [{ name: "Mod archives", extensions: ["zip", "vmod", "7z", "rar"] }] })
      if (typeof selection !== "string") return
      const result = await inspectImport(selection, "archive")
      const existing = await reviewImport(result, checkedSource)
      if (checkedSource) applyCheckedSource(existing)
      setError(null); setExcludedDirs({})
    } catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  function applyCheckedSource(existing?: CatalogMod) {
    if (!checkedSource) return
    const git = checkedSource.repository ?? (isWebSource(checkedSource.url) ? null : checkedSource.url)
    setLinkedRepository(git)
    setLinkedVersion(release?.tag ?? null)
    if (isWebSource(checkedSource.url) && !git) setManualLink(existing?.sourceUrl ?? checkedSource.url)
  }

  useEffect(() => () => {
    if (inspectionToken.current) {
      void discardImport(inspectionToken.current).catch((error: unknown) => {
        console.error("Could not discard the temporary import", error)
      })
    }
  }, [])

  useEffect(() => {
    if (!pendingImport) return
    let active = true
    setBusy(true)
    setPendingFailed(false)
    const key = JSON.stringify(pendingImport)
    let request = pendingRequest.current
    if (!request || request.key !== key) {
      if (inspectionToken.current) { void discardImport(inspectionToken.current).catch((error: unknown) => console.error("Could not discard the previous import", error)); inspectionToken.current = null }
      setInspection(null)
      setSuccess(null)
      request = { key, promise: resolvePendingImport(pendingImport, { download: downloadGithub, inspect: (path) => inspectImport(path, "archive"), inspectLoader, inspectFolder: (path) => inspectImport(path, "folder"), inspectSource: inspectImport }), active: true, discarded: false }
      pendingRequest.current = request
    }
    request.active = true
    const current = request
    current.promise.then(async (result) => {
      if (!active) {
        if (!current.active && !current.discarded) { current.discarded = true; void discardImport(result.token).catch((error: unknown) => console.error("Could not discard an abandoned import", error)) }
        return
      }
      inspectionToken.current = result.token
      setInspection(result)
      setUpdatingModId(pendingImport.modId ?? null)
      setId(pendingImport.modId ?? result.id ?? "")
      setName(pendingImport.name ?? result.name ?? "")
      if (pendingImport.source === "folder") {
        const versions = pendingImport.modId ? (await getVersions(pendingImport.modId)).map((item) => item.version) : []
        setVersion(folderVersion(result.version, pendingImport.currentVersion, pendingImport.version, versions))
      } else setVersion(importVersion(result.version, pendingImport.version))
      if (pendingImport.source) setSource(pendingImport.source)
      await applyDecisions(result, pendingImport.modId ?? result.id)
      setExcludedDirs({})
      setLinkedRepository(pendingImport.repository && !isWebSource(pendingImport.repository) ? pendingImport.repository : null)
      setLinkedVersion(pendingImport.source === "folder" ? null : pendingImport.version)
      const manual=pendingImport.sourceUrl ?? (isWebSource(pendingImport.repository) ? pendingImport.repository : "")
      const detected=repositoryFromSource(manual)
      if (detected) setLinkedRepository(detected)
      setManualLink(detected ? "" : manual)
      // Consuming the import deactivates this effect, so the finally below would skip this.
      setBusy(false)
      setError(null)
      onPendingConsumed()
    }).catch((error: unknown) => { if (active) { setError(errorMessage(error)); setPendingFailed(true) } }).finally(() => { if (active) setBusy(false) })
    return () => { active = false; if (pendingRequest.current === current) current.active = false }
  }, [pendingImport, onPendingConsumed, retry])

  async function choose() {
    setSuccess(null)
    let request = 0
    try {
      if (source === "github") {
        setBusy(true)
        request = ++repositoryRequest.current
        const cleaned = cleanRepositoryInput(repository)
        if (cleaned !== repository) setRepositoryValue(cleaned)
        const result = await checkRepository(cleaned)
        if (request !== repositoryRequest.current) return
        setRelease(result)
        setCheckedSource(result ? { url: cleaned, repository: result.repository ?? null } : null)
        if (!result) setError("No stable release found, or the repository is unavailable.")
        else setError(null)
        return
      }
      const selection = await open({
        title: source === "folder" ? "Choose mod folder" : "Choose mod file",
        directory: source === "folder",
        multiple: false,
        filters: source === "archive" ? [{ name: "Mod archives", extensions: ["zip", "vmod", "7z", "rar"] }] : source === "standalone" ? [{ name: "Native mod files", extensions: ["asi", "dll"] }] : undefined,
      })
      if (typeof selection !== "string") return
      setBusy(true)
      const result = await inspectImport(selection, source)
      const existing = await reviewImport(result, checkedSource)
      if (checkedSource) applyCheckedSource(existing)
      setError(null)
      setExcludedDirs({})
    } catch (error) {
      if (!request || request === repositoryRequest.current) setError(errorMessage(error))
    } finally {
      setBusy(false)
    }
  }

  async function download(asset: ReleaseAsset, explicit = false) {
      setBusy(true)
      try {
        selectedAsset.current = explicit ? asset : null
        const input = cleanRepositoryInput(repository)
        const path = await downloadGithub(release?.repository ?? input, asset.id, asset.name)
        const result = await inspectImport(path, releaseAssetSource(asset.name))
        const existing = await reviewImport(result, { url: input, repository: release?.repository ?? null })
        setVersion(importVersion(result.version, release?.tag))
        setError(null)
        setLinkedRepository(release?.repository ?? (isWebSource(input) ? null : input))
        if (isWebSource(input) && !release?.repository) setManualLink(input)
        setLinkedVersion(release?.tag ?? null)
        if (existing && isWebSource(input) && !release?.repository) setManualLink(existing.sourceUrl ?? input)
      } catch (error) {
        setError(errorMessage(error))
      } finally { setBusy(false) }
  }

  async function discard() {
    if (!inspection) return
    setBusy(true)
    setError(null)
    try {
      await discardImport(inspection.token)
      inspectionToken.current = null
      selectedAsset.current = null
      setInspection(null)
      setUpdatingModId(null)
      setRepositoryValue("")
      setRelease(null)
      setLinkedRepository(null)
      setLinkedVersion(null)
      setManualLink("")
      setCheckedSource(null)
      setDependencyText("")
      setModExclusions(null)
      setMetadataChangesList([])
      setExcludedFiles({})
      setExcludedDirs({})
      setShowExcluded(false)
      setShowAutomatic(false)
      setLinkedRepository(null)
      setLinkedVersion(null)
    } catch (error) {
      setError(errorMessage(error))
    } finally {
      setBusy(false)
    }
  }

  async function stage() {
    if (!inspection) return
    setBusy(true)
    try {
      const result = await stageImport({
        token: inspection.token, id: id.trim(), name: name.trim(), version: version.trim(),
        destinations: inspection.files.map((file) => ({ path: file.path, destination: isExcluded(file.path) ? null : destinations[file.path]?.trim() || null, exclude: file.path in excludedFiles ? excludedFiles[file.path] : directoryOverride(file.path, excludedDirs) === true, configOverride: isViseRuntimeData(file.path) || isViseRuntimeData(destinations[file.path] ?? "") ? null : configOverrides[file.path] ?? null })),
        dependencies: parseDependencies(dependencyText),
        ...(modExclusions !== null ? { exclusions: parseExclusions(modExclusions) } : {}),
        ...(inspection.source !== "folder" && !linkedRepository ? { sourceUrl: manualLink.trim() || null } : {}),
      })
      inspectionToken.current = null
      if (selectedAsset.current) rememberReleaseAsset(result.id, selectedAsset.current)
      selectedAsset.current = null
      const previous = updatingModId && updatingModId.toLowerCase() === id.trim().toLowerCase() ? knownMods.find((mod) => mod.id === updatingModId) : undefined
      const automatic = previous?.status === "enabled"
      setSuccess({ mod: result, state: automatic ? "deploying" : "staged" })
      setInspection(null)
      setUpdatingModId(null)
      let deploymentError = false
      let linkingError = false
      if (automatic) {
          try {
            const deployment = await deployUpdatedMod(result.id, result.version, true)
            if (deployment.deployed) setSuccess({ mod: result, state: "deployed" })
            if (deployment.conflict) { deploymentError = true; setSuccess({ mod: result, state: "staged" }); setError(updateDeploymentMessage(result.name, result.version, deployment)) }
          } catch (error) { deploymentError = true; setSuccess({ mod: result, state: "staged" }); setError(`Staged successfully, but deployment failed: ${errorMessage(error)}`) }
      }
      if (linkedRepository && inspection.source !== "folder") {
        try { await setRepository(result.id, linkedRepository) } catch (error) { linkingError = true; setError(`Staged successfully, but the repository could not be linked: ${errorMessage(error)}`) }
      }
      if ((!linkedRepository || inspection.source === "folder") && !deploymentError) setError(null)
      onCatalogChange()
      setRepositoryValue("")
      setRelease(null)
      setLinkedRepository(null)
      setLinkedVersion(null)
      setManualLink("")
      setDependencyText("")
      setModExclusions(null)
      setMetadataChangesList([])
      setExcludedFiles({})
      setExcludedDirs({})
      setShowExcluded(false)
      if (!deploymentError && !linkingError) onStaged(automatic ? `Deployed ${result.name} ${result.version}. Automatically deployed after updating.` : result.status === "disabled" ? `Updated ${result.name} ${result.version}; it remains disabled.` : `Staged ${result.name} ${result.version}. It has not been deployed.`)

    } catch (error) {
      setError(errorMessage(error))
    } finally {
      setBusy(false)
    }
  }

  function isExcluded(path: string): boolean {
    const file = inspection?.files.find((file) => file.path === path)
    return file ? importFileExcluded(file, excludedFiles, excludedDirs) : false
  }

  function toggleDirectory(directory: string, excluded: boolean) {
    setExcludedDirs((current) => setImportDirectory(current, directory, excluded))
    setExcludedFiles((current) => clearImportFiles(current, directory))
  }

  function toggleConfig(path: string, checked: boolean) {
    const automatic = inspection?.files.find((file) => file.path === path)?.config || automaticConfig(destinations[path] || path)
    setConfigOverrides((current) => { const next = { ...current }; if (checked === automatic) delete next[path]; else next[path] = checked; return next })
  }

  return (
    <div className="mx-auto max-w-5xl space-y-6">
      {error && <ErrorNotice source="Add Mod" message={error} onDismiss={() => setError(null)} />}
      {pendingImport && !pendingFailed && <div role="status" className="rounded-xl border border-theme-accent/20 bg-theme-accent/8 px-4 py-3 text-sm text-theme-accent-soft">{pendingImport.source === "folder" ? "Inspecting changed folder files..." : pendingImport.asset ? "Downloading and inspecting the selected update..." : "Inspecting the selected update..."}</div>}
      {pendingFailed && pendingImport && <div className="flex gap-2"><Button variant="outline" onClick={() => { pendingRequest.current = null; setRetry((current) => current + 1) }}>Retry Download & Review</Button><Button variant="ghost" onClick={() => { pendingRequest.current = null; setPendingFailed(false); onPendingConsumed() }}>Cancel</Button></div>}
      {success && <Notice persistent={success.state === "deploying"} summary={success.state === "deployed" ? `Deployed ${success.mod.name} ${success.mod.version}.` : success.state === "deploying" ? `Deploying ${success.mod.name} ${success.mod.version} automatically…` : success.mod.status === "disabled" ? `Updated ${success.mod.name} ${success.mod.version}; remains disabled.` : `Staged ${success.mod.name} ${success.mod.version}.`} message={success.state === "deployed" ? `Deployed ${success.mod.name} ${success.mod.version} automatically after updating.` : success.state === "deploying" ? `Staged ${success.mod.name} ${success.mod.version}; deploying automatically now.` : success.mod.status === "disabled" ? `Updated ${success.mod.name} ${success.mod.version}; it remains disabled.` : `Staged ${success.mod.name} ${success.mod.version}. It has not been deployed.`} onDismiss={() => setSuccess(null)}><div className="flex gap-2"><Button variant="outline" onClick={() => onStaged()}>View Library</Button>{success.state === "staged" && success.mod.status !== "disabled" && <Button disabled={deployingMods.has(success.mod.id.toLowerCase())} onClick={() => { if (!isModDeploying(success.mod.id)) onDeploy(success.mod.id, success.mod.version) }}>Deploy</Button>}</div></Notice>}
      <p className="text-xs leading-relaxed text-muted-foreground">{modSafetyNotice}</p>
      {!stagingConfigured && <div className="flex items-center justify-between gap-3 rounded-xl border border-white/10 bg-white/[0.035] px-4 py-3"><p className="text-sm">Choose a staging folder before importing.</p><Button variant="outline" onClick={onSettings}>Open Settings</Button></div>}
      <div className="flex items-center justify-center gap-2">
        <Step number="1" label="Choose source" active={!inspection && !pendingImport} />
        <div className="h-px w-16 bg-white/8" />
        <Step number="2" label="Review" active={Boolean(inspection) || Boolean(pendingImport)} />
        <div className="h-px w-16 bg-white/8" />
        <Step number="3" label="Stage" />
      </div>

      {!inspection && !pendingImport && <Card className="border-white/7 bg-card/70">
        <CardHeader className="text-center">
          <CardTitle>Choose a Mod Source</CardTitle>
          <CardDescription>
            Review the mod before staging or deploying it.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-4">
            {sources.map(({ id, icon: Icon, title, detail }) => {
              const selected = source === id

              return (
                <button
                  key={id}
                  className={cn(
                    "relative rounded-2xl border p-5 text-left transition-all",
                    selected
                      ? "border-theme-accent/30 bg-theme-accent/[0.045] shadow-[0_0_0_1px_color-mix(in_oklch,var(--theme-accent)_6%,transparent)]"
                      : "border-white/8 bg-white/[0.02] hover:border-white/14 hover:bg-white/[0.035]",
                  )}
                  onClick={() => { repositoryRequest.current++; setSource(id); setRelease(null); setError(null); if (id !== "github") { setLinkedRepository(null); setLinkedVersion(null) } }}
                  aria-pressed={selected}
                >
                  {selected && (
                    <span className="absolute right-3 top-3 grid size-5 place-items-center rounded-full bg-theme-accent text-theme-accent-foreground">
                      <Check className="size-3" />
                    </span>
                  )}
                  <div className="mb-8 grid size-11 place-items-center rounded-xl bg-white/[0.045] text-muted-foreground">
                    <Icon className="size-5" />
                  </div>

                  <p className="text-sm font-semibold">{title}</p>
                  <p className="mt-1 text-xs leading-relaxed text-muted-foreground">
                    {detail}
                  </p>
                </button>
              )
            })}
          </div>

          {source === "github" && <div className="mt-5 space-y-4"><label className="block space-y-1 text-xs"><span>Git repository or mod page URL</span><Input value={repository} onChange={(event) => { repositoryRequest.current++; setRepositoryValue(event.target.value); setRelease(null); setCheckedSource(null) }} placeholder="owner/repo or https://vise.website/mod/example" /></label>{release && <GithubRelease key={release.url} release={release} busy={busy} onDownload={(asset, explicit) => void download(asset, explicit)} onManual={() => void pickManual()} />}</div>}

          {(source !== "github" || !release) && <div className="mt-6 flex items-start gap-3 rounded-xl border border-sky-300/10 bg-sky-300/[0.035] p-4">
            <Info className="mt-0.5 size-4 shrink-0 text-sky-200" />
            <div>
              <p className="text-sm font-medium">Review Mod Identity</p>
              <p className="mt-1 text-xs leading-relaxed text-muted-foreground">
                Confirm ID, name, and version when metadata is missing.
              </p>
            </div>
          </div>}

          <div className="mt-6 flex justify-end">
            <Button
              size="lg"
              disabled={busy || !stagingConfigured || (source === "github" && !repository.trim())}
              onClick={() => void choose()}
              className="bg-theme-accent text-theme-accent-foreground"
            >
              {source === "github" ? busy ? "Checking..." : "Check stable release" : busy ? "Inspecting..." : `Choose ${source === "archive" ? "archive" : source === "standalone" ? "file" : "folder"}`}
              <ArrowRight data-icon="inline-end" />
            </Button>
          </div>
        </CardContent>
      </Card>}
      {inspection && <Card className="border-white/7 bg-card/70">
        <CardHeader>
          <CardTitle>Review {inspection.originalName}</CardTitle>
          <CardDescription>Confirm identity and destinations before staging.{inspection.source === "folder" ? " Folder changes are staged as a new immutable version; choose a version before applying." : ""}{linkedVersion ? ` Git tag: ${linkedVersion}.` : ""}</CardDescription>
        </CardHeader>
        <CardContent className="space-y-5">
          <div className="grid gap-3 md:grid-cols-3">
            <label className="space-y-1 text-xs"><span>Mod ID</span><Input value={id} onChange={(event) => { setId(event.target.value); if (updatingModId && event.target.value.trim().toLowerCase() !== updatingModId.toLowerCase()) setUpdatingModId(null) }} placeholder="example-mod" /></label>
            <label className="space-y-1 text-xs"><span>Display name</span><Input value={name} onChange={(event) => setName(event.target.value)} placeholder="Example Mod" /></label>
            <label className="space-y-1 text-xs"><span>Version</span><Input value={version} onChange={(event) => setVersion(event.target.value)} placeholder="1.0.0" /></label>
          </div>
          {idConflict && <div role="status" className="flex flex-wrap items-center gap-2 text-xs text-amber-100"><p>A mod with this ID already exists: {idConflict.name}. Use a different ID for a new mod, or stage a new version for the existing mod.</p><Button size="xs" variant="outline" onClick={() => void useExisting(idConflict)}>Use existing mod</Button></div>}
          {updatingModId && <p role="status" className="text-xs text-theme-accent-soft">Updating existing Library mod: {name}. Its earlier file decisions and dependencies are reused.</p>}
          {inspection.source !== "folder" && !linkedRepository && <label className="block space-y-1 text-xs"><span>Manual source URL (optional)</span><Input aria-label="Manual source URL" value={manualLink} onChange={(event) => setManualLink(event.target.value)} placeholder="https://example.com/mod-page" /><span className="text-muted-foreground">A link to the mod page. Supported mod websites can also be checked for updates.</span></label>}
          {inspection.source === "folder" && inspection.id === null && inspection.name === null && <p className="text-xs text-theme-accent-soft">This folder has no reliable mod identity. Enter a mod ID and display name before staging.</p>}
          {metadataChangesList.length > 0 && <p role="status" className="text-xs text-theme-accent-soft">Metadata changed: {metadataChangesList.join(", ")}. Review before staging.</p>}
          {inspection.metadataWarnings?.map((warning)=><p key={warning} role="status" className="text-xs text-amber-100">{warning}</p>)}
          {inspection.compatOptions?.map((option)=><label key={option.id} className="flex items-center gap-2 text-xs"><Checkbox aria-label={option.name} checked={compatChoices[option.id]??option.default} onChange={(event)=>chooseCompat(option.id,event.target.checked)} /><span>{option.name}<span className="ml-2 text-muted-foreground">{option.description}</span></span></label>)}
          {inspection.metadata?.destinations && <p className="text-xs text-muted-foreground">Manifest destinations: {Object.entries(inspection.metadata.destinations).map(([path, destination]) => `${path} → ${destination}`).join("; ")}</p>}
          {inspection.metadata?.configFiles?.length ? <p className="text-xs text-muted-foreground">Manifest configs: {inspection.metadata.configFiles.join(", ")}</p> : null}
          <div className="space-y-2">
            <p className="text-sm font-medium">Game Destinations</p>
            {importDirectories(inspection.files).map((directory) => {
              const state = importDirectoryState(directory, inspection.files, excludedFiles, excludedDirs)
              return <label key={directory} className="flex items-center gap-2 text-xs text-muted-foreground" style={{ marginLeft: (directory.split("/").length - 1) * 12 }}><Checkbox checked={state.checked} indeterminate={state.mixed} onChange={(event) => toggleDirectory(directory, event.target.checked)} /><span>Exclude directory: {directory}</span>{state.automatic && <span className="text-theme-accent-soft">{state.overridden ? "Automatic exclusion overridden" : "Automatically excluded"}</span>}</label>
            })}
            {inspection.files.some((file) => !file.automatic && (file.optional || isExcluded(file.path))) && <Button variant="ghost" size="sm" onClick={() => setShowExcluded((current) => !current)}>{showExcluded ? "Hide" : "Show"} excluded files ({inspection.files.filter((file) => !file.automatic && (file.optional || isExcluded(file.path))).length})</Button>}
            {inspection.files.some((file) => file.automatic) && <Button variant="ghost" size="sm" onClick={() => setShowAutomatic((current) => !current)}>{showAutomatic ? "Hide" : "Show"} automatically excluded files ({inspection.files.filter((file) => file.automatic).length})</Button>}
            <div data-scroll-overlay="import-files" className="max-h-[340px] space-y-1 overflow-y-auto pr-1">
            {inspection.files.filter((file) => visibleImportFile(file, showExcluded, showAutomatic, excludedFiles, excludedDirs)).map((file) => <div key={file.path} className="grid gap-2 rounded-lg border border-white/7 bg-white/[0.02] p-2 md:grid-cols-[1fr_1.3fr]">
              <div className="min-w-0"><p className="truncate text-xs font-medium" title={file.path}>{file.path}</p><p className="mt-1 text-[10px] text-muted-foreground">{file.exclusionReason ? `Automatically excluded: ${file.exclusionReason}` : file.optional ? "Not deployed by default (non-runtime)" : file.metadata ? "Metadata; deployment optional" : `${file.size.toLocaleString()} bytes`}</p></div>
              <div className="flex flex-wrap gap-2"><Input aria-label={`Destination for ${file.path}`} value={isExcluded(file.path) ? "" : destinations[file.path] ?? ""} disabled={isExcluded(file.path)} onChange={(event) => setDestinations((current) => ({ ...current, [file.path]: event.target.value }))} placeholder={file.metadata || file.optional ? "Not deployed" : "Choose a game-relative destination"} className="min-w-[120px] flex-1" />{file.suggestedDestination && <Button variant="outline" size="sm" onClick={() => { setExcludedFiles((current) => ({ ...current, [file.path]: false })); setDestinations((current) => ({ ...current, [file.path]: file.suggestedDestination! })) }}>Use Suggested</Button>}<label className="flex items-center gap-1 whitespace-nowrap text-xs"><Checkbox checked={isExcluded(file.path)} onChange={(event) => setExcludedFiles((current) => ({ ...current, [file.path]: event.target.checked }))} />Exclude</label><label className="flex items-center gap-1 whitespace-nowrap text-xs" title={isViseRuntimeData(file.path) || isViseRuntimeData(destinations[file.path] ?? "") ? "VISE runtime data cannot be a mod configuration file." : "Configuration files are copied only when missing and are never overwritten or removed."}><Checkbox aria-label={`Configuration file: ${file.path}`} checked={configFile(destinations[file.path] || file.path, configOverrides[file.path] ?? (file.config ? true : null))} disabled={isExcluded(file.path) || file.metadata || isManifest(file.path) || isManifest(destinations[file.path] ?? "") || isViseRuntimeData(file.path) || isViseRuntimeData(destinations[file.path] ?? "")} onChange={(event) => toggleConfig(file.path, event.target.checked)} />Config{configOverrides[file.path] != null && configOverrides[file.path] !== file.config ? " (manual)" : file.config || automaticConfig(destinations[file.path] || file.path) ? " (auto)" : ""}</label></div>
            </div>)}
            </div>
          </div>
          <div className="space-y-2"><p className="text-sm font-medium">Dependencies (Optional)</p><DependencyEditor value={dependencyText} onChange={setDependencyText} /><p className="text-xs text-muted-foreground">Missing or incompatible dependencies warn during deployment; they do not block it.</p></div>
          {modExclusions !== null && <label className="block space-y-1 text-xs"><span>Mod metadata exclusions (one glob per line)</span><textarea aria-label="Mod metadata exclusions" value={modExclusions} onChange={(event) => setModExclusions(event.target.value)} className="min-h-20 w-full rounded-lg border border-input bg-card p-2 text-sm" /></label>}
          <div className="flex justify-end gap-2">
            <Button variant="outline" disabled={busy} onClick={() => void discard()}><X data-icon="inline-start" />Discard</Button>
            <Button disabled={busy || !id.trim() || !name.trim() || !version.trim()} onClick={() => void stage()} className="bg-theme-accent text-theme-accent-foreground hover:bg-theme-accent-hover">{busy ? "Staging..." : "Stage mod"}</Button>
          </div>
        </CardContent>
      </Card>}
    </div>
  )
}

type StepProps = {
  number: string
  label: string
  active?: boolean
}

function Step({ number, label, active = false }: StepProps) {
  return (
    <div
      className={cn(
        "flex items-center gap-2 text-xs",
        active ? "text-foreground" : "text-muted-foreground",
      )}
    >
      <span
        className={cn(
          "grid size-6 place-items-center rounded-full border text-[10px] font-semibold",
          active
            ? "border-theme-accent/25 bg-theme-accent/8 text-theme-accent-soft"
            : "border-white/10 bg-white/[0.025]",
        )}
      >
        {number}
      </span>
      {label}
    </div>
  )
}
