import { useState } from "react"

import { Button } from "@/components/ui/button"
import { Modal } from "@/components/ui/modal"
import { conflictGuidance } from "@/lib/conflict-guidance"
import { dependencyIssueLabel } from "@/lib/dependencies"
import { conflictGroups, type DeploymentPlan, type PlanFile, type Resolution } from "@/lib/deployment"
import { ErrorNotice } from "@/components/error-notice"

const modeLabels: Record<PlanFile["mode"], string> = {
  hard_link: "Hard link (copy fallback).",
  hard_link_only: "Hard link only.",
  symlink: "Symbolic link.",
  copy: "Copy.",
}

type DeploymentReviewDialogProps = {
  plan: DeploymentPlan
  name: string
  ownerNames: Record<string, string>
  enabling: boolean
  busy: boolean
  error: string | null
  choices: Record<string, Resolution>
  onChoose: (destination: string, resolution: Resolution) => void
  onDeployAll: () => void
  onApply: () => void
  onClose: () => void
}

export function DeploymentReviewDialog({ plan, name, ownerNames, enabling, busy, error, choices, onChoose, onDeployAll, onApply, onClose }: DeploymentReviewDialogProps) {
  const [showExcluded, setShowExcluded] = useState(false)
  const skipped = plan.files.filter((file) => file.excluded && !file.remove && !file.automatic)
  const visible = plan.files.filter((file) => file.excluded && !file.remove ? file.automatic ? false : showExcluded : file.changed !== false)
  const unsafe = plan.files.some((file) => file.status === "unsafe")
  const unresolved = plan.files.some((file) => (["unowned", "edited", "other_mod"].includes(file.status) || (file.status === "excluded" && file.remove)) && !choices[file.destination])
  const groups = conflictGroups(visible)
  const grouped = new Set(groups.flatMap((group) => group.files.map((file) => file.destination)))

  return <Modal open title={`${enabling ? "Enable" : "Deployment"} review: ${name} ${plan.version}`} description="No game files change until you choose Apply. Conflicts require an explicit resolution." onClose={() => { if (!busy) onClose() }}>
    <div className="space-y-3">
      {error && <ErrorNotice source="Library deployment" modId={plan.modId} message={error} />}
      {plan.directories?.map((directory) => <p key={directory} className="text-xs text-muted-foreground">Required directory: {directory}</p>)}
      {plan.warnings.map((warning) => <div key={warning.id} className="rounded-lg border border-amber-300/20 bg-amber-300/8 p-3 text-sm">
        <p className="font-medium text-amber-100">{dependencyIssueLabel(warning)}: {warning.id}</p>
        <p className="mt-1 text-xs text-amber-100/70">{warning.detail} Deployment is still allowed.</p>
      </div>)}
      {skipped.length > 0 && <Button variant="ghost" size="sm" onClick={() => setShowExcluded((current) => !current)}>{showExcluded ? "Hide" : "Show"} excluded files ({skipped.length})</Button>}
      <div data-scroll-overlay="deployment-files" className="max-h-[340px] space-y-1 overflow-y-auto pr-1">
        {groups.map((group) => {
          const owner = ownerNames[group.owner] ?? group.owner
          const all = (resolution: Resolution) => group.files.every((file) => (choices[file.destination] ?? (file.status === "resolved" ? "skip" : undefined)) === resolution)
          return <section key={group.owner} aria-label={`Conflicts with ${owner}`} className="space-y-1 rounded-lg border border-white/10 p-2">
            <div className="flex flex-wrap items-center justify-between gap-2"><div><p className="text-sm font-medium">{owner} vs {name}</p><p className="text-xs text-muted-foreground">{group.files.length} conflicting {group.files.length === 1 ? "file" : "files"} · choose a winner for all, then override individual files below.</p></div><div className="flex flex-wrap gap-1"><Button size="sm" variant={all("skip") ? "default" : "outline"} aria-pressed={all("skip")} disabled={busy} onClick={() => group.files.forEach((file) => onChoose(file.destination, "skip"))}>Use {owner} for all</Button><Button size="sm" variant={all("backup_replace") ? "default" : "outline"} aria-pressed={all("backup_replace")} disabled={busy} onClick={() => group.files.forEach((file) => onChoose(file.destination, "backup_replace"))}>Use {name} for all</Button></div></div>
            {group.files.map((file) => <PlannedFile key={file.destination} file={file} choice={choices[file.destination]} current={name} owner={owner} disabled={busy} onChoose={(resolution) => onChoose(file.destination, resolution)} />)}
          </section>
        })}
        {visible.filter((file) => !grouped.has(file.destination)).map((file) => <PlannedFile key={file.destination} file={file} choice={choices[file.destination]} current={name} owner={file.owner ? ownerNames[file.owner] ?? file.owner : undefined} disabled={busy} onChoose={(resolution) => onChoose(file.destination, resolution)} />)}
        {visible.length === 0 && <p className="text-sm text-muted-foreground">No files need to change.</p>}
      </div>
      <div className="flex justify-end gap-2">
        <Button variant="outline" onClick={onClose} disabled={busy}>Cancel</Button>
        <Button variant="outline" disabled={busy} onClick={onDeployAll}>Deploy all</Button>
        <Button disabled={busy || unresolved || unsafe} onClick={onApply} className="bg-theme-accent text-theme-accent-foreground hover:bg-theme-accent-hover">{busy ? "Applying..." : enabling ? "Enable mod" : "Apply deployment"}</Button>
      </div>
    </div>
  </Modal>
}

function PlannedFile({ file, choice, current, owner, disabled, onChoose }: { file: PlanFile; choice?: Resolution; current: string; owner?: string; disabled: boolean; onChoose: (resolution: Resolution) => void }) {
  const guidance = conflictGuidance(file, current, owner)
  return <div className="grid gap-2 rounded-lg border border-white/8 bg-white/[0.02] p-2 md:grid-cols-[1fr_230px]">
    <div className="min-w-0">
      <p className="truncate text-sm font-medium" title={file.destination}>{file.destination}</p>
      <p className="mt-1 text-xs text-muted-foreground">{file.detail} {file.owner ? `Owner: ${file.owner}. ` : ""}{file.remove ? "Removal." : modeLabels[file.mode]}</p>
      {guidance && <div className="mt-2 space-y-1">
        <p className="text-xs font-medium text-amber-100">{guidance.title}</p>
        <p className="text-xs text-amber-100/75">{guidance.explanation}</p>
        {guidance.options.map((option) => <p key={option.value} className="text-xs text-muted-foreground"><span className="font-medium">{option.label}:</span> {option.detail}</p>)}
      </div>}
    </div>
    {file.status !== "unsafe" && (!file.excluded || file.remove) && <select aria-label={`Resolution for ${file.destination}`} disabled={disabled} className="h-8 rounded-lg border border-input bg-card px-2 text-xs" value={choice ?? ""} onChange={(event) => onChoose(event.target.value as Resolution)}>
      <option value="">{file.status === "ready" ? "Include file" : file.status === "resolved" ? "Keep current owner" : "Choose resolution"}</option>
      {guidance ? guidance.options.map((option) => <option key={option.value} value={option.value}>{option.label}</option>) : <option value="skip">Skip file</option>}
    </select>}
  </div>
}
