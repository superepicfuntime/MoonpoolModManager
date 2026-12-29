import { Button } from "@/components/ui/button"
import { Modal } from "@/components/ui/modal"
import type { StagingIssue } from "@/lib/deployment"
import type { CatalogMod } from "@/lib/imports"
import { ErrorNotice } from "@/components/error-notice"

const issueLabels: Record<StagingIssue["status"], string> = {
  changed: "staged file changed",
  missing: "staged file missing",
  unsafe: "unsafe staged file",
}

type FileReviewDialogProps = {
  mod: CatalogMod
  version: string
  loading: boolean
  busy: boolean
  error: string | null
  deploymentIssues: string[]
  stagingIssues: StagingIssue[]
  onReset: () => void
  onReviewDeployment: () => void
  onClose: () => void
}

export function FileReviewDialog({ mod, version, loading, busy, error, deploymentIssues, stagingIssues, onReset, onReviewDeployment, onClose }: FileReviewDialogProps) {
  return <Modal open title={`Review files: ${mod.name} ${version}`} description="Review game and staging issues. Reset only restores files that match their recorded hashes." onClose={() => { if (!busy) onClose() }}>
    <div className="space-y-3">
      {loading && <p role="status" className="text-sm text-muted-foreground">Checking staged files…</p>}
      {error && <ErrorNotice source="Library file review" modId={mod.id} message={error} />}
      {deploymentIssues.map((issue) => <p key={issue} className="text-sm text-amber-100">{issue}</p>)}
      {!loading && stagingIssues.length === 0 && !error && <p className="text-sm text-muted-foreground">Staged files match their recorded hashes.</p>}
      {stagingIssues.map((issue) => <div key={issue.relative} className="rounded-lg border border-amber-300/20 bg-amber-300/8 p-3 text-sm">
        <p className="font-medium text-amber-100">{issue.relative}: {issueLabels[issue.status]}</p>
        <p className="mt-1 text-xs text-muted-foreground">Expected hash: {issue.expectedHash}</p>
        {issue.currentHash && <p className="text-xs text-muted-foreground">Current hash: {issue.currentHash}</p>}
      </div>)}
      <p className="text-xs text-muted-foreground">Reset uses a matching original archive, folder source, managed game copy, or backup. It never overwrites game files. If no matching copy is available, re-import a known-good version.</p>
      <div className="flex justify-end gap-2">
        <Button variant="outline" disabled={busy} onClick={onClose}>Close</Button>
        <Button variant="outline" disabled={busy || loading || stagingIssues.length === 0} onClick={onReset}>Reset staging files</Button>
        <Button disabled={busy || loading} onClick={onReviewDeployment}>Deploy</Button>
      </div>
    </div>
  </Modal>
}
