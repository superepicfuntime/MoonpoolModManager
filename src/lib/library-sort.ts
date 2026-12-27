import type { CatalogMod } from "./imports"
import type { UpdateResult } from "./github"

export type LibrarySort = "default" | "name" | "date-newest" | "date-oldest" | "updates" | "source"
export const librarySorts: Array<{ value: LibrarySort; label: string }> = [
  { value: "default", label: "Default" },
  { value: "name", label: "Name (A–Z)" },
  { value: "date-newest", label: "Date Added (Newest)" },
  { value: "date-oldest", label: "Date Added (Oldest)" },
  { value: "updates", label: "Update Status" },
  { value: "source", label: "Source" },
]

export function librarySort(value: string | null): LibrarySort {
  return librarySorts.some((sort) => sort.value === value) ? value as LibrarySort : "default"
}

function updateRank(mod: CatalogMod, updates: Record<string, UpdateResult>): number {
  const comparison = updates[mod.id]?.comparison
  if (mod.status !== "disabled" && (comparison === "newer" || comparison === "manual")) return 0
  if (comparison === "same" || comparison === "older") return 1
  return mod.repository ? 2 : 3
}

function defaultRank(mod: CatalogMod, updates: Record<string, UpdateResult>): number {
  if (mod.status === "disabled") return 3
  if (updateRank(mod, updates) === 0) return 0
  if (mod.status === "staged") return 1
  return 2
}

export function sortLibraryMods(mods: CatalogMod[], sort: LibrarySort, updates: Record<string, UpdateResult>, source: (mod: CatalogMod) => string, folderChanges: Record<string, unknown> = {}): CatalogMod[] {
  const name = (a: CatalogMod, b: CatalogMod) => a.name.localeCompare(b.name, undefined, { sensitivity: "base" }) || a.id.localeCompare(b.id)
  return [...mods].sort((a, b) => {
    if (sort === "default") {
      const rank = (folderChanges[a.id] && a.status !== "disabled" ? 0 : defaultRank(a, updates)) - (folderChanges[b.id] && b.status !== "disabled" ? 0 : defaultRank(b, updates))
      if (rank) return rank
    }
    if (sort === "updates") {
      const rank = updateRank(a, updates) - updateRank(b, updates)
      if (rank) return rank
    }
    if (sort === "date-newest" || sort === "date-oldest") {
      const date = (a.addedAt ?? "").localeCompare(b.addedAt ?? "")
      if (date) return sort === "date-newest" ? -date : date
    }
    if (sort === "source") {
      const sourceOrder = source(a).localeCompare(source(b), undefined, { sensitivity: "base" })
      if (sourceOrder) return sourceOrder
    }
    return name(a, b)
  })
}
