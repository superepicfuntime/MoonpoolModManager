import { errorMessage } from "./errors.ts"

type Dependency = { id: string }
type Deployment = { mod: { id: string }; plan?: { warnings: Dependency[] } }

export function deploymentActionLabel(status: string): "Enable" | "Deploy" {
  return status === "disabled" ? "Enable" : "Deploy"
}

export function orderDeployments<T extends Deployment>(items: T[], selected: Record<string, boolean>): T[] {
  const candidates = items.filter((item) => selected[item.mod.id] && item.plan)
  const byId = new Map(candidates.map((item) => [item.mod.id, item]))
  const visited = new Set<string>()
  const visiting = new Set<string>()
  const ordered: T[] = []
  function visit(item: T) {
    if (visited.has(item.mod.id) || visiting.has(item.mod.id)) return
    visiting.add(item.mod.id)
    for (const warning of item.plan?.warnings ?? []) {
      const dependency = byId.get(warning.id)
      if (dependency) visit(dependency)
    }
    visiting.delete(item.mod.id)
    visited.add(item.mod.id)
    ordered.push(item)
  }
  for (const item of candidates) visit(item)
  return ordered
}

export async function runDisableAll(ids: string[], disable: (id: string) => Promise<void>, progress: (done: number, total: number) => void): Promise<Array<{ id: string; error: string }>> {
  const failures: Array<{ id: string; error: string }> = []
  progress(0, ids.length)
  for (const [index, id] of ids.entries()) {
    try { await disable(id) } catch (error) { failures.push({ id, error: errorMessage(error) }) }
    progress(index + 1, ids.length)
  }
  return failures
}

/** Enables mods in dependency order; a blocked or failed mod never stops the others. */
export async function enablePlanned<T extends Deployment>(items: T[], enable: (item: T) => Promise<void>, blocked: (item: T) => string | null, progress: (done: number, total: number) => void): Promise<{ applied: number; failures: Array<{ id: string; error: string }> }> {
  const failures: Array<{ id: string; error: string }> = []
  const ready = items.filter((item) => {
    const error = blocked(item)
    if (error) failures.push({ id: item.mod.id, error })
    return !error
  })
  const ordered = orderDeployments(ready, Object.fromEntries(ready.map((item) => [item.mod.id, true])))
  let applied = 0
  for (const [index, item] of ordered.entries()) {
    try { await enable(item); applied += 1 } catch (error) { failures.push({ id: item.mod.id, error: errorMessage(error) }) }
    progress(index + 1, ordered.length)
  }
  return { applied, failures }
}

export async function deploySelectedMods<T extends { mod: { id: string } }>(items: T[], applied: Record<string, boolean>, deploy: (item: T) => Promise<void>, onApplied: (id: string) => void): Promise<{ id: string; error: string } | null> {
  for (const item of items) {
    if (applied[item.mod.id]) continue
    try { await deploy(item) } catch (error) { return { id: item.mod.id, error: errorMessage(error) } }
    onApplied(item.mod.id)
  }
  return null
}
