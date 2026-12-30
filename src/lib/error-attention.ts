export type ErrorCursor = { lastSeenAt: string; id: number }
type ErrorEntry = ErrorCursor & { minor?: boolean }

export function latestError(errors: ErrorEntry[]): ErrorCursor | null {
  return errors.reduce<ErrorCursor | null>((latest, error) => !latest || error.lastSeenAt > latest.lastSeenAt || (error.lastSeenAt === latest.lastSeenAt && error.id > latest.id) ? { lastSeenAt: error.lastSeenAt, id: error.id } : latest, null)
}

export function unreadErrors(errors: ErrorEntry[], cursor: ErrorCursor | null): number {
  return errors.filter((error) => !error.minor && (!cursor || error.lastSeenAt > cursor.lastSeenAt || (error.lastSeenAt === cursor.lastSeenAt && error.id > cursor.id))).length
}

export function readErrorCursor(value: string | null): ErrorCursor | null {
  if (!value) return null
  try {
    const cursor: unknown = JSON.parse(value)
    if (typeof cursor === "object" && cursor !== null && "lastSeenAt" in cursor && typeof cursor.lastSeenAt === "string" && "id" in cursor && typeof cursor.id === "number") return { lastSeenAt: cursor.lastSeenAt, id: cursor.id }
  } catch { return null }
  return null
}
