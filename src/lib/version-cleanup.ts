import { errorMessage } from "./errors.ts"

export function removableVersions(versions: Array<{ version: string; status: string }>, selected: string): string[] {
  return versions.filter((item) => item.version !== selected && item.status !== "enabled").map((item) => item.version)
}

export async function removeOldVersions(modId: string, versions: string[], remove: (modId: string, version: string, confirm: boolean) => Promise<void>): Promise<Array<{ version: string; error: string }>> {
  const failures: Array<{ version: string; error: string }> = []
  for (const version of versions) {
    try { await remove(modId, version, true) } catch (error) { failures.push({ version, error: errorMessage(error) }) }
  }
  return failures
}
