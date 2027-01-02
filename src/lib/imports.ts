import { command } from "@/lib/settings"
import type { Dependency } from "@/lib/dependencies"

export type SourceKind = "archive" | "folder" | "standalone"

export type ImportFile = {
  path: string
  destination: string | null
  suggestedDestination: string | null
  size: number
  sha256: string
  metadata: boolean
  optional: boolean
  autoExcluded: boolean
  automatic?: boolean
  exclusionReason: string | null
  config?: boolean
}

export type ModMetadata = { dependencies?: Dependency[]; exclusions?: string[]; configFiles?: string[]; destinations?: Record<string, string> }

export type Inspection = {
  token: string
  source: SourceKind
  originalName: string
  sourcePath: string
  id: string | null
  name: string | null
  version: string | null
  files: ImportFile[]
  dependencies: Dependency[]
  loader: boolean
  metadata?: ModMetadata | null
  metadataWarnings?: string[]
  compatOptions?: Array<{id:string;name:string;description:string;default:boolean;files:string[];destinations:Record<string,string>}>
}

export type CatalogMod = {
  id: string
  name: string
  version: string
  source: string
  status: string
  repository: string | null
  sourceUrl: string | null
  addedAt: string
  loader: boolean
  settingsAvailable?: boolean | null
  newConfigDefaults?: boolean
}

export type FolderUpdate = { path: string; version?: string | null; changed: string[]; added: string[]; removed: string[]; suggestedVersion: string | null; error: string | null }
export function getFolderUpdates(): Promise<Record<string, FolderUpdate>> {
  return command<Record<string, FolderUpdate>>("folder_updates")
}
export function folderHasChanges(update: FolderUpdate | undefined, version?: string): boolean {
  return Boolean(update && !update.error && (!version || !update.version || update.version === version) && (update.changed.length || update.added.length || update.removed.length))
}

export type StageRequest = {
  token: string
  id: string
  name: string
  version: string
  destinations: Array<{ path: string; destination: string | null; exclude: boolean; configOverride?: boolean | null }>
  dependencies: Dependency[]
  exclusions?: string[]
  sourceUrl?: string | null
}

export type ImportDecision = { destination: string | null; exclude: boolean; configOverride?: boolean | null }

export function compatMatch(pattern:string,path:string):boolean {
  const normalized=(value:string)=>value.replace(/\\/g,"/").toLowerCase()
  const glob=normalized(pattern).split("/").filter(Boolean)
  const parts=normalized(path).split("/").filter(Boolean)
  const match=(i:number,j:number):boolean=>{
    if(i===glob.length)return j===parts.length
    if(glob[i]==="**")return match(i+1,j)||j<parts.length&&match(i,j+1)
    if(j===parts.length)return false
    const expression=glob[i].split("*").map((part)=>part.replace(/[.*+?^${}()|[\]\\]/g,"\\$&")).join(".*")
    return new RegExp(`^${expression}$`).test(parts[j])&&match(i+1,j+1)
  }
  return match(0,0)
}
export function getImportDecisions(modId: string, paths: string[]): Promise<Record<string, ImportDecision>> {
  return command<Record<string, ImportDecision>>("get_import_decisions", { modId, paths })
}

export function inspectImport(path: string, source: SourceKind): Promise<Inspection> {
  return command<Inspection>("inspect_import", { path, source })
}

export function classifyImportPath(path: string): Promise<SourceKind> { return command<SourceKind>("classify_import_path", { path }) }

export function inspectLoader(path: string): Promise<Inspection> {
  return command<Inspection>("inspect_loader", { path })
}

export function stageImport(request: StageRequest): Promise<CatalogMod> {
  return command<CatalogMod>("stage_import", { request })
}

export function discardImport(token: string): Promise<void> {
  return command<void>("discard_import", { token })
}

export function modIdConflict(id: string, mods: CatalogMod[], ignore?: string): CatalogMod | undefined {
  const normalized = id.trim().toLowerCase()
  return normalized ? mods.find((mod) => mod.id.toLowerCase() === normalized && mod.id.toLowerCase() !== ignore?.toLowerCase()) : undefined
}

let modLists: { normal?: Promise<CatalogMod[]>; refresh?: Promise<CatalogMod[]> } = {}
export function listMods(refresh = false): Promise<CatalogMod[]> {
  const key = refresh ? "refresh" : "normal"
  if (modLists[key]) return modLists[key]
  const request = command<CatalogMod[]>("list_mods", refresh ? { refresh: true } : undefined).finally(() => {
    if (modLists[key] === request) delete modLists[key]
  })
  modLists[key] = request
  return request
}

export function openModFolder(modId: string, version: string, source = false): Promise<void> {
  return command<void>("open_mod_folder", { modId, version, source })
}

export function editMod(modId: string, id: string, name: string): Promise<void> {
  return command<void>("edit_mod", { modId, id, name })
}

export type DeploymentDestination = { path: string; destination: string | null; configOverride?: boolean | null; automatic?: boolean }
export type ModEditData = { versions: Array<{ version: string; status: string; importedAt: string }>; dependencies: Record<string, Dependency[]>; exclusions: string[]; strategy: string | null; destinations: Record<string, DeploymentDestination[]>; folderPath?: string | null }
export type ModEdit = { modId: string; id: string; name: string; repository: string | null; sourceUrl: string | null; dependencies: Record<string, Dependency[]>; exclusions: string[]; strategy?: string | null; destinations?: Record<string, DeploymentDestination[]>; folderPath?: string | null }

export function getModEditData(modId: string): Promise<ModEditData> {
  return command<ModEditData>("mod_edit_data", { modId })
}

export function saveModEdit(edit: ModEdit): Promise<void> {
  return command<void>("save_mod_edit", { edit })
}

export function setModSourceUrl(modId: string, url: string | null): Promise<string | null> {
  return command<string | null>("set_mod_source_url", { modId, url })
}

export function statusLabel(status: string): string {
  return status === "enabled" ? "Deployed" : status === "disabled" ? "Disabled" : "Staged"
}

export function removeMod(modId: string, confirm: boolean, keepEdits = false): Promise<void> {
  return command<void>("remove_mod", { modId, confirm, keepEdits })
}
