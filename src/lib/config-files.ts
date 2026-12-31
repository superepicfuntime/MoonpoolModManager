export function isManifest(path: string): boolean {
  const parts = path.replace(/\\/g, "/").split("/")
  const name = parts[parts.length - 1]?.toLowerCase() ?? ""
  return ["vmod.json", "mod.json", "vise.mod.json", "mods.json", "vise-bundle.json"].includes(name) || name.startsWith("manifest.")
}

export function isViseRuntimeData(path: string): boolean {
  const parts = path.replace(/\\/g, "/").toLowerCase().split("/")
  return (parts[0] === "scripts" && parts[1] === ".data") || (parts[0] === "bin" && parts[1] === "scripts" && parts[2] === ".data")
}

export function automaticConfig(path: string): boolean {
  const parts = path.replace(/\\/g, "/").toLowerCase().split("/")
  if (isViseRuntimeData(path) || isManifest(path) || parts.some((part) => ["profiles", "locales", "localization", "translations", "i18n"].includes(part))) return false
  const name = parts[parts.length - 1] ?? ""
  if ([".ini", ".cfg", ".conf", ".config", ".toml", ".yaml", ".yml"].some((extension) => name.endsWith(extension))) return true
  const named = ["config", "setting", "preference"].some((word) => name.includes(word))
  if (name.endsWith(".txt")) return named && !parts.some((part) => ["docs", "examples", "documentation"].includes(part)) && !["readme", "changelog", "license", "example", "sample", "template"].some((word) => name.includes(word))
  if (name.endsWith(".xml")) return name.includes("config") || name.includes("setting") || parts.some((part) => ["config", "settings"].includes(part))
  if (name.endsWith(".json")) return named || parts.some((part) => ["config", "settings"].includes(part))
  return false
}

export function configFile(path: string, override?: boolean | null): boolean {
  return !isViseRuntimeData(path) && (override ?? automaticConfig(path))
}
