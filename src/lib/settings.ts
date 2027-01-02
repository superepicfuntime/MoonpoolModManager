import { invoke } from "@tauri-apps/api/core"
import { beginCriticalOperation, isCriticalCommand } from "./critical-operations.ts"

export type Settings = {
  stagingPath: string | null
  gamePath: string | null
}

function commandError(error: unknown): Error {
  if (typeof error === "string") return new Error(error)
  if (typeof error === "object" && error !== null && "message" in error && typeof error.message === "string") {
    return new Error(error.message)
  }
  return new Error("The application could not complete this operation.")
}

export async function command<T>(name: string, args?: Record<string, unknown>): Promise<T> {
  const finish = isCriticalCommand(name) ? beginCriticalOperation() : null
  try {
    return await invoke<T>(name, args)
  } catch (error) {
    throw commandError(error)
  } finally {
    finish?.()
  }
}

export function getSettings(): Promise<Settings> {
  return command<Settings>("get_settings")
}

export function openLogs(): Promise<void> { return command<void>("open_logs") }
export function importCompat(path:string):Promise<string> { return command("import_compat",{path}) }
export function compatFolder():Promise<string> { return command("compat_folder") }

export function getSetupAttention(): Promise<boolean> { return command<boolean>("get_setup_attention") }

export function saveSettings(settings: Settings): Promise<Settings> {
  return command<Settings>("save_settings", { settings })
}

export type DeploymentStrategy = "auto" | "hard_link" | "copy" | "symlink"
export function getStrategy(): Promise<DeploymentStrategy> { return command<DeploymentStrategy>("get_strategy") }
export function setStrategy(strategy: DeploymentStrategy): Promise<DeploymentStrategy> { return command<DeploymentStrategy>("set_strategy", { strategy }) }

export type GameLaunchSettings = { target: string | null; arguments: string }
export type GameLaunch = GameLaunchSettings & { configuredTarget: string | null; detected: boolean; available: boolean; running: boolean; launching: boolean; deploying: boolean; critical: boolean; error: string | null }
export type DeploymentProfile = { id: number; name: string; gamePath: string | null; runner: string | null; configuredRunner: string | null; active: boolean; modCount: number }
export type ProfileInput = { name: string; gamePath: string | null; runner?: string | null }
export function getProfiles(): Promise<DeploymentProfile[]> { return command<DeploymentProfile[]>("get_profiles") }
export function saveProfile(id: number | null, input: ProfileInput): Promise<DeploymentProfile> { return command<DeploymentProfile>("save_profile", { id, input }) }
export function removeProfile(id: number): Promise<void> { return command<void>("remove_profile", { id }) }
export function switchProfile(id: number, confirm: boolean): Promise<string[]> { return command<string[]>("switch_profile", { id, confirm }) }
export function getGameLaunch(): Promise<GameLaunch> { return command<GameLaunch>("get_game_launch") }
export function saveGameLaunch(settings: GameLaunchSettings): Promise<GameLaunch> { return command<GameLaunch>("save_game_launch", { settings }) }
export function launchGame(): Promise<void> { return command<void>("launch_game") }

export function exportConfiguration(path: string): Promise<void> { return command<void>("export_configuration", { path }) }
export function importConfiguration(path: string, confirm: boolean): Promise<{ applied: number; missing: string[]; deploymentPending?: string[] }> { return command<{ applied: number; missing: string[]; deploymentPending?: string[] }>("import_configuration", { path, confirm }) }
export function exportCatalog(path: string): Promise<void> { return command<void>("export_catalog", { path }) }
export function importCatalog(path: string, confirm: boolean): Promise<void> { return command<void>("import_catalog", { path, confirm }) }
export type ModListItem = { id: string; name: string; version: string; source: string | null; status?: string | null }
export function exportModList(path: string): Promise<void> { return command("export_mod_list", { path }) }
export function importModList(path: string): Promise<ModListItem[]> { return command("import_mod_list", { path }) }
