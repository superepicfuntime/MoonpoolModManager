import { command } from "@/lib/settings"

export type HistoryItem = {
  id: number
  modId: string | null
  modName?: string | null
  action: string
  detail: string
  createdAt: string
}

export type DashboardSummary = { mods: number; enabled: number; recent: HistoryItem[]; snapshot: string[] }
export type VersionInfo = { version: string; status: string; importedAt: string; sizeBytes?: number }
export type RollbackCandidate = { modId: string; name: string; current: string; previous: string }
export type RollbackResult = { applied: string[]; failures: string[] }
export type CleanupUsage = { totalBytes: number; currentBytes: number; oldBytes: number; versions: Array<{ modId: string; name: string; version: string; sizeBytes: number }> }

export function getCleanupUsage(): Promise<CleanupUsage> { return command<CleanupUsage>("cleanup_usage") }
export function cleanupOldVersions(confirm: boolean): Promise<string[]> { return command<string[]>("cleanup_old_versions", { confirm }) }
export function cleanupSignificant(usage: CleanupUsage): boolean { return usage.oldBytes >= 1024 ** 3 || (usage.oldBytes >= 100 * 1024 ** 2 && usage.oldBytes >= usage.totalBytes * 0.5) }

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  const units = ["KB", "MB", "GB", "TB"]
  let value = bytes / 1024
  let index = 0
  while (value >= 1024 && index < units.length - 1) { value /= 1024; index++ }
  return `${value.toLocaleString(undefined, { maximumFractionDigits: 1 })} ${units[index]}`
}
export type ErrorHistoryItem = { id: number; modId: string | null; source: string; message: string; createdAt: string; lastSeenAt: string; occurrences: number; minor?: boolean }

export function getHistory(modId: string | null = null): Promise<HistoryItem[]> {
  return command<HistoryItem[]>("get_history", { modId })
}

export function getErrors(): Promise<ErrorHistoryItem[]> {
  return command<ErrorHistoryItem[]>("get_errors")
}

export function recordError(source: string, message: string, modId?: string, minor = false): Promise<void> {
  return command<void>("record_error", { source, message, modId: modId ?? null, minor })
}

export function clearErrors(): Promise<void> {
  return command<void>("clear_errors")
}

export function clearError(id:number): Promise<void> { return command<void>("clear_error",{id}) }

export function getDashboard(): Promise<DashboardSummary> {
  return command<DashboardSummary>("get_dashboard")
}

export function getVersions(modId: string): Promise<VersionInfo[]> {
  return command<VersionInfo[]>("get_versions", { modId })
}

export function getRollbackCandidates(modId?: string): Promise<RollbackCandidate[]> { return command("rollback_candidates", { modId: modId ?? null }) }
export function rollbackMods(modId: string | null, confirm: boolean): Promise<RollbackResult> { return command("rollback_mods", { modId, confirm }) }

export function removeVersion(modId: string, version: string, confirm: boolean): Promise<void> {
  return command<void>("remove_version", { modId, version, confirm })
}

export function actionLabel(action: string): string {
  return ({ settings_saved: "Settings saved", mod_staged: "Mod staged", mod_enabled: "Mod deployed", mod_disabled: "Mod disabled", mod_rolled_back: "Version rolled back", mod_removed: "Mod removed", version_removed: "Version removed", repository_linked: "Repository linked", update_checked: "Update checked" } as Record<string, string>)[action] ?? (action.charAt(0).toUpperCase() + action.slice(1)).replace(/_/g, " ")
}

export function modActionLabel(item: HistoryItem): string | null {
  const actions: Record<string, string> = { mod_staged: "staged", mod_enabled: "deployed", mod_disabled: "disabled", mod_rolled_back: "rolled back", mod_removed: "removed" }
  const name = item.modName || item.modId
  return name && actions[item.action] ? `${name} ${actions[item.action]}` : null
}

export function historyTime(value: string): string {
  return new Date(value).toLocaleString()
}
