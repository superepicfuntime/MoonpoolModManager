import type { ReleaseAsset } from "./github"

export function preferredReleaseAsset(assets: ReleaseAsset[], selectedId: number | null): ReleaseAsset | undefined {
  const supported = assets.filter((asset) => asset.supported)
  return supported.find((asset) => asset.id === selectedId) ?? (supported.length === 1 ? supported[0] : undefined)
}
