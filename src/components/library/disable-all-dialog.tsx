import { LoaderCircle } from "lucide-react"

import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Modal } from "@/components/ui/modal"
import type { CatalogMod } from "@/lib/imports"
import { ErrorNotice } from "@/components/error-notice"

type DisableAllDialogProps = {
  open: boolean
  mods: CatalogMod[]
  enabledCount: number
  error: string | null
  disabling: boolean
  progress: { done: number; total: number }
  failures: Array<{ id: string; error: string }>
  keepEdits: boolean
  selectedOnly?: boolean
  onKeepEdits: (keep: boolean) => void
  onConfirm: () => void
  onClose: () => void
}

export function DisableAllDialog({ open, mods, enabledCount, error, disabling, progress, failures, keepEdits, selectedOnly = false, onKeepEdits, onConfirm, onClose }: DisableAllDialogProps) {
  return <Modal open={open} title={selectedOnly ? "Disable Selected Mods" : "Disable All Mods"} description={`${enabledCount} mod(s) will be disabled. Deployed files are restored; staged versions and backups are retained.`} onClose={() => { if (!disabling) onClose() }}>
    <div className="space-y-3">
      {error && <ErrorNotice source="Library bulk disable" message={error} />}
      <p className="text-sm text-muted-foreground">Edited game files stop an individual disable unless you explicitly choose to keep them. If a mod fails, the remaining mods will still be processed.</p>
      <label className="flex items-center gap-2 text-sm"><Checkbox checked={keepEdits} disabled={disabling} onChange={(event) => onKeepEdits(event.target.checked)} />Keep edited game files and back them up</label>
      {disabling && <p role="status" className="flex items-center gap-2 text-sm text-muted-foreground"><LoaderCircle className="size-4 animate-spin text-theme-accent" />Disabling mods… {progress.done}/{progress.total}</p>}
      {failures.map((failure) => <ErrorNotice key={failure.id} source="Library bulk disable" modId={failure.id} message={`${mods.find((mod) => mod.id === failure.id)?.name ?? failure.id}: ${failure.error}`} />)}
      <div className="flex justify-end gap-2">
        <Button variant="outline" disabled={disabling} onClick={onClose}>Cancel</Button>
        <Button variant="destructive" disabled={disabling || enabledCount === 0} onClick={onConfirm}>Disable {enabledCount} Mod(s)</Button>
      </div>
    </div>
  </Modal>
}
