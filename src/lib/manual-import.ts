import { cleanRepositoryInput, isWebSource } from "./github.ts"
import type { CatalogMod, Inspection } from "./imports"

type Source = { url?: string; repository?: string | null }

function sourceKey(value: string | null | undefined): string {
  if (!value) return ""
  const cleaned = cleanRepositoryInput(value.trim()).replace(/\/+$/, "").toLowerCase()
  if (!isWebSource(cleaned)) return cleaned
  const url = new URL(cleaned)
  return `${url.origin}${url.pathname.replace(/\/+$/, "")}`
}

function nameKey(value: string | null | undefined): string {
  return (value ?? "").toLowerCase().replace(/[^a-z0-9]/g, "")
}

export function manualImportMod(inspection: Inspection, mods: CatalogMod[], source?: Source): CatalogMod | undefined {
  const keys = [source?.repository, source?.url].map(sourceKey).filter(Boolean)
  const bySource = keys.length ? mods.filter((mod) => [mod.repository, mod.sourceUrl].map(sourceKey).some((key) => key && keys.includes(key))) : []
  if (bySource.length === 1) return bySource[0]
  const id = inspection.id?.toLowerCase()
  const byId = id ? mods.find((mod) => mod.id.toLowerCase() === id) : undefined
  if (byId) return byId
  const name = nameKey(inspection.name)
  const byName = name ? mods.filter((mod) => nameKey(mod.name) === name) : []
  return byName.length === 1 ? byName[0] : undefined
}
