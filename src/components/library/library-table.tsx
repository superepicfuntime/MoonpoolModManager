import { CircleAlert, Download, Files, FolderOpen, FolderSync, FolderX, GitBranch, Layers3, Pencil, Rocket, Settings2, ShieldAlert, ShieldCheck, ToggleLeft, ToggleRight, Trash2, type LucideIcon } from "lucide-react"
import { useRef, type MouseEvent } from "react"
import { Tooltip } from "radix-ui"

import { Badge } from "@/components/ui/badge"
import { Checkbox } from "@/components/ui/checkbox"
import { IconAction } from "@/components/ui/icon-action"
import type { DependencyWarning } from "@/lib/dependencies"
import { manualSourceUrl, sourceLabel, sourceUrl, updateCheckLabel, type UpdateCheck, type UpdateResult } from "@/lib/github"
import { folderHasChanges, statusLabel, type CatalogMod, type FolderUpdate } from "@/lib/imports"
import { deploymentActionLabel } from "@/lib/library-actions"

const warningBadge = "border-amber-300/20 bg-amber-300/8 text-amber-100"
const updateBadge = "border-theme-accent/25 bg-theme-accent/10 text-theme-accent-soft"

type LibraryTableProps = {
  mods: CatalogMod[]
  busy: boolean
  updates: Record<string, UpdateResult>
  updateChecks: Record<string, UpdateCheck>
  folderChanges: Record<string, FolderUpdate>
  verification: Record<string, string[]>
  dependencyIssues: Record<string, DependencyWarning[]>
  conflicts: Record<string, boolean>
  selected: Record<string, boolean>
  onSelect: (ids: string[], checked: boolean, range?: boolean) => void
  onOpenSource: (url: string) => void
  onOpenFolder: (mod: CatalogMod, source: boolean) => void
  onReviewFolder: (mod: CatalogMod) => void
  onUpdate: (mod: CatalogMod) => void
  onDeploy: (mod: CatalogMod) => void
  onReviewFiles: (mod: CatalogMod) => void
  onEdit: (mod: CatalogMod) => void
  onSettings: (mod: CatalogMod) => void
  onVersions: (mod: CatalogMod) => void
  onDisable: (mod: CatalogMod) => void
  onRemove: (mod: CatalogMod) => void
}

export function LibraryTable({ mods, selected, onSelect, ...props }: LibraryTableProps) {
  const count = mods.filter((mod) => selected[mod.id]).length
  return <table className="w-full table-auto whitespace-nowrap text-left text-sm">
    <thead>
      <tr className="border-b border-white/8 text-[11px] uppercase tracking-[0.1em] text-muted-foreground">
        <th className="w-px px-3 py-3"><Checkbox aria-label="Select all visible mods" checked={mods.length > 0 && count === mods.length} indeterminate={count > 0 && count < mods.length} disabled={props.busy} onChange={(event) => onSelect(mods.map((mod) => mod.id), event.target.checked)} /></th>
        <th className="w-full px-4 py-3 font-medium">Mod</th>
        <th className="w-px px-3 py-3 text-right font-medium">Version</th>
        <th className="w-px px-3 py-3 text-right font-medium">Source</th>
        <th className="w-px px-3 py-3 text-right font-medium">Status</th>
        <th className="w-px px-3 py-3 text-right font-medium">Actions</th>
      </tr>
    </thead>
    <tbody>{mods.map((mod) => <LibraryRow key={mod.id} mod={mod} selected={selected} onSelect={onSelect} {...props} />)}</tbody>
  </table>
}

function LibraryRow({ mod, busy, updates, updateChecks, folderChanges, verification, dependencyIssues, conflicts, selected, onSelect, ...actions }: Omit<LibraryTableProps, "mods"> & { mod: CatalogMod }) {
  const checkboxShift = useRef(false)
  const enabled = mod.status === "enabled"
  const disabled = mod.status === "disabled"
  const issues = enabled ? verification[mod.id] : undefined
  const filesDiffer = Boolean(issues?.length)
  const dependencies = dependencyIssues[mod.id] ?? []
  const folder = disabled ? undefined : folderChanges[mod.id]
  const folderChanged = folderHasChanges(folder, mod.version)
  const update = disabled ? undefined : updates[mod.id]
  const updateAvailable = update?.comparison === "newer" || update?.comparison === "manual"
  const hasUpdate = updateAvailable || folderChanged
  const check = mod.repository || mod.sourceUrl || mod.loader || mod.id === "vise" ? updateChecks[mod.id] : undefined

  function selectRow(event: MouseEvent<HTMLTableRowElement>) {
    if (busy || event.defaultPrevented || (event.target instanceof Element && event.target.closest("button, a, input, label, select, textarea, [role='button'], [role='link'], [contenteditable]"))) return
    if (event.shiftKey) {
      event.preventDefault()
      window.getSelection()?.removeAllRanges()
      onSelect([mod.id], true, true)
    } else if (!window.getSelection()?.toString()) onSelect([mod.id], !selected[mod.id])
  }

  return <tr onClick={selectRow} className={`border-b border-white/5 last:border-0 ${busy ? "" : "cursor-pointer hover:bg-white/[0.02]"} ${selected[mod.id] ? "bg-theme-accent/8" : ""}`}>
    <td className="w-px px-3 py-3"><Checkbox aria-label={`Select ${mod.name}`} checked={Boolean(selected[mod.id])} disabled={busy} onClick={(event) => { checkboxShift.current = event.shiftKey; if (event.shiftKey) { window.getSelection()?.removeAllRanges(); onSelect([mod.id], true, true) } }} onChange={(event) => { if (!checkboxShift.current) onSelect([mod.id], event.target.checked) }} /></td>
    <td className="w-full px-3 py-3 font-medium" title={mod.id}><div className="flex items-center gap-1">{mod.name}{mod.source === "folder" && <IconAction label="Open source folder" disabled={busy} onClick={() => actions.onOpenFolder(mod, true)}><FolderSync /></IconAction>}</div></td>
    <td className="w-px px-3 py-3 text-right text-muted-foreground">{mod.version}</td>
    <td className="w-px px-3 py-3 text-right text-muted-foreground" title={mod.repository ? check?.error ? `${updateCheckLabel(check)}\n${check.error}` : updateCheckLabel(check) : undefined}><SourceLink mod={mod} detail={mod.repository ? check?.error ? `${updateCheckLabel(check)}\n${check.error}` : updateCheckLabel(check) : undefined} onOpen={actions.onOpenSource} /></td>
    <td className="w-px px-0.5 py-3 text-right">
      <div className="inline-flex items-center justify-end gap-0.5">
        <Badge variant="outline" title={issues ? issues.length ? issues.join("\n") : "Deployed files match the staged version." : undefined} className={`px-1 ${enabled ? "border-emerald-300/20 bg-emerald-300/8 text-emerald-200" : "border-white/12 bg-white/[0.03] text-muted-foreground"}`}>
          {issues && !filesDiffer && <ShieldCheck aria-hidden="true" className="size-3" />}{statusLabel(mod.status)}
        </Badge>
        {filesDiffer && <StatusIndicator icon={ShieldAlert} label="Deployment files differ" detail={issues?.join("\n")} className={warningBadge} />}
        {dependencies.length > 0 && <StatusIndicator icon={GitBranch} label="Dependency Issue" detail={dependencies.map((warning) => `${warning.id}: ${warning.detail}`).join("\n")} className={warningBadge} />}
        {conflicts[mod.id] && <StatusIndicator icon={Files} label="Overlapping file ownership" detail="Another mod claims a destination. Open Conflicts & Dependencies to review it." className={warningBadge} />}
        {hasUpdate && <StatusIndicator icon={Download} label="Update Available" detail={folder && folderChanged ? folderSummary(folder) : undefined} className={updateBadge} />}
        {mod.newConfigDefaults && <StatusIndicator icon={Settings2} label="New configuration defaults" detail="A new configuration template is available. Open Mod settings to review or carry over your values." className={updateBadge} />}
        {check?.error && <StatusIndicator icon={CircleAlert} label="Update check failed" detail={`${updateCheckLabel(check)}\n${check.error}`} className={warningBadge} />}
        {folder?.error && <StatusIndicator icon={FolderX} label="Source folder unavailable" detail={folder.error} className={warningBadge} />}
      </div>
    </td>
    <td className="w-px px-3 py-3">
      <div className="grid w-[238px] grid-cols-8 gap-0.5">
        {folderChanged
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
        <IconAction label="Mod settings" detail={mod.settingsAvailable === false ? "No configuration files were detected. Mark a file as configuration in Edit, or deploy the mod to discover files it creates." : mod.settingsAvailable === null ? "Could not determine configuration availability. Open to check." : undefined} disabled={busy || mod.settingsAvailable === false} onClick={() => actions.onSettings(mod)}><Settings2 /></IconAction>
        <IconAction label="Versions" disabled={busy} onClick={() => actions.onVersions(mod)}><Layers3 /></IconAction>
        <IconAction label="Open staged folder" disabled={busy} onClick={() => actions.onOpenFolder(mod, false)}><FolderOpen /></IconAction>
        {!disabled
          ? <IconAction label="Disable" disabled={busy} onClick={() => actions.onDisable(mod)}><ToggleLeft /></IconAction>
          : <IconAction label={deploymentActionLabel(mod.status)} variant="outline" disabled={busy} onClick={() => actions.onDeploy(mod)}><ToggleRight /></IconAction>}
        <IconAction label="Remove" disabled={busy} onClick={() => actions.onRemove(mod)}><Trash2 /></IconAction>
      </div>
    </td>
  </tr>
}

function StatusIndicator({ icon: Icon, label, detail, className }: { icon: LucideIcon; label: string; detail?: string; className: string }) {
  return <Tooltip.Root>
    <Tooltip.Trigger asChild><span tabIndex={0} role="img" aria-label={label} className="inline-flex shrink-0 rounded-full outline-none focus-visible:ring-2 focus-visible:ring-theme-accent/60"><Badge variant="outline" className={`size-5 px-0 ${className}`}><Icon aria-hidden="true" /></Badge></span></Tooltip.Trigger>
    <Tooltip.Portal><Tooltip.Content sideOffset={6} className="dark z-[70] max-w-72 whitespace-pre-line rounded-md border border-white/10 bg-popover px-2 py-1 text-xs text-popover-foreground shadow-md"><p className="font-medium">{label}</p>{detail && <p className="mt-0.5 text-muted-foreground">{detail}</p>}<Tooltip.Arrow className="fill-popover" /></Tooltip.Content></Tooltip.Portal>
  </Tooltip.Root>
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

function SourceLink({ mod, detail, onOpen }: { mod: CatalogMod; detail?: string; onOpen: (url: string) => void }) {
  const url = sourceUrl(mod.repository) ?? manualSourceUrl(mod.sourceUrl)
  const label = sourceLabel(mod.repository, mod.sourceUrl ?? mod.source)
  if (!url) return <>{label}</>
  return <a href={url} onClick={(event) => { event.preventDefault(); onOpen(url) }} className="text-theme-accent-soft underline-offset-4 hover:underline" title={detail ? `${url}\n${detail}` : url}>{label}</a>
}
