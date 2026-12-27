/** Runs one call at a time; calls made meanwhile share a single follow-up run. */
export function coalesce(run: () => Promise<void>): () => Promise<void> {
  let running: Promise<void> | null = null
  let queued: Promise<void> | null = null
  function start(): Promise<void> {
    const current = run().finally(() => { if (running === current) running = null })
    running = current
    return current
  }
  return () => {
    if (!running) return start()
    queued ??= running.catch(() => undefined).then(() => { queued = null; return start() })
    return queued
  }
}
