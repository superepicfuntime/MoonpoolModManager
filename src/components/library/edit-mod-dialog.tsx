import { open } from "@tauri-apps/plugin-dialog"
import { useEffect, useState, type RefObject } from "react"

import { DependencyEditor } from "@/components/dependency-editor"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Input } from "@/components/ui/input"
import { Modal } from "@/components/ui/modal"
import { formatDependencies, parseDependencies } from "@/lib/dependencies"
import { errorMessage } from "@/lib/errors"
import { parseExclusions } from "@/lib/exclusions"
import { getModEditData, saveModEdit, type CatalogMod, type DeploymentDestination, type ModEditData } from "@/lib/imports"
import { cleanRepositoryInput } from "@/lib/github"
import { ErrorNotice } from "@/components/error-notice"
import { automaticConfig, configFile, isManifest } from "@/lib/config-files"

const selectClass = "h-8 rounded-lg border border-input bg-card px-2 text-xs"

type EditModDialogProps = {
  mod: CatalogMod
  cache: RefObject<Record<string, ModEditData>>
  busy: boolean
  error: string | null
  notice: string | null
  onBusy: (busy: boolean) => void
  onError: (error: string | null) => void
  onCheckUpdate: (mod: CatalogMod) => void
  onSaved: (previousId: string, mod: CatalogMod) => void
  onClose: () => void
}

export function EditModDialog({ mod, cache, busy, error, notice, onBusy, onError, onCheckUpdate, onSaved, onClose }: EditModDialogProps) {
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
    setDestinations((current) => ({ ...current, [version]: (current[version] ?? []).map((entry) => entry.path === path ? { ...entry, destination: value.trim() || null } : entry) }))
    setDirtyDestinations((current) => new Set(current).add(version))
  }

  function changeConfig(path: string, checked: boolean) {
    setDestinations((current) => ({ ...current, [version]: (current[version] ?? []).map((item) => item.path === path ? { ...item, configOverride: checked === automaticConfig(item.destination ?? item.path) ? null : checked } : item) }))
    setDirtyDestinations((current) => new Set(current).add(version))
  }

  async function save() {
    if (!data) return
    onBusy(true)
    onError(null)
    try {
      const saved = { ...mod, id: id.trim(), name: name.trim(), repository: cleanRepositoryInput(repository) || null, sourceUrl: manualLink.trim() || null }
      setRepository(saved.repository ?? "")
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
        destinations: Object.fromEntries([...dirtyDestinations].map((key) => [key, destinations[key] ?? []])),
        ...(mod.source === "folder" && nextFolder !== (data.folderPath ?? null) ? { folderPath: nextFolder } : {}),
      })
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
      onSaved(mod.id, saved)
    } catch (error) { onError(errorMessage(error)) } finally { onBusy(false) }
  }

  return <Modal open title={`Edit: ${mod.name}`} description="Edit mod details and sources. Staged versions are immutable." onClose={() => { if (!busy) onClose() }}>
    <div className="space-y-5">
      {error && <ErrorNotice message={error} />}
      {notice && <p role="status" className="text-sm text-theme-accent-soft">{notice}</p>}
      <section className="space-y-2">
        <p className="text-sm font-medium">Mod details</p>
        <div className="grid gap-2 sm:grid-cols-2">
          <label className="space-y-1 text-xs">Display name<Input value={name} onChange={(event) => setName(event.target.value)} /></label>
          <label className="space-y-1 text-xs">Mod ID<Input value={id} onChange={(event) => setId(event.target.value)} /></label>
        </div>
        <p className="text-xs text-muted-foreground">Changing the ID moves the managed staging folder and updates dependency references. Version labels stay fixed.</p>
      </section>
      <section className="space-y-3">
        <p className="text-sm font-medium">Sources</p>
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
            <Button variant="outline" disabled={busy || !mod.repository || repository.trim() !== mod.repository} onClick={() => onCheckUpdate(mod)}>Check updates</Button>
          </div>
        </div>
        <p className="text-xs text-muted-foreground">Choose either a Git repository or a manual source URL. Clear one to use the other. Manual links do not enable automatic update checks.</p>
      </section>
      <section className="space-y-2">
        <p className="text-sm font-medium">Dependencies</p>
        {loading ? <p role="status" className="text-xs text-muted-foreground">Loading edit details...</p> : <>
          <label className="flex items-center gap-2 text-xs">Staged version<select aria-label="Edit dependencies for version" value={version} onChange={(event) => { setVersion(event.target.value); onError(null) }} className={selectClass}>{data?.versions.map((item) => <option key={item.version} value={item.version}>{item.version}</option>)}</select></label>
          <DependencyEditor value={dependencies[version] ?? ""} onChange={changeDependencies} />
        </>}
      </section>
      <section className="space-y-2">
        <p className="text-sm font-medium">Deployment settings</p>
        <label className="flex items-center gap-2 text-xs">Deployment strategy<select aria-label="Mod deployment strategy" value={strategy ?? ""} onChange={(event) => setStrategy(event.target.value || null)} className={selectClass}>
          <option value="">Inherit global setting</option>
          <option value="auto">Auto: hard link, then copy</option>
          <option value="hard_link">Hard links only</option>
          <option value="copy">Copy only</option>
          <option value="symlink">Symbolic links only</option>
        </select></label>
        <p className="text-xs text-muted-foreground">Changes apply on the next deployment. Staged file contents stay unchanged.</p>
        <div data-scroll-overlay="edit-destinations" className="max-h-48 space-y-2 overflow-y-auto pr-1">
          {(destinations[version] ?? []).map((item) => <div key={item.path} className="grid gap-2 text-xs sm:grid-cols-[1fr_1fr]">
            <span className="truncate" title={item.path}>{item.path}</span>
            <div className="flex gap-2"><Input aria-label={`Deployment destination for ${item.path}`} value={item.destination ?? ""} placeholder="Not deployed" onChange={(event) => changeDestination(item.path, event.target.value)} /><label className="flex items-center gap-1 whitespace-nowrap" title="Configuration files are copied only when missing and are never overwritten or removed."><Checkbox aria-label={`Configuration file: ${item.path}`} checked={configFile(item.destination ?? item.path, item.configOverride)} disabled={!item.destination || isManifest(item.path) || isManifest(item.destination)} onChange={(event) => changeConfig(item.path, event.target.checked)} />Config{item.configOverride != null ? " (manual)" : automaticConfig(item.destination ?? item.path) ? " (auto)" : ""}</label></div>
          </div>)}
        </div>
      </section>
      <label className="block space-y-1 text-xs"><span>Mod exclusions (one glob per line)</span><textarea data-scroll-overlay="mod-exclusions" value={exclusions} disabled={loading} onChange={(event) => setExclusions(event.target.value)} placeholder="plugins/locales/**" className="min-h-20 w-full rounded-lg border border-input bg-card px-3 py-2 text-sm" /></label>
      <div className="flex justify-end"><Button disabled={busy || !data || !id.trim() || !name.trim()} onClick={() => void save()}>{busy ? "Saving..." : "Save changes"}</Button></div>
    </div>
  </Modal>
}
