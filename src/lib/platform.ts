export function linuxAsset(name: string | undefined | null): boolean {
  const text = (name ?? "").toLowerCase()
  const tokens = text.split(/[^a-z0-9]+/)
  if (tokens.some((token) => ["windows","win","win64","win32"].includes(token))) return false
  return tokens.some((token) => ["linux","linux64","ubuntu","debian","fedora","archlinux","appimage"].includes(token)) || text.endsWith(".so")
}

export function runnerName(target: string | null | undefined): string | null {
  const value = (target ?? "").toLowerCase().split("\\").join("/")
  if (value.includes("tequila")) return "Tequila"
  if (value.includes("vodka")) return "Vodka"
  if (value.includes("larp")) return "LARP"
  if (/(?:^|[/_. -])lmb(?:[/_. -]|$)/.test(value)) return "LMB"
  return null
}

export function runnerCompatibility(runners: string[] | undefined, target: string | null | undefined): string | null {
  const current=runnerName(target)
  if (!runners?.length) return current ? `Runner compatibility not listed for ${current}` : null
  if (!current) return `Runners listed: ${runners.join(", ")}`
  if (runners.some((runner)=>runner.toLowerCase()===current.toLowerCase())) return `Confirmed for ${current}`
  return `Not confirmed for ${current}; listed: ${runners.join(", ")}`
}
