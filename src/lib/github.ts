import { command } from "./settings.ts"

export type ReleaseAsset = { id: number; name: string; url: string; size: number; supported: boolean; reason: string | null }
export type Release = { tag: string; name: string; url: string; assets: ReleaseAsset[]; prerelease?: boolean; repository?: string | null; runners?: string[]; linuxOnly?: boolean }
export type UpdateResult = { repository: string; release: Release | null; comparison: string }
export type UpdateCheck = { checkedAt: string; error: string | null }
export type GithubAuthStatus = { available: boolean; authenticated: boolean; login: string | null; source: string | null }
export const unsupportedUpdateMessage = "This source does not publish a version; check it manually."
export function unsupportedUpdate(message: string): boolean {
  const text=message.toLowerCase()
  return text===unsupportedUpdateMessage.toLowerCase() || text.includes("does not list a mod version") || text.includes("automatic update checking is not supported") || text.includes("browser interaction") || text.includes("cloudflare") || text.includes("just a moment") || text.includes("requires sign-in") || text.includes("requires browser") || text.includes("429") || text.includes("403") || text.includes("503") || text.includes("rate limit") || text.includes("too many requests") || text.includes("mod website did not return html")
}
export function githubAuthStatus(): Promise<GithubAuthStatus> { return command<GithubAuthStatus>("github_auth_status") }
export function githubLogin(): Promise<GithubAuthStatus> { return command<GithubAuthStatus>("github_auth_login") }
export function githubLogout(): Promise<GithubAuthStatus> { return command<GithubAuthStatus>("github_auth_logout") }

export function setRepository(modId: string, repository: string | null): Promise<string | null> {
  return command<string | null>("set_repository", { modId, repository })
}

export function checkRepository(repository: string): Promise<Release | null> {
  return command<Release | null>("check_repository", { repository })
}

export function checkModUpdates(modId: string): Promise<UpdateResult> {
  return command<UpdateResult>("check_mod_updates", { modId })
}

export function listModReleases(modId: string, includePrereleases = false): Promise<Release[]> {
  return command<Release[]>("list_mod_releases", { modId, includePrereleases })
}

export function getCachedUpdates(): Promise<Record<string, UpdateResult>> {
  return command<Record<string, UpdateResult>>("get_cached_updates")
}

export function getUpdateChecks(): Promise<Record<string, UpdateCheck>> { return command<Record<string, UpdateCheck>>("get_update_checks") }

export function updateCheckLabel(check: UpdateCheck | undefined): string {
  if (!check) return "Never checked"
  const date = new Date(check.checkedAt)
  return `Last checked: ${Number.isNaN(date.getTime()) ? check.checkedAt : date.toLocaleString()}`
}

export function shortUpdateCheckLabel(check: UpdateCheck | undefined): string {
  if (!check) return "Never checked"
  const date = new Date(check.checkedAt)
  if (Number.isNaN(date.getTime())) return `Last checked: ${check.checkedAt}`
  const today = new Date()
  const sameDay = date.toDateString() === today.toDateString()
  return `Last checked: ${sameDay ? date.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" }) : date.toLocaleString([], { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" })}`
}

export function downloadGithub(repository: string, assetId: number, filename: string): Promise<string> {
  return command<string>("download_git", { repository, assetId, filename })
}

export function cleanRepositoryInput(value: string): string {
  const trimmed = value.trim()
  try {
    const url = new URL(trimmed.includes("://") ? trimmed : `https://${trimmed}`)
    if (url.protocol !== "https:" || !["github.com", "www.github.com"].includes(url.hostname) || url.username || url.password) return trimmed
    const parts = url.pathname.split("/").filter(Boolean)
    if (parts.length < 2) return trimmed
    if (parts.length > 2 && !["releases", "issues", "pulls", "actions", "wiki", "tree", "blob", "commit", "commits", "compare", "tags", "discussions", "projects", "security"].includes(parts[2])) return trimmed
    return `${parts[0]}/${parts[1].replace(/\.git$/, "")}`
  } catch { return trimmed }
}

export function repositoryFromSource(value: string): string | null {
  const text=value.trim()
  try {
    const url=new URL(text)
    if (url.protocol!=="https:" || url.username || url.password) return null
    const host=url.hostname.toLowerCase()
    if (!["github.com","www.github.com","gitlab.com","codeberg.org","gitea.com","git.gtahub.st"].includes(host) && !host.startsWith("gitlab.") && !host.startsWith("gitea.") && !host.startsWith("forgejo.")) return null
    const parts=url.pathname.split("/").filter(Boolean)
    if (parts.length<2) return null
    if (host==="github.com" || host==="www.github.com") return cleanRepositoryInput(text).includes("/") ? cleanRepositoryInput(text) : null
    if (host==="gitlab.com" || host.startsWith("gitlab.")) { const project=parts.join("/").split("/-/")[0].replace(/\.git$/,""); return project.split("/").length>=2 ? `https://${host}/${project}` : null }
    return `https://${host}/${parts[0]}/${parts[1].replace(/\.git$/,"")}`
  } catch { return null }
}

export function sourceLabel(repository: string | null, fallback?: string): string {
  if (!repository) {
    if (fallback && isWebSource(fallback)) {
      const host = new URL(fallback).hostname.replace(/^www\./, "")
      return host === "vise.website" ? "VISE" : host === "gta6modding.net" ? "GTA6Modding" : host === "gta6-mods.fr" ? "GTA6 Mods FR" : host === "gta6mods.site" ? "GTA6Mods" : host === "gta6-mods.io" ? "GTA6-Mods.io" : "LibertyCity"
    }
    return fallback === "archive" ? "Archive" : fallback === "folder" ? "Folder" : fallback === "standalone" ? "Standalone" : "Local"
  }
  if (repository.startsWith("https://github.com/") || (!repository.includes("://") && !repository.includes("+"))) return "GitHub"
  if (repository.includes("gitlab")) return "GitLab"
  if (repository.includes("codeberg.org")) return "Codeberg"
  if (repository.includes("forgejo")) return "Forgejo"
  if (repository.includes("gitea")) return "Gitea"
  if (repository.includes("github.com")) return "GitHub"
  return "Git"
}

export function sourceUrl(repository: string | null): string | null {
  if (!repository) return null
  const value = repository.trim().replace(/^(gitlab|gitea|forgejo)\+/, "")
  try {
    const parts = value.split("/")
    if (!value.includes("://") && parts.length !== 2 && (parts.length < 3 || !parts[0].includes("."))) return null
    const url = value.includes("://") ? new URL(value) : parts.length === 2 ? new URL(`https://github.com/${value}`) : new URL(`https://${value}`)
    if (url.protocol !== "https:" || url.username || url.password || url.search || url.hash) return null
    return url.toString()
  } catch { return null }
}

export function manualSourceUrl(value: string | null): string | null {
  if (!value) return null
  try {
    const url = new URL(value)
    return (url.protocol === "https:" || url.protocol === "http:") && !url.username && !url.password ? url.toString() : null
  } catch { return null }
}

export function isWebSource(value: string): boolean {
  try { return ["vise.website", "www.vise.website", "gta6modding.net", "www.gta6modding.net", "gta6-mods.fr", "www.gta6-mods.fr", "libertycity.net", "www.libertycity.net", "gta6mods.site", "www.gta6mods.site", "gta6-mods.io", "www.gta6-mods.io"].includes(new URL(value).hostname) } catch { return false }
}
