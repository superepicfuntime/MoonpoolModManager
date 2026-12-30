export type ViewId =
  | "dashboard"
  | "library"
  | "discover"
  | "add-mod"
  | "activity"
  | "settings"

export type PendingImport = {
  path?: string
  source?: "folder" | "archive" | "standalone"
  request?: number
  asset?: { id: number; name: string }
  modId?: string
  name?: string
  repository: string
  version: string
  currentVersion?: string
  loader?: boolean
  sourceUrl?: string
}

