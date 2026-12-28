import type { DependencyWarning } from "./dependencies"
import type { UpdateResult } from "./github"
import type { CatalogMod, FolderUpdate } from "./imports"

export type LibraryFilter = "all" | "updates" | "staged" | "enabled" | "disabled" | "issues"
export const libraryFilters: Array<{ value: LibraryFilter; label: string }> = [
  { value: "all", label: "All" },
  { value: "updates", label: "Updates" },
  { value: "staged", label: "Staged" },
  { value: "enabled", label: "Enabled" },
  { value: "disabled", label: "Disabled" },
  { value: "issues", label: "Issues" },
]

export function matchesLibraryFilter(mod: CatalogMod, filter: LibraryFilter, updates: Record<string, UpdateResult>, folders: Record<string, FolderUpdate>, dependencies: Record<string, DependencyWarning[]>, verification: Record<string, string[]>, conflicts: Record<string, boolean> = {}): boolean {
  if (filter === "all") return true
  if (filter === "staged" || filter === "enabled" || filter === "disabled") return mod.status === filter
  if (filter === "updates") {
    const folder = folders[mod.id]
    return mod.status !== "disabled" && (["newer", "manual"].includes(updates[mod.id]?.comparison ?? "") || Boolean(folder && !folder.error && (folder.changed.length || folder.added.length || folder.removed.length)))
  }
  if (filter === "issues") return Boolean(conflicts[mod.id] || dependencies[mod.id]?.length || (mod.status === "enabled" && verification[mod.id]?.length) || (mod.status !== "disabled" && folders[mod.id]?.error))
  return false
}
