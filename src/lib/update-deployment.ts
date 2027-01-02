import { planDeployment, runAutomaticDeployment, type DeploymentPlan } from "./deployment.ts"

export type UpdateDeployment = { deployed: boolean; conflict: boolean; detail?: string }

export function updateDeploymentConflict(plan: DeploymentPlan): boolean {
  return plan.files.some((file) => ["unowned", "edited", "other_mod", "unsafe"].includes(file.status) || (file.excluded && file.remove))
}

export async function deployUpdatedMod(modId: string, version: string, wasDeployed: boolean): Promise<UpdateDeployment> {
  if (!wasDeployed) return { deployed: false, conflict: false }
  return runAutomaticDeployment(modId, async (apply) => {
    const plan = await planDeployment(modId, version)
    if (updateDeploymentConflict(plan)) return { deployed: false, conflict: true, detail: plan.files.filter((file) => ["unowned", "edited", "other_mod", "unsafe"].includes(file.status) || (file.excluded && file.remove)).map((file) => file.destination).join(", ") }
    await apply({ modId, version, resolutions: [] })
    return { deployed: true, conflict: false }
  })
}

export function updateDeploymentMessage(name: string, version: string, result: UpdateDeployment, disabled = false): string {
  return result.deployed ? `Updated and deployed ${name} ${version}.` : result.conflict ? `Staged ${name} ${version}; review conflicts for ${result.detail}.` : disabled ? `Updated ${name} ${version}. It remains disabled.` : `Staged ${name} ${version}. Deploy it from Library when ready.`
}
