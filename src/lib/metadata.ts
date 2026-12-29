import type { Dependency } from "./dependencies"
import type { Inspection } from "./imports"
import { automaticConfig } from "./config-files.ts"

export type PreviousMetadata = { dependencies: Dependency[]; exclusions: string[]; destinations?: Array<{ path: string; destination: string | null; configOverride?: boolean | null }> }

function dependencies(values: Dependency[]): string[] {
  return values.map((item) => `${item.id.toLowerCase()}|${(item.range ?? "").replace(/[\s,]+/g, "")}`).sort()
}

export function metadataChanges(inspection: Inspection, previous: PreviousMetadata): string[] {
  const metadata = inspection.metadata
  if (!metadata) return []
  const changes: string[] = []
  if (metadata.dependencies && JSON.stringify(dependencies(metadata.dependencies)) !== JSON.stringify(dependencies(previous.dependencies))) changes.push("dependencies")
  if (metadata.exclusions && JSON.stringify([...metadata.exclusions].sort()) !== JSON.stringify([...previous.exclusions].sort())) changes.push("exclusions")
  if (metadata.destinations && previous.destinations?.some((item) => { const destination = Object.entries(metadata.destinations ?? {}).find(([path]) => path.toLowerCase() === item.path.toLowerCase())?.[1]; return destination && destination !== item.destination })) changes.push("destinations")
  if (metadata.configFiles?.length && inspection.files.some((file) => file.config && previous.destinations && !previous.destinations.some((item) => item.path === file.path && (item.configOverride ?? automaticConfig(item.destination ?? item.path))))) changes.push("configuration files")
  return changes
}
