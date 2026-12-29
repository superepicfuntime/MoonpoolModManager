import { command } from "@/lib/settings"
import type { DependencyWarning } from "@/lib/dependencies"

export type PlanStatus = "ready" | "unowned" | "edited" | "other_mod" | "unsafe" | "excluded" | "preserved"
export type Mode = "hard_link" | "hard_link_only" | "copy" | "symlink"
export type Resolution = "backup_replace" | "skip" | "keep" | "remove_excluded"

export type PlanFile = {
  destination: string
  status: PlanStatus
  owner: string | null
  mode: Mode
  existingHash: string | null
  detail: string
  remove: boolean
  excluded: boolean
  changed?: boolean
  automatic?: boolean
}

export type DeploymentPlan = { modId: string; version: string; files: PlanFile[]; warnings: DependencyWarning[]; directories?: string[] }

export type ApplyRequest = {
  modId: string
  version: string
  resolutions: Array<{ destination: string; action: Resolution; observedHash: string | null }>
}

export type DeploymentResult = { hardLinks: number; copies: number; symlinks: number; removed: number }
export type StagingIssue = { relative: string; destination: string | null; status: "changed" | "missing" | "unsafe"; expectedHash: string; currentHash: string | null }
export type OwnershipClaim = { modId: string; name: string; version: string; status: string }
export type OwnershipConflict = { destination: string; owner: OwnershipClaim | null; claimants: OwnershipClaim[] }

export function planDeployment(modId: string, version: string): Promise<DeploymentPlan> {
  return command<DeploymentPlan>("plan_deployment", { modId, version })
}

export function verifyDeployments(): Promise<Record<string, string[]>> {
  return command<Record<string, string[]>>("verify_deployments")
}

export function getOwnershipConflicts(): Promise<OwnershipConflict[]> {
  return command<OwnershipConflict[]>("get_ownership_conflicts")
}

export function getStagingIssues(modId: string, version: string): Promise<StagingIssue[]> {
  return command<StagingIssue[]>("staging_issues", { modId, version })
}

export function resetStaging(modId: string, version: string, confirm: boolean): Promise<number> {
  return command<number>("reset_staging", { modId, version, confirm })
}

export function applyDeployment(request: ApplyRequest): Promise<DeploymentResult> {
  return command<DeploymentResult>("apply_deployment", { request })
}

export function disableMod(modId: string, keepEdits = false): Promise<void> {
  return command<void>("disable_mod", { modId, keepEdits })
}
