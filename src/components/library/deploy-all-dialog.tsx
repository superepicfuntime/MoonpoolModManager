import { LoaderCircle } from "lucide-react"

import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Modal } from "@/components/ui/modal"
import { dependencyIssueLabel } from "@/lib/dependencies"
import type { DeploymentPlan } from "@/lib/deployment"
import type { CatalogMod } from "@/lib/imports"
import { ErrorNotice, ErrorRecorder } from "@/components/error-notice"

export type PlannedDeployment = { mod: CatalogMod; plan?: DeploymentPlan; error?: string }

export function deployConflict(item: PlannedDeployment): boolean {
  return Boolean(item.error || !item.plan || item.plan.files.some((file) => ["unowned", "edited", "other_mod", "unsafe"].includes(file.status) || (file.excluded && file.remove)))
}

type DeployAllDialogProps = {
  open: boolean
  plans: PlannedDeployment[]
  selected: Record<string, boolean>
  applied: Record<string, boolean>
  errors: Record<string, string>
  error: string | null
  planning: boolean
  progress: { done: number; total: number }
  busy: boolean
  selectedOnly?: boolean
  onSelect: (selection: Record<string, boolean>) => void
  onReview: (mod: CatalogMod) => void
  onDeploy: () => void
  onClose: () => void
}

export function DeployAllDialog({ open, plans, selected, applied, errors, error, planning, progress, busy, selectedOnly = false, onSelect, onReview, onDeploy, onClose }: DeployAllDialogProps) {
  const ready = plans.filter((item) => !deployConflict(item) && !applied[item.mod.id])
  const selectedCount = ready.filter((item) => selected[item.mod.id]).length
  const allSelected = ready.length > 0 && selectedCount === ready.length

  function status(item: PlannedDeployment) {
    const { id } = item.mod
    if (applied[id]) return <span className="text-xs text-theme-accent-soft">Deployed</span>
    const failure = errors[id] ?? item.error
    if (failure) return <div className="text-right"><ErrorRecorder source="Library bulk deployment" modId={id} message={failure} /><p className="text-xs text-destructive">{failure}</p><Button size="sm" variant="outline" disabled={errors[id] ? busy : planning} onClick={() => onReview(item.mod)}>Review error</Button></div>
    if (!item.plan) return <span className="text-xs text-muted-foreground">Planning…</span>
    if (deployConflict(item)) return <Button size="sm" variant="outline" disabled={busy} onClick={() => onReview(item.mod)}>Review conflict</Button>
    return <span className="text-xs text-muted-foreground">Ready</span>
  }

  return <Modal open={open} title={selectedOnly ? "Deploy Selected Mods" : "Deploy All Mods"} description="Select staged mods. Review conflicts individually." onClose={() => { if (!busy || planning) onClose() }}>
    {error && <ErrorNotice source="Library bulk deployment" message={error} className="mb-3" />}
    {planning && <div role="status" className="mb-3 flex items-center gap-2 text-sm text-muted-foreground"><LoaderCircle className="size-4 animate-spin text-theme-accent" />Planning deployments… {progress.done}/{progress.total}</div>}
    {!planning && ready.length > 0 && <label className="mb-3 flex items-center gap-2 text-sm">
      <Checkbox checked={allSelected} indeterminate={selectedCount > 0 && !allSelected} disabled={busy} onChange={(event) => onSelect(Object.fromEntries(ready.map((item) => [item.mod.id, event.target.checked])))} />
      Select all ready mods
    </label>}
    <div className="space-y-2">
      {plans.map((item) => <div key={item.mod.id} className="space-y-2 rounded-lg border border-white/8 p-2">
        <div className="flex items-center justify-between gap-3">
          <label className="flex items-center gap-2 text-sm">
            <Checkbox checked={Boolean(selected[item.mod.id])} disabled={(busy && !planning) || Boolean(applied[item.mod.id]) || deployConflict(item)} onChange={(event) => onSelect({ [item.mod.id]: event.target.checked })} />
            {item.mod.name} · {item.mod.version}
          </label>
          {status(item)}
        </div>
        {item.plan?.warnings.map((warning) => <p key={warning.id} className="text-xs text-amber-100">
          <span className="font-medium">{dependencyIssueLabel(warning)}: {warning.id}.</span> {warning.detail}
          {plans.some((candidate) => candidate.mod.id === warning.id && candidate.plan && selected[candidate.mod.id]) ? " It is selected and will be deployed first." : " Deployment is still allowed."}
        </p>)}
      </div>)}
      {!planning && plans.length === 0 && <p className="text-sm text-muted-foreground">No staged mods to deploy.</p>}
    </div>
    <div className="mt-4 flex justify-end"><Button disabled={busy || planning || selectedCount === 0} onClick={onDeploy}>{Object.keys(errors).length ? "Retry Selected" : "Deploy Selected"}</Button></div>
  </Modal>
}
