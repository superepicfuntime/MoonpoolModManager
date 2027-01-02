/** Runs one call at a time; callers can opt out of queuing a follow-up. */
export function coalesce(run: () => Promise<void>): (followUp?: boolean) => Promise<void> {
  let running: Promise<void> | null = null
  let queued: Promise<void> | null = null
  function start(): Promise<void> {
    const current = run().finally(() => { if (running === current) running = null })
    running = current
    return current
  }
  return (followUp = true) => {
    if (!running) return start()
    if (!followUp) return queued ?? running
    queued ??= running.catch(() => undefined).then(() => { queued = null; return start() })
    return queued
  }
}
