import { checkRepository, downloadGithub, type Release, type ReleaseAsset } from "./github.ts"

export const VISE_REPOSITORY = "letilav0/VISE"
const preference = "modmanager.vise-asset"

export function viseAssetKey(name: string): string {
  return name.toLowerCase().replace(/v?\d+(?:\.\d+)+(?:-(?:rc|beta|alpha|preview|dev)\d*)?/gi, "{version}")
}

export function rememberedViseAsset(): string | null {
  return typeof localStorage === "undefined" ? null : localStorage.getItem(preference)
}

export function rememberViseAsset(asset: ReleaseAsset): void {
  if (typeof localStorage !== "undefined") localStorage.setItem(preference, viseAssetKey(asset.name))
}

export function viseAsset(release: Release, remembered = rememberedViseAsset()): ReleaseAsset | undefined {
  const supported = release.assets.filter((asset) => asset.supported && !/linux|macos|darwin|osx|aarch64|arm64/i.test(asset.name))
  return supported.find((asset) => remembered && viseAssetKey(asset.name) === remembered)
    ?? supported.find((asset) => /^VISE[ _-]+v?[\d.]+(?:[-+][0-9a-z.-]+)?[ _-]+for[ _-]+Windows\.zip$/i.test(asset.name))
    ?? supported.find((asset) => /^VISE-Runner-Bundle-.*-windows-x64\.zip$/i.test(asset.name))
    ?? (supported.filter((asset) => /windows|win64|win-x64|x64/i.test(asset.name)).length === 1 ? supported.find((asset) => /windows|win64|win-x64|x64/i.test(asset.name)) : undefined)
}

export async function downloadVise(release: Release, selected?: ReleaseAsset): Promise<string> {
  const asset = selected ?? viseAsset(release)
  if (!asset) throw new Error("No Windows VISE runner bundle was found.")
  return downloadGithub(VISE_REPOSITORY, asset.id, asset.name)
}

export function checkVise(): Promise<Release | null> {
  return checkRepository(VISE_REPOSITORY)
}
