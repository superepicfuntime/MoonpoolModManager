import { command } from "@/lib/settings"

export type ModSettingFile = { path: string; destination: string; exists: boolean; editable: boolean; defaultAvailable: boolean; mergeSupported?: boolean; mergeAvailable?: boolean; content: string | null; defaultContent: string | null; hash: string | null; issue: string | null }

export function getModSettings(modId: string, version: string): Promise<ModSettingFile[]> {
  return command("mod_settings", { modId, version })
}

export function saveModSetting(modId: string, version: string, path: string, content: string, expectedHash: string | null): Promise<ModSettingFile> {
  return command("save_mod_setting", { save: { modId, version, path, content, expectedHash } })
}

export function resetModSetting(modId: string, version: string, path: string, expectedHash: string | null, confirm: boolean): Promise<ModSettingFile> {
  return command("reset_mod_setting", { reset: { modId, version, path, expectedHash, confirm } })
}

export function mergeModSetting(modId: string, version: string, path: string, expectedHash: string | null, confirm: boolean): Promise<ModSettingFile> {
  return command("merge_mod_setting", { merge: { modId, version, path, expectedHash, confirm } })
}
