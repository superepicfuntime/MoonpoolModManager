import { command } from "@/lib/settings"

export type AppUpdate = { version: string; url: string; asset: { id: number; name: string; size: number }; checksums: { id: number; name: string; size: number } }

export function checkAppUpdate(): Promise<AppUpdate | null> { return command("check_app_update") }
export function downloadAppUpdate(update: AppUpdate): Promise<void> { return command("download_app_update", { update }) }
export function installAppUpdate(version: string): Promise<void> { return command("install_app_update", { version }) }
export function getAppUpdateError(): Promise<string | null> { return command("get_app_update_error") }
