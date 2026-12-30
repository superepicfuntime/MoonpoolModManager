import type { Inspection } from "./imports"
import type { PendingImport } from "../types"
import type { SourceKind } from "./imports"

export function releaseAssetSource(name: string): SourceKind {
  return /\.(asi|dll)$/i.test(name) ? "standalone" : "archive"
}

export async function resolvePendingImport(pending: PendingImport, operations: {
  download: (repository: string, assetId: number, filename: string) => Promise<string>
  inspect: (path: string) => Promise<Inspection>
  inspectLoader: (path: string) => Promise<Inspection>
  inspectFolder?: (path: string) => Promise<Inspection>
  inspectSource?: (path: string, source: SourceKind) => Promise<Inspection>
}): Promise<Inspection> {
  const path = pending.path ?? (pending.asset ? await operations.download(pending.repository, pending.asset.id, pending.asset.name) : null)
  if (!path) throw new Error("The update has no download or archive to inspect.")
  const source = pending.source ?? (pending.asset ? releaseAssetSource(pending.asset.name) : undefined)
  return source && operations.inspectSource ? operations.inspectSource(path, source) : source === "folder" && operations.inspectFolder ? operations.inspectFolder(path) : pending.loader ? operations.inspectLoader(path) : operations.inspect(path)
}
