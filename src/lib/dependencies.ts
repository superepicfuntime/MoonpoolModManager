import { command } from "./settings.ts"

export type Dependency = { id: string; range: string | null; optional?: boolean }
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
  return dependencies.map((dependency) => `${dependency.id}|${dependency.range ?? ""}${dependency.optional ? "|optional" : ""}`).join("\n")
}

export function parseDependencies(text: string): Dependency[] {
  return text.split("\n").map((line) => line.trim()).filter((line) => line && line !== "|").map((line) => {
    const [id, range, optional] = line.split("|")
    return { id: id.trim(), range: range?.trim() || null, ...(optional==="optional" ? {optional:true} : {}) }
  })
}

export type DependencyBounds = { minimum: string; maximum: string; minOperator: ">=" | ">"; maxOperator: "<=" | "<"; advanced: boolean }

export function dependencyBounds(range: string): DependencyBounds {
  const bounds: DependencyBounds = { minimum: "", maximum: "", minOperator: ">=", maxOperator: "<=", advanced: false }
  if (!range.trim()) return bounds
  const tokens = range.trim().split(/[\s,]+/).filter(Boolean)
  const values = { ...bounds }
  for (const token of tokens) {
    const match = /^(>=|>|<=|<)(\S+)$/.exec(token)
    if (!match) return { ...bounds, advanced: true }
    if (match[1] === ">=" || match[1] === ">") {
      if (values.minimum) return { ...bounds, advanced: true }
      values.minimum = match[2]; values.minOperator = match[1]
    } else if (match[1] === "<=" || match[1] === "<") {
      if (values.maximum) return { ...bounds, advanced: true }
      values.maximum = match[2]; values.maxOperator = match[1]
    } else return { ...bounds, advanced: true }
  }
  return values
}

export function dependencyRange(minimum: string, maximum: string, minOperator = ">=", maxOperator = "<="): string {
  return [minimum.trim() ? `${minOperator}${minimum.trim()}` : "", maximum.trim() ? `${maxOperator}${maximum.trim()}` : ""].filter(Boolean).join(", ")
}
