import type { ImportFile } from "./imports"

export function importDirectories(files: ImportFile[]): string[] {
  const directories = new Set<string>()
  for (const file of files.filter((file) => !file.automatic)) {
    const parts = file.path.split("/")
    for (let index = 1; index < parts.length; index++) directories.add(parts.slice(0, index).join("/"))
  }

  return [...directories].sort((a, b) => a.localeCompare(b))
}

export function visibleImportFile(file: ImportFile, showExcluded: boolean, showAutomatic: boolean, files: Record<string, boolean>, directories: Record<string, boolean>): boolean {
  if (file.automatic && !showAutomatic) return files[file.path] === false || directoryOverride(file.path, directories) === false || Boolean(file.destination)
  return (showExcluded && !file.automatic) || showAutomatic && file.automatic || (!importFileExcluded(file, files, directories) && (!file.optional || files[file.path] === false || directoryOverride(file.path, directories) === false))
}

export function directoryOverride(path: string, overrides: Record<string, boolean>): boolean | undefined {
  const parts = path.split("/")
  for (let index = parts.length - 1; index > 0; index--) {
    const directory = parts.slice(0, index).join("/")
    if (directory in overrides) return overrides[directory]
  }
  return undefined
}

export function importFileExcluded(file: ImportFile, files: Record<string, boolean>, directories: Record<string, boolean>): boolean {
  if (file.path in files) return files[file.path]
  return directoryOverride(file.path, directories) ?? file.autoExcluded
}

export function importDirectoryState(directory: string, files: ImportFile[], fileOverrides: Record<string, boolean>, directoryOverrides: Record<string, boolean>) {
  const descendants = files.filter((file) => file.path.startsWith(`${directory}/`))
  const effective = descendants.map((file) => importFileExcluded(file, fileOverrides, directoryOverrides))
  const automatic = descendants.length > 0 && descendants.every((file) => file.autoExcluded)
  return { automatic, checked: effective.length > 0 && effective.every(Boolean), mixed: effective.some(Boolean) && !effective.every(Boolean), overridden: automatic && effective.some((excluded) => !excluded) }
}

export function setImportDirectory(overrides: Record<string, boolean>, directory: string, excluded: boolean): Record<string, boolean> {
  return { ...Object.fromEntries(Object.entries(overrides).filter(([key]) => !key.startsWith(`${directory}/`))), [directory]: excluded }
}

export function clearImportFiles(overrides: Record<string, boolean>, directory: string): Record<string, boolean> {
  return Object.fromEntries(Object.entries(overrides).filter(([key]) => !key.startsWith(`${directory}/`)))
}
