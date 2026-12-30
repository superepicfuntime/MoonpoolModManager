import { command } from "./settings.ts"
import type { DependencyWarning } from "./dependencies.ts"

export type PlanStatus = "ready" | "unowned" | "edited" | "other_mod" | "resolved" | "unsafe" | "excluded" | "preserved"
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
export type OwnershipConflict = { destination: string; owner: OwnershipClaim | null; claimants: OwnershipClaim[]; resolved?: boolean; resolvedClaimants?: string[] }

let activeDeployments = 0
const deploymentListeners = new Set<(active: boolean) => void>()
const activeMods = new Set<string>()
const automaticMods = new Set<string>()
const modListeners = new Set<(mods: ReadonlySet<string>) => void>()

function notifyMods() {
  const mods = new Set([...activeMods, ...automaticMods])
  for (const listener of modListeners) listener(mods)
}

export function subscribeDeploymentActivity(listener: (active: boolean) => void): () => void {
  deploymentListeners.add(listener)
  listener(activeDeployments > 0)
  return () => { deploymentListeners.delete(listener) }
}

export function subscribeModDeployments(listener: (mods: ReadonlySet<string>) => void): () => void {
  modListeners.add(listener)
  listener(new Set([...activeMods, ...automaticMods]))
  return () => { modListeners.delete(listener) }
}

export function isModDeploying(modId: string): boolean { return activeMods.has(modId.toLowerCase()) || automaticMods.has(modId.toLowerCase()) }

export function isDeploymentActive(): boolean { return activeDeployments > 0 }

export async function runAutomaticDeployment<T>(modId: string, operation: (apply: typeof applyDeployment) => Promise<T>): Promise<T> {
  const key = modId.toLowerCase()
  if (isModDeploying(key)) throw new Error(`${modId} is already being deployed; wait for the current deployment to finish.`)
  automaticMods.add(key)
  notifyMods()
  activeDeployments++
  if (activeDeployments === 1) for (const listener of deploymentListeners) listener(true)
  try { return await operation(performDeployment) } finally {
    automaticMods.delete(key)
    notifyMods()
    activeDeployments--
    if (!activeDeployments) for (const listener of deploymentListeners) listener(false)
  }
}

export function conflictGroups(files: PlanFile[]): Array<{ owner: string; files: PlanFile[] }> {
  const groups = new Map<string, PlanFile[]>()
  for (const file of files) {
    if (!file.owner || (file.status !== "other_mod" && file.status !== "resolved")) continue
    const items = groups.get(file.owner) ?? []
    items.push(file)
    groups.set(file.owner, items)
  }
  return [...groups].map(([owner, files]) => ({ owner, files })).sort((a, b) => a.owner.localeCompare(b.owner))
}

export function ownershipGroups(conflicts: OwnershipConflict[]): Array<{ key: string; label: string; conflicts: OwnershipConflict[] }> {
  const groups = new Map<string, OwnershipConflict[]>()
  for (const conflict of conflicts) {
    const key = conflict.owner?.modId ?? conflict.claimants.map((claim) => claim.modId).sort().join("|")
    const items = groups.get(key) ?? []
    items.push(conflict)
    groups.set(key, items)
  }
  return [...groups].map(([key, conflicts]) => {
    const owner = conflicts[0].owner
    const others = [...new Map(conflicts.flatMap((conflict) => conflict.claimants.filter((claim) => claim.modId !== owner?.modId).map((claim) => [claim.modId, claim.name] as const))).values()]
    return { key, label: owner ? `${owner.name}${others.length ? ` vs ${others.join(", ")}` : ""}` : others.join(" vs "), conflicts }
  }).sort((a, b) => a.label.localeCompare(b.label))
}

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

export async function applyDeployment(request: ApplyRequest): Promise<DeploymentResult> {
  const key = request.modId.toLowerCase()
  if (isModDeploying(key)) throw new Error(`${request.modId} is already being deployed; wait for the current deployment to finish.`)
  return performDeployment(request)
}

async function performDeployment(request: ApplyRequest): Promise<DeploymentResult> {
  const key = request.modId.toLowerCase()
  if (activeMods.has(key)) throw new Error(`${request.modId} is already being deployed; wait for the current deployment to finish.`)
  activeMods.add(key)
  notifyMods()
  activeDeployments++
  if (activeDeployments === 1) for (const listener of deploymentListeners) listener(true)
  try { return await command<DeploymentResult>("apply_deployment", { request }) }
  finally {
    activeMods.delete(key)
    notifyMods()
    activeDeployments--
    if (!activeDeployments) for (const listener of deploymentListeners) listener(false)
  }
}

export function disableMod(modId: string, keepEdits = false): Promise<void> {
  return command<void>("disable_mod", { modId, keepEdits })
}
