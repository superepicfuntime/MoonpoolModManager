import { errorMessage } from "./errors.ts"
import { preferredReleaseAsset, rememberedReleaseAsset } from "./release-selection.ts"
import { resolvePendingImport } from "./pending-import.ts"
import type { UpdateResult } from "./github"
import type { CatalogMod, FolderUpdate, ImportDecision, Inspection, SourceKind, StageRequest } from "./imports"
import { folderVersion, importVersion } from "./versions.ts"
import { metadataChanges, type PreviousMetadata } from "./metadata.ts"
import { viseAsset } from "./vise.ts"

export type UpdateTarget = { mod: CatalogMod; update: UpdateResult; folder?: FolderUpdate }
export type UpdateProgress = { status: "running" | "staged" | "failed"; detail: string }
export class UpdateReviewError extends Error {}

export type UpdateOperations = {
  download: (repository: string, assetId: number, filename: string) => Promise<string>
  inspect: (path: string) => Promise<Inspection>
  inspectLoader: (path: string) => Promise<Inspection>
  inspectSource?: (path: string, source: SourceKind) => Promise<Inspection>
  inspectFolder?: (path: string) => Promise<Inspection>
  versions?: (modId: string) => Promise<string[]>
  decisions: (modId: string, paths: string[]) => Promise<Record<string, ImportDecision>>
  stage: (request: StageRequest) => Promise<CatalogMod>
  discard: (token: string) => Promise<void>
  previous?: (modId: string, version: string) => Promise<PreviousMetadata>
}

/** Stages one update with the mod's earlier choices, or throws if it needs a decision. */
export async function stageUpdate({ mod, update, folder }: UpdateTarget, operations: UpdateOperations, selectedAsset?: import("./github").ReleaseAsset): Promise<CatalogMod> {
  if (folder) {
    const inspection = await (operations.inspectFolder ? operations.inspectFolder(folder.path) : operations.inspectSource ? operations.inspectSource(folder.path, "folder") : operations.inspect(folder.path))
    const versions = operations.versions ? await operations.versions(mod.id) : []
    const version = folderVersion(inspection.version, mod.version, folder.suggestedVersion, versions)
    if (!version) throw new UpdateReviewError("Review the folder update to choose a version.")
    return stageInspected(mod, inspection, operations, version, folder)
  }
  const release = update.release
  if (!release) throw new Error("No release was found.")
  const asset = selectedAsset ?? (mod.loader ? viseAsset(release) : preferredReleaseAsset(release.assets, null, rememberedReleaseAsset(mod.id)))
  if (!asset) throw new Error(release.assets.some((item) => item.supported) ? "This release has several packages. Review it to choose one." : "This release has no supported package.")
  const inspection = await resolvePendingImport({ asset, repository: release.repository ?? update.repository, version: release.tag, loader: mod.loader }, operations)
  return stageInspected(mod, inspection, operations, importVersion(inspection.version, release.tag))
}

async function stageInspected(mod: CatalogMod, inspection: Inspection, operations: UpdateOperations, version: string, folder?: FolderUpdate): Promise<CatalogMod> {
  try {
    if (!version) throw new UpdateReviewError("Review the update to enter a version.")
    const previous = operations.previous ? await operations.previous(mod.id, mod.version) : undefined
    if (previous) {
      const changes = metadataChanges(inspection, previous)
      if (changes.length) throw new UpdateReviewError(`Metadata changed (${changes.join(", ")}). Review this update before staging.`)
    }
    const decisions = await operations.decisions(mod.id, inspection.files.map((file) => file.path))
    if (folder?.removed.length && previous?.destinations?.some((file) => folder.removed.some((path) => path.toLowerCase() === file.path.toLowerCase()) && file.destination && !file.configOverride)) throw new UpdateReviewError("Files were removed from the source folder. Review the update before removing deployed files.")
    const unknownNew = !mod.loader && previous?.destinations?.length ? inspection.files.filter((file) => !file.metadata && !file.optional && !file.autoExcluded && !previous.destinations?.some((item) => item.path.toLowerCase() === file.path.toLowerCase()) && !decisions[file.path]) : []
    if (unknownNew.length) throw new UpdateReviewError(`Review it to choose where ${unknownNew.length === 1 ? unknownNew[0].path : `${unknownNew.length} new files`} should go.`)
    const destinations = inspection.files.map((file) => {
      const decision = decisions[file.path]
      return { path: file.path, destination: decision?.exclude ? null : decision?.destination ?? file.destination, exclude: Boolean(decision?.exclude), ...(decision?.configOverride != null ? { configOverride: decision.configOverride } : file.config ? { configOverride: true } : {}) }
    })
    const unknown = inspection.files.filter((file, index) => !destinations[index].destination && !destinations[index].exclude && !file.metadata && !file.optional)
    if (unknown.length) throw new UpdateReviewError(`Review it to choose where ${unknown.length === 1 ? unknown[0].path : `${unknown.length} new files`} should go.`)
    return await operations.stage({
      token: inspection.token,
      id: mod.id,
      name: mod.name,
      version,
      destinations,
      dependencies: inspection.metadata?.dependencies ?? previous?.dependencies ?? inspection.dependencies,
      ...(inspection.metadata?.exclusions ? { exclusions: inspection.metadata.exclusions } : {}),
    })
  } catch (error) {
    await operations.discard(inspection.token).catch((failure: unknown) => console.error("Could not discard an update review", failure))
    throw error
  }
}

/** Updates every target; a failure never stops the remaining mods. */
export async function stageUpdates(targets: UpdateTarget[], operations: UpdateOperations, report: (modId: string, progress: UpdateProgress) => void, afterStage?: (mod: CatalogMod, result: CatalogMod) => Promise<string>): Promise<number> {
  let staged = 0
  for (const target of targets) {
    report(target.mod.id, { status: "running", detail: "Updating…" })
    try {
      const result = await stageUpdate(target, operations)
      staged += 1
      if (afterStage) {
        if (target.mod.status === "enabled") report(target.mod.id, { status: "running", detail: `Staged ${result.version}; deploying automatically…` })
        try {
          const detail = await afterStage(target.mod, result)
          report(target.mod.id, { status: "staged", detail: detail === "staged" ? target.mod.status === "disabled" ? `Updated ${result.version}; remains disabled` : `Staged ${result.version}` : detail === "deployed" ? `Deployed ${result.version}` : detail })
        } catch (error) { report(target.mod.id, { status: "staged", detail: `Staged ${result.version}; deployment failed: ${errorMessage(error)}` }) }
      } else report(target.mod.id, { status: "staged", detail: `Staged ${result.version}` })
    } catch (error) { report(target.mod.id, { status: "failed", detail: errorMessage(error) }) }
  }
  return staged
}
