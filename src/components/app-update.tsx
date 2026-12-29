import { useCallback, useEffect, useState } from "react"
import { openUrl } from "@tauri-apps/plugin-opener"

import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { checkAppUpdate, downloadAppUpdate, getAppUpdateError, installAppUpdate, type AppUpdate } from "@/lib/app-update"
import { errorMessage } from "@/lib/errors"
import { ErrorNotice } from "@/components/error-notice"
import { Notice } from "@/components/notice"

export function useAppUpdate() {
  const [update, setUpdate] = useState<AppUpdate | null>(null)
  const [checking, setChecking] = useState(false)
  const [busy, setBusy] = useState(false)
  const [prepared, setPrepared] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [message, setMessage] = useState<string | null>(null)

  const check = useCallback(async () => {
    setChecking(true)
    setMessage(null)
    try {
      const next = await checkAppUpdate()
      setUpdate(next)
      setError(null)
      if (!next) setMessage("Moonpool is up to date.")
    } catch (error) { setError(errorMessage(error)) } finally { setChecking(false) }
  }, [])

  useEffect(() => {
    void check()
    getAppUpdateError().then((error) => { if (error) setError(error) }).catch((error: unknown) => setError(errorMessage(error)))
  }, [check])

  async function download() {
    if (!update) return
    setBusy(true); setMessage(null)
    try { await downloadAppUpdate(update); setPrepared(update.version); setMessage("Download verified. Restart to install the update."); setError(null) }
    catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  async function install() {
    if (!update) return
    setBusy(true)
    try { await installAppUpdate(update.version); setMessage("Restarting Moonpool to finish the update..."); setError(null) }
    catch (error) { setError(errorMessage(error)); setBusy(false) }
  }

  async function openRelease() {
    if (!update) return
    try { await openUrl(update.url) } catch (error) { setError(errorMessage(error)) }
  }

  return { update, checking, busy, prepared, error, message, check, download, install, openRelease, dismissMessage: () => setMessage(null), dismissError: () => setError(null) }
}

export type AppUpdateState = ReturnType<typeof useAppUpdate>

export function AppUpdateCard({ state, settings = false }: { state: AppUpdateState; settings?: boolean }) {
  const { update, checking, busy, prepared, error, message, check, download, install, openRelease } = state
  if (!settings && !update && !error) return null
  return <Card size="sm" className="border-theme-accent/20 bg-card/70">
    <CardHeader><CardTitle>{update ? `Moonpool ${update.version} is available` : "Moonpool updates"}</CardTitle><CardDescription>{update ? "A verified update replaces this portable app and restarts it. Your settings and mods stay in place." : "Check for a new Moonpool release. Your settings and mods are kept."}</CardDescription></CardHeader>
    <CardContent className="space-y-2">
      {error && <ErrorNotice source="Moonpool updates" message={error} onDismiss={state.dismissError} />}
      {message && <Notice compact message={message} onDismiss={state.dismissMessage} />}
      <div className="flex flex-wrap gap-2">
        <Button size="sm" variant="outline" disabled={checking || busy} onClick={() => void check()}>{checking ? "Checking..." : "Check for Moonpool updates"}</Button>
        {update && <><Button size="sm" variant="outline" disabled={busy} onClick={() => void openRelease()}>Release notes</Button><Button size="sm" disabled={checking || busy} onClick={() => void (prepared === update.version ? install() : download())}>{busy ? prepared === update.version ? "Restarting..." : "Downloading..." : prepared === update.version ? "Restart and install" : "Download update"}</Button></>}
      </div>
    </CardContent>
  </Card>
}
