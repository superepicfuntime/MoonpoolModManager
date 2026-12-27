import { checkRepository, downloadGithub, type Release } from "@/lib/github"

export const VISE_REPOSITORY = "letilav0/VISE"

export function viseAsset(release: Release) {
  return release.assets.find((asset) => asset.supported && asset.name.startsWith("VISE-Runner-Bundle-") && asset.name.endsWith("-windows-x64.zip"))
}

export async function downloadVise(release: Release): Promise<string> {
  const asset = viseAsset(release)
  if (!asset) throw new Error("No Windows VISE runner bundle was found.")
  return downloadGithub(VISE_REPOSITORY, asset.id, asset.name)
}

export function checkVise(): Promise<Release | null> {
  return checkRepository(VISE_REPOSITORY)
}
