import type { Inspection } from "./imports"
import type { PendingImport } from "../types"

export async function resolvePendingImport(pending: PendingImport, operations: {
  download: (repository: string, assetId: number, filename: string) => Promise<string>
  inspect: (path: string) => Promise<Inspection>
  inspectLoader: (path: string) => Promise<Inspection>
  inspectFolder?: (path: string) => Promise<Inspection>
}): Promise<Inspection> {
  const path = pending.path ?? (pending.asset ? await operations.download(pending.repository, pending.asset.id, pending.asset.name) : null)
  if (!path) throw new Error("The update has no download or archive to inspect.")
  return pending.source === "folder" && operations.inspectFolder ? operations.inspectFolder(path) : pending.loader ? operations.inspectLoader(path) : operations.inspect(path)
}
