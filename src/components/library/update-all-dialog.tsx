import { LoaderCircle } from "lucide-react"

import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Modal } from "@/components/ui/modal"
import type { UpdateProgress, UpdateTarget } from "@/lib/bulk-update"
import type { CatalogMod } from "@/lib/imports"
import { ErrorNotice, ErrorRecorder } from "@/components/error-notice"

type UpdateAllDialogProps = {
  targets: UpdateTarget[]
  selected: Record<string, boolean>
  progress: Record<string, UpdateProgress>
  running: boolean
  selectedOnly?: boolean
  error: string | null
  onSelect: (selection: Record<string, boolean>) => void
  onReview: (mod: CatalogMod) => void
  onUpdate: () => void
  onClose: () => void
}

export function UpdateAllDialog({ targets, selected, progress, running, error, selectedOnly = false, onSelect, onReview, onUpdate, onClose }: UpdateAllDialogProps) {
  const remaining = targets.filter(({ mod }) => progress[mod.id]?.status !== "staged")
  const selectedCount = remaining.filter(({ mod }) => selected[mod.id]).length
  const allSelected = remaining.length > 0 && selectedCount === remaining.length

  return <Modal open title={selectedOnly ? "Update Selected Mods" : "Update All Mods"} description="Downloads and stages updates using earlier choices. Previously deployed mods are applied when safe; conflicts still require review." onClose={() => { if (!running) onClose() }}>
    {error && <ErrorNotice source="Library bulk updates" message={error} className="mb-3" />}
    {remaining.length > 0 && <label className="mb-3 flex items-center gap-2 text-sm">
      <Checkbox checked={allSelected} indeterminate={selectedCount > 0 && !allSelected} disabled={running} onChange={(event) => onSelect(Object.fromEntries(remaining.map(({ mod }) => [mod.id, event.target.checked])))} />
      Select all updates
    </label>}
    <div className="space-y-2">
      {targets.map(({ mod, update, folder }) => {
        const state = progress[mod.id]
        return <div key={mod.id} className="flex items-center justify-between gap-3 rounded-lg border border-white/8 p-2">
          <label className="flex items-center gap-2 text-sm">
            <Checkbox checked={Boolean(selected[mod.id])} disabled={running || state?.status === "staged"} onChange={(event) => onSelect({ [mod.id]: event.target.checked })} />
            {mod.name} · {mod.version} → {folder ? folder.suggestedVersion ?? "source changes" : update.release?.tag}
          </label>
          {state?.status === "running" && <span role="status" className="flex items-center gap-2 text-xs text-muted-foreground"><LoaderCircle className="size-4 animate-spin text-theme-accent" />{state.detail}</span>}
          {state?.status === "staged" && <span className="text-xs text-theme-accent-soft">{state.detail}</span>}
          {state?.status === "failed" && <div className="flex items-center gap-2 text-right"><ErrorRecorder source="Library bulk updates" modId={mod.id} message={state.detail} /><p className="text-xs text-destructive">{state.detail}</p><Button size="sm" variant="outline" disabled={running} onClick={() => onReview(mod)}>Review</Button></div>}
        </div>
      })}
    </div>
    <div className="mt-4 flex justify-end gap-2">
      <Button variant="outline" disabled={running} onClick={onClose}>{Object.keys(progress).length ? "Close" : "Cancel"}</Button>
      {remaining.length > 0 && <Button disabled={running || selectedCount === 0} onClick={onUpdate}>{running ? "Updating..." : `Update ${selectedCount} Mod(s)`}</Button>}
    </div>
  </Modal>
}
