export function importVersion(inspected: string | null | undefined, linked: string | null | undefined): string {
  const tag = linked?.trim().replace(/^v(?=\d)/i, "")
  if (tag && /^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(tag)) return tag
  return inspected ?? tag ?? ""
}
