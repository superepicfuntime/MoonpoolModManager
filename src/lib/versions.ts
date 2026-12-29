export function importVersion(inspected: string | null | undefined, linked: string | null | undefined): string {
  const tag = linked?.trim().replace(/^v(?=\d)/i, "")
  if (tag && /^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(tag)) return tag
  return inspected ?? tag ?? ""
}

export function folderVersion(inspected: string | null | undefined, current: string | null | undefined, suggested: string | null | undefined, existing: string[] = []): string {
  const key = (value: string) => value.trim().replace(/^v(?=\d)/i, "").replace(/-VISE$/i, "").toLowerCase()
  const used = new Set(existing.map(key))
  const parsed = inspected?.trim() ?? ""
  const active = current?.trim() ?? ""
  if (parsed && key(parsed) !== key(active) && !used.has(key(parsed))) return parsed
  const candidate = suggested?.trim() ?? ""
  if (candidate && key(candidate) !== key(active) && !used.has(key(candidate))) return candidate
  const base = active || parsed
  const semver = /^v?(\d+)\.(\d+)\.(\d+)(?:[-+].*)?$/i.exec(base)
  if (semver) {
    let patch = Number(semver[3])
    let next = `${semver[1]}.${semver[2]}.${patch + 1}`
    while (used.has(key(next)) || key(next) === key(base)) next = `${semver[1]}.${semver[2]}.${++patch + 1}`
    return next
  }
  if (/^\d+$/.test(base)) {
    let value = Number(base)
    let next = String(value + 1)
    while (used.has(key(next))) next = String(++value + 1)
    return next
  }
  return candidate && !used.has(key(candidate)) ? candidate : ""
}
