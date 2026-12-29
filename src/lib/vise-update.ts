import { discardImport, getImportDecisions, getModEditData, inspectImport, inspectLoader, stageImport, type CatalogMod } from "@/lib/imports"
import { downloadGithub, setRepository, type Release, type ReleaseAsset } from "@/lib/github"
import { stageUpdate } from "@/lib/bulk-update"
import { rememberViseAsset, viseAsset, VISE_REPOSITORY } from "@/lib/vise"

export async function stageVise(release: Release, current?: CatalogMod | null, selected?: ReleaseAsset): Promise<CatalogMod> {
  const asset = selected ?? viseAsset(release)
  if (!asset) throw new Error("Choose a Windows VISE asset to continue.")
  const mod: CatalogMod = current ?? { id: "vise", name: "VISE", version: "", source: "archive", status: "staged", repository: null, sourceUrl: null, addedAt: "", loader: true }
  const result = await stageUpdate({ mod, update: { repository: VISE_REPOSITORY, release, comparison: "newer" } }, {
    download: downloadGithub,
    inspect: (path) => inspectImport(path, "archive"),
    inspectLoader,
    decisions: getImportDecisions,
    stage: stageImport,
    discard: discardImport,
    ...(current ? { previous: async (id, version) => { const data = await getModEditData(id); return { dependencies: data.dependencies[version] ?? [], exclusions: data.exclusions, destinations: data.destinations[version] ?? [] } } } : {}),
  }, asset)
  if (!current?.repository) await setRepository(result.id, VISE_REPOSITORY)
  if (selected) rememberViseAsset(selected)
  return result
}
