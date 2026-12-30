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
  const base = active || parsed
  const semantic = /^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+([0-9A-Za-z.-]+))?$/i.exec(base)
  const parsedSemantic = /^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+([0-9A-Za-z.-]+))?$/i.exec(parsed)
  const repeatedBase = semantic && parsedSemantic && semantic[1] === parsedSemantic[1] && semantic[2] === parsedSemantic[2] && semantic[3] === parsedSemantic[3] && semantic[4] && (!parsedSemantic[4] ? /^\d+$/.test(semantic[4]) : semantic[4].startsWith(`${parsedSemantic[4]}-`) && /^\d+$/.test(semantic[4].slice(parsedSemantic[4].length + 1)))
  if (parsed && key(parsed) !== key(active) && !used.has(key(parsed)) && !repeatedBase) return parsed
  const candidate = suggested?.trim() ?? ""
  const candidateSemantic = /^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+([0-9A-Za-z.-]+))?$/i.exec(candidate)
  const legacyPatch = semantic && candidateSemantic && semantic[1] === candidateSemantic[1] && semantic[2] === candidateSemantic[2] && !candidateSemantic[4] && (Number(candidateSemantic[3]) > Number(semantic[3]) || candidateSemantic[3] === semantic[3] && semantic[4])
  if (candidate && key(candidate) !== key(active) && !used.has(key(candidate)) && !legacyPatch) return candidate
  if (semantic) {
    const pre = semantic[4] ?? ""
    const iterator = /(?:^|-)(\d+)$/.exec(pre)
    const prefix = iterator ? pre.slice(0, iterator.index) : pre
    let value = iterator ? Number(iterator[1]) : 0
    const build = semantic[5] ? `+${semantic[5]}` : ""
    let next = ""
    do {
      value++
      const nextPre = prefix ? `${prefix}-${value}` : String(value)
      next = `${semantic[1]}.${semantic[2]}.${semantic[3]}-${nextPre}${build}`
    } while (used.has(key(next)) || key(next) === key(base))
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
