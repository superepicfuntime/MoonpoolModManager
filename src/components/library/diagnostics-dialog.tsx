import { Button } from "@/components/ui/button"
import { Modal } from "@/components/ui/modal"
import { dependencyIssueLabel, type DependencySuggestion, type DependencyWarning } from "@/lib/dependencies"
import { ownershipGroups, type OwnershipConflict } from "@/lib/deployment"
import type { CatalogMod } from "@/lib/imports"
import { ErrorNotice } from "@/components/error-notice"
import { Notice } from "@/components/notice"

type DiagnosticsDialogProps = {
  ownership: OwnershipConflict[]
  issues: Record<string, DependencyWarning[]>
  mods: CatalogMod[]
  loading: boolean
  error: string | null
  notice: string | null
  onEdit: (mod: CatalogMod) => void
  onReview: (mod: CatalogMod, version: string) => void
  onDeploy: (mod: CatalogMod, version: string) => void
  onUse: (mod: CatalogMod, warning: DependencyWarning, suggestion: DependencySuggestion) => void
  onDismissNotice: () => void
  onClose: () => void
}

export function DiagnosticsDialog({ ownership, issues, mods, loading, error, notice, onEdit, onReview, onDeploy, onUse, onDismissNotice, onClose }: DiagnosticsDialogProps) {
  const find = (id: string) => mods.find((mod) => mod.id === id)
  const dependencyMods = mods.filter((mod) => issues[mod.id]?.length)
  const unresolved = ownership.filter((conflict) => !conflict.resolved)
  const resolved = ownership.filter((conflict) => conflict.resolvedClaimants?.length)
  const activeGroups = ownershipGroups(unresolved)
  const resolvedGroups = ownershipGroups(resolved)
  return <Modal open title="Conflicts & Dependencies" description="Review overlapping destinations and compatible staged versions before deploying. Nothing changes until you choose an action." onClose={onClose}>
    <div className="space-y-5">
      {error && <ErrorNotice source="Library diagnostics" message={error} />}
      {notice && <Notice message={notice} onDismiss={onDismissNotice} />}
      {loading && <p role="status" className="text-sm text-muted-foreground">Checking ownership and dependencies…</p>}
      <section className="space-y-2">
        <h3 className="text-sm font-semibold">Overlapping file ownership</h3>
        {!loading && unresolved.length === 0 && <p className="text-xs text-muted-foreground">No unresolved overlapping destinations were found.</p>}
        {activeGroups.map((group) => <section key={group.key} className="space-y-2 rounded-lg border border-white/8 p-3"><h4 className="text-sm font-medium">{group.label} <span className="text-xs text-muted-foreground">({group.conflicts.length} {group.conflicts.length === 1 ? "file" : "files"})</span></h4>
          {group.conflicts.length > 1 && <div className="flex flex-wrap gap-2">{[...new Map(group.conflicts.flatMap((conflict) => conflict.claimants.filter((claim) => claim.modId !== conflict.owner?.modId && !conflict.resolvedClaimants?.includes(claim.modId)).map((claim) => [claim.modId, claim] as const))).values()].map((claim) => { const mod = find(claim.modId); return mod && <Button key={claim.modId} size="sm" variant="outline" onClick={() => onReview(mod, claim.version)}>Review all conflicts for {claim.name}</Button> })}</div>}
          {group.conflicts.map((conflict) => <div key={conflict.destination} className="space-y-2 border-t border-white/8 pt-2">
          <p className="break-all text-sm font-medium">{conflict.destination}</p>
          <p className="text-xs text-muted-foreground">{conflict.owner ? `Current owner: ${conflict.owner.name} ${conflict.owner.version}.` : "No mod currently owns this destination; multiple staged mods claim it."}</p>
          {conflict.claimants.filter((claim) => claim.modId !== conflict.owner?.modId && !conflict.resolvedClaimants?.includes(claim.modId)).map((claim) => { const mod = find(claim.modId); return <div key={claim.modId} className="flex flex-wrap items-center justify-between gap-2 text-xs"><span>{claim.name} {claim.version} · {claim.status}</span>{mod && group.conflicts.length === 1 && <div className="flex gap-2"><Button size="sm" variant="outline" onClick={() => onEdit(mod)}>Edit {claim.name}</Button>{conflict.owner && <Button size="sm" variant="outline" onClick={() => onReview(mod, claim.version)}>Review {claim.name}</Button>}</div>}</div> })}
        </div>)}</section>)}
      </section>
      {resolved.length > 0 && <details className="space-y-2 rounded-lg border border-white/8 p-3 text-xs">
        <summary className="cursor-pointer text-sm font-medium">Resolved conflicts ({resolved.reduce((count, conflict) => count + (conflict.resolvedClaimants?.length ?? 0), 0)})</summary>
        <div className="mt-2 space-y-2">{resolvedGroups.map((group) => <section key={group.key} className="space-y-2 border-t border-white/8 pt-2"><h4 className="text-sm font-medium">{group.label}</h4>{group.conflicts.map((conflict) => <div key={conflict.destination} className="space-y-1">
          <p className="break-all font-medium">{conflict.destination}</p>
          <p className="text-muted-foreground">Current owner: {conflict.owner?.name ?? "Unknown"}</p>
          {conflict.claimants.filter((claim) => conflict.resolvedClaimants?.includes(claim.modId)).map((claim) => { const mod = find(claim.modId); return <div key={claim.modId} className="flex flex-wrap items-center justify-between gap-2"><span>{claim.name} {claim.version} · resolved</span>{mod && <Button size="sm" variant="outline" onClick={() => onReview(mod, claim.version)}>Change resolution for {claim.name}</Button>}</div> })}
        </div>)}</section>)}</div>
      </details>}
      <section className="space-y-2">
        <h3 className="text-sm font-semibold">Dependency issues</h3>
        {!loading && dependencyMods.length === 0 && <p className="text-xs text-muted-foreground">No dependency issues were found.</p>}
        {dependencyMods.map((mod) => <div key={mod.id} className="space-y-3 rounded-lg border border-white/8 p-3">
          <p className="text-sm font-medium">{mod.name} · {mod.version}</p>
          {issues[mod.id].map((warning) => <div key={warning.id} className="space-y-2">
            <p className="text-xs font-medium text-amber-100">{dependencyIssueLabel(warning)}: {warning.id}{warning.range ? ` (${warning.range})` : ""}</p>
            <p className="text-xs text-muted-foreground">{warning.detail}</p>
            {warning.suggestions?.length ? <div className="space-y-2">{warning.suggestions.map((suggestion) => { const candidate = find(suggestion.modId); return <div key={`${suggestion.modId}:${suggestion.version}`} className="flex flex-wrap items-center justify-between gap-2 text-xs"><span>{suggestion.name} {suggestion.version} · {suggestion.status}{suggestion.modId.toLowerCase() !== warning.id.toLowerCase() ? ` · ID: ${suggestion.modId}` : ""}</span><div className="flex gap-2">{suggestion.modId.toLowerCase() !== warning.id.toLowerCase() && <Button size="sm" variant="outline" onClick={() => onUse(mod, warning, suggestion)}>Use {suggestion.modId}</Button>}{suggestion.status !== "enabled" && candidate && <Button size="sm" variant="outline" onClick={() => onDeploy(candidate, suggestion.version)}>Deploy {suggestion.name} {suggestion.version}</Button>}</div></div> })}</div> : <p className="text-xs text-muted-foreground">No compatible staged version was found.</p>}
          </div>)}
          <Button size="sm" variant="outline" onClick={() => onEdit(mod)}>Edit dependencies for {mod.name}</Button>
        </div>)}
      </section>
    </div>
  </Modal>
}
