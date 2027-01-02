import { command } from "./settings.ts"
import type { Dependency } from "./dependencies"

export type DiscoveryMod = { id: string; name: string; summary: string; source: string; url: string; version: string | null; category: string | null; added?: string | null; updated?: string | null; downloads?: number | null; thumbnail?: string | null; repository?: string | null; sources?: string[]; urls?: string[]; installedId?: string | null; installedVersion?: string | null; installedStatus?: string | null; runners?: string[]; linuxOnly?: boolean; dependencies?: Dependency[] }
export type DiscoveryResult = { mods: DiscoveryMod[]; errors: string[]; hasMore?: boolean }

export function discoverMods(query: string, page = 1, source = ""): Promise<DiscoveryResult> { return command<DiscoveryResult>("discover_mods", { query, page, source }) }

export function discoveryBrowserUrl(mod: DiscoveryMod): string {
  const candidates = [mod.url, ...(mod.urls ?? [])]
  const host = (value: string) => { try { return new URL(value).hostname.replace(/^www\./, "") } catch { return "" } }
  if (mod.repository) {
    if (mod.repository.includes("://")) return mod.repository
    if (!mod.repository.includes("+") && mod.repository.split("/").length === 2) return `https://github.com/${mod.repository}`
  }
  for (const domain of ["github.com", "gitlab.com", "codeberg.org", "git.gtahub.st", "gitea.com", "vise.website", "gta6mods.site", "gta6-mods.io", "gta6-mods.fr"]) {
    const found = candidates.find((value) => host(value) === domain)
    if (found) return found
  }
  return mod.url
}

export function discoveryRequirements(mod: DiscoveryMod): Dependency[] {
  return (mod.dependencies ?? []).filter((item) => !["vise","vicehook","vice-hook"].includes(item.id.toLowerCase()))
}

export type DiscoveryFilters = { source: string; category: string; sort: string }
export function discoveryCategory(value: string | null | undefined): string {
  const text = (value ?? "").toLowerCase()
  if (["script","scripts","luau"].includes(text)) return "Scripts"
  if (["plugin","plugins","asi"].includes(text)) return "Plugins"
  if (["vehicle","vehicles","cars","car","driving"].includes(text)) return "Vehicles"
  if (["texture","textures","graphics","visuals"].includes(text)) return "Textures"
  if (["tool","tools","utilities","utility"].includes(text)) return "Tools"
  if (["ui","interface","menus","menu"].includes(text)) return "Interface"
  if (["gameplay","game play","gameplay changes"].includes(text)) return "Gameplay"
  if (["tuning","tunes"].includes(text)) return "Tuning"
  if (["preset","presets"].includes(text)) return "Presets"
  if (["character","characters"].includes(text)) return "Characters"
  if (["audio","sound","sounds"].includes(text)) return "Audio"
  if (["weapon","weapons"].includes(text)) return "Weapons"
  if (["map","maps"].includes(text)) return "Maps"
  if (["misc","miscellaneous"].includes(text)) return "Other"
  return value || "Other"
}
export function filterDiscovery(mods: DiscoveryMod[], filters: DiscoveryFilters, installed: Record<string, { version: string }>): DiscoveryMod[] {
  const normalized = (value: string | null | undefined) => (value ?? "").toLowerCase()
  const status = (mod: DiscoveryMod) => {
    return mod.installedStatus === "enabled" ? 2 : mod.installedId || installed[mod.url.toLowerCase()] ? 1 : 0
  }
  return mods.filter((mod) => !mod.linuxOnly && (!filters.source || mod.source === filters.source) && (!filters.category || normalized(discoveryCategory(mod.category)) === normalized(filters.category))).sort((left, right) => {
    if (filters.sort === "source") return 0
    if (filters.sort === "popular") return (right.downloads ?? 0) - (left.downloads ?? 0) || left.name.localeCompare(right.name)
    if (filters.sort === "added") return (right.added ?? "").localeCompare(left.added ?? "") || left.name.localeCompare(right.name)
    if (filters.sort === "updated") return (right.updated ?? "").localeCompare(left.updated ?? "") || left.name.localeCompare(right.name)
    if (filters.sort === "status") return status(right) - status(left) || left.name.localeCompare(right.name)
    return left.name.localeCompare(right.name)
  })
}
