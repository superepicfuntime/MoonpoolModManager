const commands = new Set([
  "apply_deployment", "disable_mod", "remove_mod", "remove_version",
  "cleanup_old_versions", "rollback_mods", "switch_profile", "stage_import",
  "reset_staging", "save_mod_setting", "reset_mod_setting", "merge_mod_setting",
  "restore_mod_setting_backup", "save_mod_edit", "edit_mod", "set_dependencies",
  "set_exclusions", "set_repository", "set_mod_source_url", "save_settings",
  "save_game_launch", "set_strategy", "save_profile", "remove_profile", "import_configuration",
  "import_catalog",
])

let active = 0
const listeners = new Set<(active: boolean) => void>()

export function isCriticalCommand(name: string): boolean { return commands.has(name) }

export function isCriticalOperationActive(): boolean { return active > 0 }

export function subscribeCriticalOperations(listener: (active: boolean) => void): () => void {
  listeners.add(listener)
  listener(active > 0)
  return () => { listeners.delete(listener) }
}

export function beginCriticalOperation(): () => void {
  active++
  if (active === 1) for (const listener of listeners) listener(true)
  let finished = false
  return () => {
    if (finished) return
    finished = true
    active--
    if (!active) for (const listener of listeners) listener(false)
  }
}
