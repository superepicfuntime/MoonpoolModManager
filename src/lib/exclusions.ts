import { command } from "@/lib/settings"

export type Exclusions = { global: string[]; modPatterns: string[] }

export function getExclusions(modId: string | null = null): Promise<Exclusions> {
  return command<Exclusions>("get_exclusions", { modId })
}

export function setExclusions(modId: string | null, patterns: string[]): Promise<void> {
  return command<void>("set_exclusions", { modId, patterns })
}

export function parseExclusions(text: string): string[] {
  return text.split("\n").map((line) => line.trim()).filter(Boolean)
}
