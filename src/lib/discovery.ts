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

export type DiscoveryFilters = { source: string; category: string; sort: string; hideInstalled?: boolean }
export function discoveryInstalledKey(value: string | null | undefined): string {
  const text = (value ?? "").trim().toLowerCase()
  if (!text) return ""
  const url = /^[\w.-]+\/[\w.-]+$/.test(text) ? `https://github.com/${text}` : text
  return url.replace(/\/+$/, "")
}
export function discoveryInstalled(mod: DiscoveryMod, installed: Record<string, { version: string }>): boolean {
  return Boolean(mod.installedId || mod.installedStatus || [mod.url, ...(mod.urls ?? []), mod.repository].some((value) => Boolean(installed[discoveryInstalledKey(value)])))
}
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
  const status = (mod: DiscoveryMod) => mod.installedStatus === "enabled" ? 2 : discoveryInstalled(mod, installed) ? 1 : 0
  return mods.filter((mod) => !mod.linuxOnly && (!filters.hideInstalled || !discoveryInstalled(mod, installed)) && (!filters.source || mod.source === filters.source) && (!filters.category || normalized(discoveryCategory(mod.category)) === normalized(filters.category))).sort((left, right) => {
    if (filters.sort === "source") return 0
    if (filters.sort === "popular") return (right.downloads ?? 0) - (left.downloads ?? 0) || left.name.localeCompare(right.name)
    if (filters.sort === "added") return (right.added ?? "").localeCompare(left.added ?? "") || left.name.localeCompare(right.name)
    if (filters.sort === "updated") return (right.updated ?? "").localeCompare(left.updated ?? "") || left.name.localeCompare(right.name)
    if (filters.sort === "status") return status(right) - status(left) || left.name.localeCompare(right.name)
    return left.name.localeCompare(right.name)
  })
}

export async function discoveryPage(page: number, filters: DiscoveryFilters, installed: Record<string, { version: string }>, load: (page: number) => Promise<DiscoveryResult>): Promise<DiscoveryResult> {
  type RawPage = { page: number; mods: DiscoveryMod[]; errors: string[]; more: boolean; consumed?: boolean }
  const seen = new Set<string>()
  const identity = (mod: DiscoveryMod) => mod.id || mod.url || mod.name
  const read = async (page: number): Promise<RawPage> => {
    const raw = await load(page)
    const ids = new Set<string>()
    const mods = filterDiscovery(raw.mods, { ...filters, sort: "source" }, installed).filter((mod) => {
      const id = identity(mod)
      if (seen.has(id) || ids.has(id)) return false
      ids.add(id)
      return true
    })
    return { page, mods, errors: raw.errors, more: Boolean(raw.hasMore) }
  }
  let cursor = 1
  let carry: RawPage | undefined
  let output: DiscoveryResult = { mods: [], errors: [], hasMore: false }
  for (let index = 1; index <= page; index++) {
    let current = carry ?? await read(cursor)
    carry = undefined
    const errors = new Set(current.errors)
    while (!current.mods.length && current.consumed && current.more && current.page < 100) {
      current = await read(current.page + 1)
      current.errors.forEach((error) => errors.add(error))
    }
    if (current.mods.length % 2 && current.more) {
      let next = current.page
      current.mods.forEach((mod) => seen.add(identity(mod)))
      while (next < 100) {
        const look = await read(++next)
        look.errors.forEach((error) => errors.add(error))
        if (look.mods.length) {
          current.mods.push(look.mods.shift()!)
          carry = { ...look, consumed: true }
          break
        }
        if (!look.more) break
      }
    }
    current.mods.forEach((mod) => seen.add(identity(mod)))
    cursor = carry?.page ?? current.page + 1
    if (carry) cursor = carry.page
    output = { mods: current.mods, errors: [...errors], hasMore: Boolean(carry ? carry.mods.length || carry.more : current.more && current.page < 100) }
    if (current.mods.length % 2 && !carry) output.hasMore = false
    if (!output.hasMore && index < page) return { mods: [], errors: output.errors, hasMore: false }
  }
  return output
}
