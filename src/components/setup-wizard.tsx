import { useState } from "react"
import { open } from "@tauri-apps/plugin-dialog"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Modal } from "@/components/ui/modal"
import { getStrategy, setStrategy, type DeploymentStrategy, type Settings } from "@/lib/settings"
import { errorMessage } from "@/lib/errors"
import { ErrorNotice } from "@/components/error-notice"

export function SetupWizard({ open: visible, settings, folderError, onDismissFolderError, onClose, onSave }: { open: boolean; settings: Settings; folderError: string | null; onDismissFolderError: () => void; onClose: () => void; onSave: (settings: Settings) => Promise<boolean> }) {
  const [step, setStep] = useState(0)
  const [staging, setStaging] = useState(settings.stagingPath ?? "")
  const [game, setGame] = useState(settings.gamePath ?? "")
  const [strategy, setStrategyValue] = useState<DeploymentStrategy>("auto")
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  async function browse(kind: "staging" | "game") {
    try {
      const path = await open({ directory: true, multiple: false, title: kind === "staging" ? "Choose staging folder" : "Choose game folder" })
      if (typeof path === "string") { if (kind === "staging") setStaging(path); else setGame(path) }
    } catch (error) { setError(errorMessage(error)) }
  }

  async function finish() {
    setBusy(true)
    setError(null)
    try {
      if (!await onSave({ stagingPath: staging.trim() || null, gamePath: game.trim() || null })) return
      await setStrategy(strategy)
      localStorage.setItem("modmanager.setup-complete", "1")
      onClose()
    } catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  function skip() { localStorage.setItem("modmanager.setup-complete", "1"); onClose() }

  function revert() {
    setStaging(settings.stagingPath ?? "")
    setGame(settings.gamePath ?? "")
    onDismissFolderError()
  }

  return <Modal open={visible} title="Set up Moonpool Mod Manager" description={`Step ${step + 1} of 3`} onClose={skip}>
    <div className="space-y-4">
      {error && <ErrorNotice source="Setup" message={error} onDismiss={() => setError(null)} />}
      {folderError && <ErrorNotice source="Setup" message={folderError} onDismiss={onDismissFolderError} onRevert={revert} />}
      {step === 0 && <div className="space-y-3"><p className="text-sm text-muted-foreground">Choose a staging folder for immutable mod versions and backups.</p><div className="flex gap-2"><Input aria-label="Wizard staging folder" value={staging} onChange={(event) => setStaging(event.target.value)} placeholder="Choose staging folder" /><Button variant="outline" onClick={() => void browse("staging")}>Browse</Button></div></div>}
      {step === 1 && <div className="space-y-3"><p className="text-sm text-muted-foreground">Choose the game folder that receives deployed files.</p><div className="flex gap-2"><Input aria-label="Wizard game folder" value={game} onChange={(event) => setGame(event.target.value)} placeholder="Choose game folder" /><Button variant="outline" onClick={() => void browse("game")}>Browse</Button></div></div>}
      {step === 2 && <div className="space-y-3"><p className="text-sm text-muted-foreground">Choose how files are deployed. Auto is recommended.</p><select aria-label="Wizard deployment strategy" value={strategy} onChange={(event) => setStrategyValue(event.target.value as DeploymentStrategy)} className="h-9 rounded-lg border border-input bg-card px-3 text-sm"><option value="auto">Auto: hard link when possible, otherwise copy</option><option value="hard_link">Hard links only</option><option value="copy">Copy only</option></select></div>}
      <div className="flex justify-between"><Button variant="ghost" onClick={skip}>Skip for now</Button><div className="flex gap-2"><Button variant="outline" disabled={step === 0} onClick={() => setStep((current) => current - 1)}>Back</Button>{step < 2 ? <Button disabled={(step === 0 && !staging.trim()) || (step === 1 && !game.trim())} onClick={() => { if (step === 1) void getStrategy().then(setStrategyValue).catch((error: unknown) => setError(errorMessage(error))); setStep((current) => current + 1) }}>Next</Button> : <Button disabled={busy} onClick={() => void finish()}>{busy ? "Saving..." : "Finish setup"}</Button>}</div></div>
    </div>
  </Modal>
}
