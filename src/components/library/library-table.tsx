import { Download, Layers3, Pencil, Rocket, ShieldAlert, ShieldCheck, ToggleLeft, ToggleRight, Trash2 } from "lucide-react"

import { Badge } from "@/components/ui/badge"
import { IconAction } from "@/components/ui/icon-action"
import type { DependencyWarning } from "@/lib/dependencies"
import { manualSourceUrl, sourceLabel, sourceUrl, type UpdateResult } from "@/lib/github"
import { statusLabel, type CatalogMod, type FolderUpdate } from "@/lib/imports"
import { deploymentActionLabel } from "@/lib/library-actions"

const warningBadge = "border-amber-300/20 bg-amber-300/8 text-amber-100"
const updateBadge = "border-theme-accent/25 bg-theme-accent/10 text-theme-accent-soft"

type LibraryTableProps = {
  mods: CatalogMod[]
  busy: boolean
  updates: Record<string, UpdateResult>
  folderChanges: Record<string, FolderUpdate>
  verification: Record<string, string[]>
  dependencyIssues: Record<string, DependencyWarning[]>
  onOpenSource: (url: string) => void
  onReviewFolder: (mod: CatalogMod) => void
  onUpdate: (mod: CatalogMod) => void
  onDeploy: (mod: CatalogMod) => void
  onReviewFiles: (mod: CatalogMod) => void
  onEdit: (mod: CatalogMod) => void
  onVersions: (mod: CatalogMod) => void
  onDisable: (mod: CatalogMod) => void
  onRemove: (mod: CatalogMod) => void
}

export function LibraryTable({ mods, ...props }: LibraryTableProps) {
  return <table className="w-full table-auto whitespace-nowrap text-left text-sm">
    <thead>
      <tr className="border-b border-white/8 text-[11px] uppercase tracking-[0.1em] text-muted-foreground">
        <th className="w-full px-4 py-3 font-medium">Mod</th>
        <th className="w-px px-3 py-3 text-right font-medium">Version</th>
        <th className="w-px px-3 py-3 text-right font-medium">Source</th>
        <th className="w-px px-3 py-3 text-right font-medium">Status</th>
        <th className="w-px px-4 py-3 text-right font-medium">Actions</th>
      </tr>
    </thead>
    <tbody>{mods.map((mod) => <LibraryRow key={mod.id} mod={mod} {...props} />)}</tbody>
  </table>
}

function LibraryRow({ mod, busy, updates, folderChanges, verification, dependencyIssues, ...actions }: Omit<LibraryTableProps, "mods"> & { mod: CatalogMod }) {
  const enabled = mod.status === "enabled"
  const disabled = mod.status === "disabled"
  const issues = enabled ? verification[mod.id] : undefined
  const filesDiffer = Boolean(issues?.length)
  const dependencies = dependencyIssues[mod.id] ?? []
  const folder = disabled ? undefined : folderChanges[mod.id]
  const update = disabled ? undefined : updates[mod.id]
  const updateAvailable = update?.comparison === "newer" || update?.comparison === "manual"

  return <tr className="border-b border-white/5 last:border-0 hover:bg-white/[0.02]">
    <td className="w-full px-4 py-3 font-medium" title={mod.id}>{mod.name}</td>
    <td className="w-px px-3 py-3 text-right text-muted-foreground">{mod.version}</td>
    <td className="w-px px-3 py-3 text-right text-muted-foreground"><SourceLink mod={mod} onOpen={actions.onOpenSource} /></td>
    <td className="w-px px-3 py-3 text-right">
      <div className="inline-grid grid-cols-[max-content_max-content] items-center justify-items-end gap-1 [&>*:last-child:nth-child(odd)]:col-span-2">
        <Badge variant="outline" title={issues ? issues.length ? issues.join("\n") : "Deployed files match the staged version." : undefined} className={enabled ? "border-emerald-300/20 bg-emerald-300/8 text-emerald-200" : "border-white/12 bg-white/[0.03] text-muted-foreground"}>
          {issues && !filesDiffer && <ShieldCheck aria-hidden="true" className="size-3" />}
          {statusLabel(mod.status)}
        </Badge>
        {filesDiffer && <Badge variant="outline" title={issues?.join("\n")} className={warningBadge}>Deployment files differ</Badge>}
        {dependencies.length > 0 && <Badge variant="outline" title={dependencies.map((warning) => `${warning.id}: ${warning.detail}`).join("\n")} className={warningBadge}>Dependency Issue</Badge>}
        {updateAvailable && <Badge variant="outline" className={updateBadge}>Update Available</Badge>}
        {folder && <Badge variant="outline" title={folderSummary(folder)} className={updateBadge}>{folder.error ? "Source folder unavailable" : "Source folder changed"}</Badge>}
      </div>
    </td>
    <td className="w-px px-4 py-3">
      <div className="grid w-[188px] grid-cols-6 gap-1">
        {folder && !folder.error
          ? <IconAction label="Review source changes" disabled={busy} onClick={() => actions.onReviewFolder(mod)}><Download /></IconAction>
          : updateAvailable && update?.release
            ? <IconAction label={`Update to ${update.release.tag}`} disabled={busy} onClick={() => actions.onUpdate(mod)}><Download /></IconAction>
            : <EmptyAction />}
        {mod.status === "staged"
          ? <IconAction label={deploymentActionLabel(mod.status)} variant="outline" disabled={busy} onClick={() => actions.onDeploy(mod)}><Rocket /></IconAction>
          : filesDiffer
            ? <IconAction label="Review deployed changes" variant="outline" disabled={busy} onClick={() => actions.onReviewFiles(mod)}><ShieldAlert /></IconAction>
            : <EmptyAction />}
        <IconAction label="Edit" disabled={busy} onClick={() => actions.onEdit(mod)}><Pencil /></IconAction>
        <IconAction label="Versions" disabled={busy} onClick={() => actions.onVersions(mod)}><Layers3 /></IconAction>
        {enabled
          ? <IconAction label="Disable" disabled={busy} onClick={() => actions.onDisable(mod)}><ToggleLeft /></IconAction>
          : disabled
            ? <IconAction label={deploymentActionLabel(mod.status)} variant="outline" disabled={busy} onClick={() => actions.onDeploy(mod)}><ToggleRight /></IconAction>
            : <EmptyAction />}
        <IconAction label="Remove" disabled={busy} onClick={() => actions.onRemove(mod)}><Trash2 /></IconAction>
      </div>
    </td>
  </tr>
}

function EmptyAction() {
  return <span aria-hidden="true" className="size-7" />
}

function folderSummary(update: FolderUpdate): string {
  return update.error ?? [
    ...update.changed.map((file) => `Changed: ${file}`),
    ...update.added.map((file) => `Added: ${file}`),
    ...update.removed.map((file) => `Removed: ${file}`),
  ].join("\n")
}

function SourceLink({ mod, onOpen }: { mod: CatalogMod; onOpen: (url: string) => void }) {
  const url = sourceUrl(mod.repository) ?? manualSourceUrl(mod.sourceUrl)
  const label = sourceLabel(mod.repository, mod.source)
  if (!url) return <>{label}</>
  return <a href={url} onClick={(event) => { event.preventDefault(); onOpen(url) }} className="text-theme-accent-soft underline-offset-4 hover:underline" title={url}>{label}</a>
}
