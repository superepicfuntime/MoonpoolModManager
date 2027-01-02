import { open } from "@tauri-apps/plugin-dialog"
import { useEffect, useState, type RefObject } from "react"

import { DependencyEditor } from "@/components/lazy-dependency-editor"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Input } from "@/components/ui/input"
import { Modal } from "@/components/ui/modal"
import { formatDependencies, parseDependencies } from "@/lib/dependencies"
import { errorMessage } from "@/lib/errors"
import { parseExclusions } from "@/lib/exclusions"
import { getModEditData, modIdConflict, saveModEdit, type CatalogMod, type DeploymentDestination, type ModEditData } from "@/lib/imports"
import { cleanRepositoryInput, repositoryFromSource } from "@/lib/github"
import { ErrorNotice } from "@/components/error-notice"
import { Notice } from "@/components/notice"
import { automaticConfig, configFile, isManifest, isViseRuntimeData } from "@/lib/config-files"

const selectClass = "h-8 rounded-lg border border-input bg-card px-2 text-xs"

type EditModDialogProps = {
  mod: CatalogMod
  mods: CatalogMod[]
  cache: RefObject<Record<string, ModEditData>>
  busy: boolean
  error: string | null
  notice: string | null
  onBusy: (busy: boolean) => void
  onError: (error: string | null) => void
  onDismissNotice: () => void
  onCheckUpdate: (mod: CatalogMod) => void
  onReviewUpdate?: (mod: CatalogMod) => void
  onSaved: (previousId: string, mod: CatalogMod) => void
  onClose: () => void
}

export function EditModDialog({ mod, mods, cache, busy, error, notice, onBusy, onError, onDismissNotice, onCheckUpdate, onReviewUpdate, onSaved, onClose }: EditModDialogProps) {
  const [id, setId] = useState(mod.id)
  const [name, setName] = useState(mod.name)
  const [repository, setRepository] = useState(mod.repository ?? "")
  const [manualLink, setManualLink] = useState(mod.sourceUrl ?? "")
  const [version, setVersion] = useState(mod.version)
  const [data, setData] = useState<ModEditData | null>(null)
  const [loading, setLoading] = useState(true)
  const [folderPath, setFolderPath] = useState("")
  const [strategy, setStrategy] = useState<string | null>(null)
  const [exclusions, setExclusions] = useState("")
  const [dependencies, setDependencies] = useState<Record<string, string>>({})
  const [dirtyDependencies, setDirtyDependencies] = useState<Set<string>>(new Set())
  const [destinations, setDestinations] = useState<Record<string, DeploymentDestination[]>>({})
  const [dirtyDestinations, setDirtyDestinations] = useState<Set<string>>(new Set())
  const [failedSave, setFailedSave] = useState(false)
  const [showAutomatic, setShowAutomatic] = useState(false)
  const idConflict = modIdConflict(id, mods, mod.id)

  // Mounted once per edited mod: saving a new ID must not reload the drafts.
  useEffect(() => {
    let active = true
    Promise.resolve(cache.current[mod.id] ?? getModEditData(mod.id)).then((loaded) => {
      if (!active) return
      cache.current[mod.id] = loaded
      setData(loaded)
      setFolderPath(loaded.folderPath ?? "")
      setStrategy(loaded.strategy ?? null)
      setExclusions(loaded.exclusions.join("\n"))
      setDependencies(Object.fromEntries(Object.entries(loaded.dependencies).map(([key, value]) => [key, formatDependencies(value)])))
      setDestinations(loaded.destinations ?? {})
    }).catch((error: unknown) => { if (active) onError(errorMessage(error)) }).finally(() => { if (active) setLoading(false) })
    return () => { active = false }
  }, [])

  async function browseFolder() {
    try {
      const selection = await open({ title: "Choose mod source folder", directory: true, multiple: false })
      if (typeof selection === "string") setFolderPath(selection)
    } catch (error) { onError(errorMessage(error)) }
  }

  function changeDependencies(value: string) {
    setDependencies((current) => ({ ...current, [version]: value }))
    setDirtyDependencies((current) => new Set(current).add(version))
  }

  function changeDestination(path: string, value: string) {
    setDestinations((current) => ({ ...current, [version]: (current[version] ?? []).map((entry) => entry.path === path ? { ...entry, destination: value.trim() || null, automatic: value.trim() ? false : entry.automatic } : entry) }))
    setDirtyDestinations((current) => new Set(current).add(version))
  }

  function changeConfig(path: string, checked: boolean) {
    setDestinations((current) => ({ ...current, [version]: (current[version] ?? []).map((item) => item.path === path ? { ...item, configOverride: checked === automaticConfig(item.destination ?? item.path) ? null : checked } : item) }))
    setDirtyDestinations((current) => new Set(current).add(version))
  }

  async function save() {
    if (!data) return
    onBusy(true)
    try {
      const detected=repositoryFromSource(manualLink)
      const saved = { ...mod, id: id.trim(), name: name.trim(), repository: cleanRepositoryInput(repository) || detected || null, sourceUrl: manualLink.trim() && !detected ? manualLink.trim() : null }
      setRepository(saved.repository ?? "")
      setManualLink(saved.sourceUrl ?? "")
      const nextFolder = folderPath.trim() || null
      const parsedExclusions = parseExclusions(exclusions)
      await saveModEdit({
        modId: mod.id,
        id: saved.id,
        name: saved.name,
        repository: saved.repository,
        sourceUrl: saved.sourceUrl,
        dependencies: Object.fromEntries([...dirtyDependencies].map((key) => [key, parseDependencies(dependencies[key] ?? "")])),
        exclusions: parsedExclusions,
        strategy,
        destinations: Object.fromEntries([...dirtyDestinations].map((key) => [key, (destinations[key] ?? []).map(({ path, destination, configOverride }) => ({ path, destination, ...(configOverride !== undefined ? { configOverride: configOverride === true && (isViseRuntimeData(path) || isViseRuntimeData(destination ?? "")) ? null : configOverride } : {}) }))])),
        ...(mod.source === "folder" && nextFolder !== (data.folderPath ?? null) ? { folderPath: nextFolder } : {}),
      })
      onError(null)
      const next: ModEditData = {
        versions: data.versions,
        dependencies: Object.fromEntries(Object.entries(dependencies).map(([key, value]) => [key, parseDependencies(value)])),
        exclusions: parsedExclusions,
        strategy,
        destinations,
        folderPath: nextFolder,
      }
      delete cache.current[mod.id]
      cache.current[saved.id] = next
      setData(next)
      setDirtyDependencies(new Set())
      setDirtyDestinations(new Set())
      setFailedSave(false)
      onSaved(mod.id, saved)
    } catch (error) { setFailedSave(true); onError(errorMessage(error)) } finally { onBusy(false) }
  }

  function revert() {
    if (!data) return
    setId(mod.id)
    setName(mod.name)
    setRepository(mod.repository ?? "")
    setManualLink(mod.sourceUrl ?? "")
    setFolderPath(data.folderPath ?? "")
    setStrategy(data.strategy ?? null)
    setExclusions(data.exclusions.join("\n"))
    setDependencies(Object.fromEntries(Object.entries(data.dependencies).map(([key, value]) => [key, formatDependencies(value)])))
    setDestinations(data.destinations ?? {})
    setDirtyDependencies(new Set())
    setDirtyDestinations(new Set())
    setFailedSave(false)
    onError(null)
  }

  return <Modal open title={`Edit: ${mod.name}`} description="Edit mod details and sources. Staged versions are immutable." onClose={() => { if (!busy) onClose() }}>
    <div className="space-y-5">
      {error && <ErrorNotice source="Edit Mod" modId={mod.id} message={error} onDismiss={() => { onError(null); setFailedSave(false) }} onRevert={failedSave ? revert : undefined} />}
      {notice && <Notice message={notice} onDismiss={onDismissNotice} />}
      <section id="edit-details" tabIndex={-1} aria-labelledby="edit-details-title" className="scroll-mt-12 space-y-2 outline-none focus-visible:ring-1 focus-visible:ring-theme-accent/50">
        <h3 id="edit-details-title" className="text-sm font-semibold">Mod details</h3>
        <div className="grid gap-2 sm:grid-cols-2">
          <label className="space-y-1 text-xs">Display name<Input value={name} onChange={(event) => setName(event.target.value)} /></label>
          <label className="space-y-1 text-xs">Mod ID<Input value={id} onChange={(event) => setId(event.target.value)} /></label>
        </div>
        {idConflict && <p role="status" className="text-xs text-amber-100">A mod with this ID already exists: {idConflict.name}. Choose a different ID.</p>}
        <p className="text-xs text-muted-foreground">Changing the ID moves the managed staging folder and updates dependency references. Version labels stay fixed.</p>
      </section>
      <section id="edit-sources" tabIndex={-1} aria-labelledby="edit-sources-title" className="scroll-mt-12 space-y-3 border-t border-white/8 pt-4 outline-none focus-visible:ring-1 focus-visible:ring-theme-accent/50">
        <h3 id="edit-sources-title" className="text-sm font-semibold">Sources</h3>
        {mod.source === "folder" && <div className="space-y-1">
          <label className="text-xs" htmlFor="folder-source">Source folder</label>
          <div className="flex gap-2">
            <Input id="folder-source" value={folderPath} onChange={(event) => setFolderPath(event.target.value)} placeholder="Choose the folder to monitor" />
            <Button variant="outline" disabled={busy} onClick={() => void browseFolder()}>Browse</Button>
          </div>
          <p className="text-xs text-muted-foreground">Changes are detected by file hash. Clear this field to stop tracking the folder; staged files are not changed.</p>
        </div>}
        {(mod.source === "archive" || mod.source === "standalone") && <div className="space-y-1">
          <label className="text-xs" htmlFor="manual-source-link">Manual source URL</label>
          <Input id="manual-source-link" value={manualLink} onChange={(event) => setManualLink(event.target.value)} placeholder="https://example.com/mod-page" />
        </div>}
        <div className="space-y-1">
          <p className="text-xs text-muted-foreground">Git repository (enables automatic update checks)</p>
          <div className="flex gap-2">
            <Input aria-label="Git repository" value={repository} onChange={(event) => setRepository(event.target.value)} placeholder="owner/repo or https://gitlab.com/group/project" />
            <Button variant="outline" disabled={busy || !((mod.repository && repository.trim() === mod.repository) || (mod.sourceUrl && manualLink.trim() === mod.sourceUrl))} onClick={() => onCheckUpdate(mod)}>Check updates</Button>
            {onReviewUpdate && <Button variant="outline" disabled={busy} onClick={() => onReviewUpdate(mod)}>Review releases</Button>}
          </div>
        </div>
        <p className="text-xs text-muted-foreground">Git URLs entered as a manual source are linked automatically. Supported mod websites can also be checked for updates.</p>
      </section>
      <section id="edit-dependencies" tabIndex={-1} aria-labelledby="edit-dependencies-title" className="scroll-mt-12 space-y-2 border-t border-white/8 pt-4 outline-none focus-visible:ring-1 focus-visible:ring-theme-accent/50">
        <h3 id="edit-dependencies-title" className="text-sm font-semibold">Dependencies</h3>
        <p className="text-xs text-muted-foreground">Choose a staged version to edit its requirements.</p>
        {loading ? <p role="status" className="text-xs text-muted-foreground">Loading edit details...</p> : <>
          <label className="flex items-center gap-2 text-xs">Staged version<select aria-label="Edit dependencies for version" value={version} onChange={(event) => { setVersion(event.target.value); onError(null) }} className={selectClass}>{data?.versions.map((item) => <option key={item.version} value={item.version}>{item.version}</option>)}</select></label>
          <DependencyEditor value={dependencies[version] ?? ""} onChange={changeDependencies} />
        </>}
      </section>
      <section id="edit-deployment" tabIndex={-1} aria-labelledby="edit-deployment-title" className="scroll-mt-12 space-y-2 border-t border-white/8 pt-4 outline-none focus-visible:ring-1 focus-visible:ring-theme-accent/50">
        <h3 id="edit-deployment-title" className="text-sm font-semibold">Deployment</h3>
        <p className="text-xs text-muted-foreground">Set the strategy for this mod and edit destinations and configuration flags for the staged version selected above.</p>
        <label className="flex items-center gap-2 text-xs">Deployment strategy<select aria-label="Mod deployment strategy" value={strategy ?? ""} onChange={(event) => setStrategy(event.target.value || null)} className={selectClass}>
          <option value="">Inherit global setting</option>
          <option value="auto">Auto: hard link, then copy</option>
          <option value="hard_link">Hard links only</option>
          <option value="copy">Copy only</option>
          <option value="symlink">Symbolic links only</option>
        </select></label>
        <p className="text-xs text-muted-foreground">Changes apply on the next deployment. Staged file contents stay unchanged.</p>
        {(destinations[version] ?? []).some((item) => item.automatic) && <Button variant="ghost" size="sm" onClick={() => setShowAutomatic((current) => !current)}>{showAutomatic ? "Hide" : "Show"} automatically excluded files ({(destinations[version] ?? []).filter((item) => item.automatic).length})</Button>}
        <div data-scroll-overlay="edit-destinations" className="max-h-48 space-y-2 overflow-y-auto pr-1">
          {(destinations[version] ?? []).filter((item) => showAutomatic || !item.automatic).map((item) => <div key={item.path} className="grid gap-2 text-xs sm:grid-cols-[1fr_1fr]">
            <span className="truncate" title={item.path}>{item.path}</span>
            <div className="flex flex-wrap gap-2"><Input aria-label={`Deployment destination for ${item.path}`} value={item.destination ?? ""} placeholder="Not deployed" onChange={(event) => changeDestination(item.path, event.target.value)} className="min-w-[120px] flex-1" /><label className="flex items-center gap-1 whitespace-nowrap" title={isViseRuntimeData(item.path) || isViseRuntimeData(item.destination ?? "") ? "VISE runtime data cannot be a mod configuration file." : "Configuration files are copied only when missing and are never overwritten or removed."}><Checkbox aria-label={`Configuration file: ${item.path}`} checked={configFile(item.destination ?? item.path, item.configOverride)} disabled={!item.destination || isManifest(item.path) || isManifest(item.destination) || isViseRuntimeData(item.path) || isViseRuntimeData(item.destination)} onChange={(event) => changeConfig(item.path, event.target.checked)} />Config{item.configOverride != null ? " (manual)" : automaticConfig(item.destination ?? item.path) ? " (auto)" : ""}</label></div>
          </div>)}
        </div>
      </section>
      <section id="edit-exclusions" tabIndex={-1} aria-labelledby="edit-exclusions-title" className="scroll-mt-12 space-y-2 border-t border-white/8 pt-4 outline-none focus-visible:ring-1 focus-visible:ring-theme-accent/50"><h3 id="edit-exclusions-title" className="text-sm font-semibold">Exclusions</h3><label className="block space-y-1 text-xs"><span>Mod exclusions (one glob per line)</span><textarea data-scroll-overlay="mod-exclusions" value={exclusions} disabled={loading} onChange={(event) => setExclusions(event.target.value)} placeholder="plugins/locales/**" className="min-h-20 w-full rounded-lg border border-input bg-card px-3 py-2 text-sm" /></label></section>
      <div className="flex justify-end"><Button disabled={busy || !data || !id.trim() || !name.trim()} onClick={() => void save()}>{busy ? "Saving..." : "Save changes"}</Button></div>
    </div>
  </Modal>
}
