import { errorMessage } from "./errors.ts"
import { preferredReleaseAsset } from "./release-selection.ts"
import { resolvePendingImport } from "./pending-import.ts"
import type { UpdateResult } from "./github"
import type { CatalogMod, ImportDecision, Inspection, StageRequest } from "./imports"
import { importVersion } from "./versions.ts"
import { metadataChanges, type PreviousMetadata } from "./metadata.ts"
import { viseAsset } from "./vise.ts"

export type UpdateTarget = { mod: CatalogMod; update: UpdateResult }
export type UpdateProgress = { status: "running" | "staged" | "failed"; detail: string }

export type UpdateOperations = {
  download: (repository: string, assetId: number, filename: string) => Promise<string>
  inspect: (path: string) => Promise<Inspection>
  inspectLoader: (path: string) => Promise<Inspection>
  decisions: (modId: string, paths: string[]) => Promise<Record<string, ImportDecision>>
  stage: (request: StageRequest) => Promise<CatalogMod>
  discard: (token: string) => Promise<void>
  previous?: (modId: string, version: string) => Promise<PreviousMetadata>
}

/** Stages one update with the mod's earlier choices, or throws if it needs a decision. */
export async function stageUpdate({ mod, update }: UpdateTarget, operations: UpdateOperations, selectedAsset?: import("./github").ReleaseAsset): Promise<CatalogMod> {
  const release = update.release
  if (!release) throw new Error("No release was found.")
  const asset = selectedAsset ?? (mod.loader ? viseAsset(release) : preferredReleaseAsset(release.assets, null))
  if (!asset) throw new Error(release.assets.some((item) => item.supported) ? "This release has several packages. Review it to choose one." : "This release has no supported package.")
  const inspection = await resolvePendingImport({ asset, repository: update.repository, version: release.tag, loader: mod.loader }, operations)
  try {
    const previous = operations.previous ? await operations.previous(mod.id, mod.version) : undefined
    if (previous) {
      const changes = metadataChanges(inspection, previous)
      if (changes.length) throw new Error(`Metadata changed (${changes.join(", ")}). Review this update before staging.`)
    }
    const decisions = await operations.decisions(mod.id, inspection.files.map((file) => file.path))
    const destinations = inspection.files.map((file) => {
      const decision = decisions[file.path]
      return { path: file.path, destination: decision?.exclude ? null : decision?.destination ?? file.destination, exclude: Boolean(decision?.exclude), ...(decision?.configOverride != null ? { configOverride: decision.configOverride } : file.config ? { configOverride: true } : {}) }
    })
    const unknown = inspection.files.filter((file, index) => !destinations[index].destination && !destinations[index].exclude && !file.metadata && !file.optional)
    if (unknown.length) throw new Error(`Review it to choose where ${unknown.length === 1 ? unknown[0].path : `${unknown.length} new files`} should go.`)
    return await operations.stage({
      token: inspection.token,
      id: mod.id,
      name: mod.name,
      version: importVersion(inspection.version, release.tag),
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
export async function stageUpdates(targets: UpdateTarget[], operations: UpdateOperations, report: (modId: string, progress: UpdateProgress) => void): Promise<number> {
  let staged = 0
  for (const target of targets) {
    report(target.mod.id, { status: "running", detail: "Updating…" })
    try {
      const result = await stageUpdate(target, operations)
      staged += 1
      report(target.mod.id, { status: "staged", detail: `Staged ${result.version}` })
    } catch (error) { report(target.mod.id, { status: "failed", detail: errorMessage(error) }) }
  }
  return staged
}
