import { command } from "@/lib/settings"

export type Dependency = { id: string; range: string | null }
export type DependencySuggestion = { modId: string; name: string; version: string; status: string }
export type DependencyWarning = { id: string; range: string | null; status: "missing" | "disabled" | "unavailable" | "incompatible" | "manual"; detail: string; suggestions?: DependencySuggestion[] }

export function getDependencyIssues(): Promise<Record<string, DependencyWarning[]>> {
  return command<Record<string, DependencyWarning[]>>("get_dependency_issues")
}

export function dependencyIssueLabel(warning: DependencyWarning): string {
  if (warning.status === "missing") return "Missing dependency"
  if (warning.status === "disabled") return "Disabled dependency"
  if (warning.status === "unavailable") return "Unavailable dependency"
  if (warning.status === "incompatible") return "Incompatible dependency"
  return "Dependency needs review"
}

export function getDependencies(modId: string, version: string): Promise<Dependency[]> {
  return command<Dependency[]>("get_dependencies", { modId, version })
}

export function setDependencies(modId: string, version: string, dependencies: Dependency[]): Promise<void> {
  return command<void>("set_dependencies", { modId, version, dependencies })
}

export function formatDependencies(dependencies: Dependency[]): string {
  return dependencies.map((dependency) => dependency.range ? `${dependency.id}|${dependency.range}` : dependency.id).join("\n")
}

export function parseDependencies(text: string): Dependency[] {
  return text.split("\n").map((line) => line.trim()).filter((line) => line && line !== "|").map((line) => {
    const [id, ...range] = line.split("|")
    return { id: id.trim(), range: range.join("|").trim() || null }
  })
}
