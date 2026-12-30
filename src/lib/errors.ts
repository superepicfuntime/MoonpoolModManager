export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}

export function minorError(message: string): boolean {
  return /invalid (?:mod|dependency|exclusion|path|folder|game|staging|version|source|configuration)|enter (?:an? |a valid |the )|choose (?:an? |a valid |the )|must (?:be|have|begin|contain)|already (?:exists|staged)|duplicate (?:dependency|staged file)|reserved for|multiple files map|cannot have both|choose either|not a (?:regular|folder)|unsafe relative path/i.test(message) && !/could not|failed|permission denied|access denied|not found/i.test(message)
}
