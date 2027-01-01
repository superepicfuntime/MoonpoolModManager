import { command } from "@/lib/settings"

export type ModSettingFile = { path: string; destination: string; exists: boolean; editable: boolean; defaultAvailable: boolean; mergeSupported?: boolean; mergeAvailable?: boolean; newSettingsAvailable?: boolean; mergeIssue?: string | null; content: string | null; defaultContent: string | null; hash: string | null; issue: string | null }
export type ModSettingDiffLine = { kind: "context" | "added" | "removed"; text: string; oldLine: number | null; newLine: number | null }
export type ModSettingValue = { section: string | null; key: string; value: string }
export type ModSettingPreview = { lines: ModSettingDiffLine[]; additions: number; removals: number; newSettings?: ModSettingValue[] | null }
export type ModSettingBackup = { id: string; version: string; createdAt: number; size: number; hash: string }

export function getModSettings(modId: string, version: string): Promise<ModSettingFile[]> {
  return command("mod_settings", { modId, version })
}

export function getPreferredModSetting(modId: string): Promise<string | null> { return command("preferred_mod_setting", { modId }) }
export function setPreferredModSetting(modId: string, path: string | null): Promise<void> { return command("set_preferred_mod_setting", { modId, path }) }
export function getAutoMergeModSettings(modId: string): Promise<boolean> { return command("auto_merge_mod_settings", { modId }) }
export function setAutoMergeModSettings(modId: string, enabled: boolean): Promise<void> { return command("set_auto_merge_mod_settings", { modId, enabled }) }

export function saveModSetting(modId: string, version: string, path: string, content: string, expectedHash: string | null): Promise<ModSettingFile> {
  return command("save_mod_setting", { save: { modId, version, path, content, expectedHash } })
}

export function resetModSetting(modId: string, version: string, path: string, expectedHash: string | null, confirm: boolean): Promise<ModSettingFile> {
  return command("reset_mod_setting", { reset: { modId, version, path, expectedHash, confirm } })
}

export function mergeModSetting(modId: string, version: string, path: string, expectedHash: string | null, confirm: boolean): Promise<ModSettingFile> {
  return command("merge_mod_setting", { merge: { modId, version, path, expectedHash, confirm } })
}

export function previewModSettingMerge(modId: string, version: string, path: string, expectedHash: string | null): Promise<ModSettingPreview> {
  return command("preview_mod_setting_merge", { modId, version, path, expectedHash })
}

export function getModSettingBackups(modId: string, version: string, path: string): Promise<ModSettingBackup[]> {
  return command("mod_setting_backups", { modId, version, path })
}

export function previewModSettingBackup(modId: string, version: string, path: string, backupId: string, expectedHash: string | null): Promise<ModSettingPreview> {
  return command("preview_mod_setting_backup", { request: { modId, version, path, backupId, expectedHash, confirm: false } })
}

export function restoreModSettingBackup(modId: string, version: string, path: string, backupId: string, expectedHash: string | null, confirm: boolean): Promise<ModSettingFile> {
  return command("restore_mod_setting_backup", { request: { modId, version, path, backupId, expectedHash, confirm } })
}
