import type { ReleaseAsset } from "./github"
import { linuxAsset } from "./platform.ts"

export function releaseAssetKey(name: string): string {
  return name.toLowerCase().replace(/v?\d+(?:\.\d+)+(?:[-.](?:rc|beta|alpha|preview|dev)\d*)?/gi, "{version}")
}

export function rememberedReleaseAsset(modId: string): string | null {
  return typeof window === "undefined" ? null : localStorage.getItem(`modmanager.release-asset:${modId.toLowerCase()}`)
}

export function rememberReleaseAsset(modId: string, asset: ReleaseAsset): void {
  if (typeof window !== "undefined") localStorage.setItem(`modmanager.release-asset:${modId.toLowerCase()}`, releaseAssetKey(asset.name))
}

export function renameReleaseAssetPreference(previousId: string, nextId: string): void {
  if (typeof window === "undefined" || previousId.toLowerCase() === nextId.toLowerCase()) return
  const previous = `modmanager.release-asset:${previousId.toLowerCase()}`
  const next = `modmanager.release-asset:${nextId.toLowerCase()}`
  const value = localStorage.getItem(previous)
  if (value && !localStorage.getItem(next)) localStorage.setItem(next, value)
  localStorage.removeItem(previous)
}

export function preferredReleaseAsset(assets: ReleaseAsset[], selectedId: number | null, remembered?: string | null): ReleaseAsset | undefined {
  const supported = assets.filter((asset) => asset.supported && !linuxAsset(asset.name))
  const selected = supported.find((asset) => asset.id === selectedId)
  if (selected) return selected
  const matches = remembered ? supported.filter((asset) => releaseAssetKey(asset.name) === remembered) : []
  return matches.length === 1 ? matches[0] : supported.length === 1 ? supported[0] : undefined
}
