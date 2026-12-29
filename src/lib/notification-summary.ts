export function notificationSummary(message: string, limit = 64): string {
  const parts = message.split(/; |\n+/).map((part) => part.trim()).filter(Boolean)
  const first = parts[0] ?? ""
  if (first.includes(". Hard links:")) return `${first.split(". Hard links:")[0]}.`
  if (first.includes(". Original backups")) return `${first.split(". Original backups")[0]}.`
  if (parts.length > 1) {
    const suffix = ` (+${parts.length - 1} more)`
    return `${first.length > limit - suffix.length ? `${first.slice(0, limit - suffix.length - 1)}…` : first}${suffix}`
  }
  return first.length > limit ? `${first.slice(0, limit - 1)}…` : first
}
