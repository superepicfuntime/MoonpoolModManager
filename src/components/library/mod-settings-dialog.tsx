import { useEffect, useRef, useState } from "react"
import { confirmAction as ask } from "@/lib/confirmation"

import { Button } from "@/components/ui/button"
import { Modal } from "@/components/ui/modal"
import { ErrorNotice } from "@/components/error-notice"
import { ConfigEditor } from "@/components/library/config-editor"
import { ConfigDiff, ConfigNewSettings } from "@/components/library/config-diff"
import { getAutoMergeModSettings, getModSettingBackups, getModSettings, getPreferredModSetting, mergeModSetting, previewModSettingBackup, previewModSettingMerge, resetModSetting, restoreModSettingBackup, saveModSetting, setAutoMergeModSettings, setPreferredModSetting, type ModSettingBackup, type ModSettingFile, type ModSettingPreview } from "@/lib/mod-settings"
import { errorMessage } from "@/lib/errors"
import type { CatalogMod } from "@/lib/imports"
import { Checkbox } from "@/components/ui/checkbox"

export function ModSettingsDialog({ mod, onClose, onChange }: { mod: CatalogMod; onClose: () => void; onChange: () => void }) {
  const [files, setFiles] = useState<ModSettingFile[]>([])
  const [selected, setSelected] = useState("")
  const [preferred, setPreferred] = useState<string | null>(null)
  const [autoMerge, setAutoMerge] = useState(false)
  const [draft, setDraft] = useState("")
  const [loading, setLoading] = useState(true)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [confirmReset, setConfirmReset] = useState(false)
  const [confirmMerge, setConfirmMerge] = useState(false)
  const [useNewDefaults, setUseNewDefaults] = useState(false)
  const [mergePreview, setMergePreview] = useState<ModSettingPreview | null>(null)
  const [backupOpen, setBackupOpen] = useState(false)
  const [backups, setBackups] = useState<ModSettingBackup[]>([])
  const [backupLoading, setBackupLoading] = useState(false)
  const [backupSelected, setBackupSelected] = useState<ModSettingBackup | null>(null)
  const [backupPreview, setBackupPreview] = useState<ModSettingPreview | null>(null)
  const [confirmBackup, setConfirmBackup] = useState(false)
  const dirty = useRef(false)
  const file = files.find((item) => item.path === selected)
  const changed = Boolean(file && draft !== (file.content ?? ""))
  dirty.current = changed

  useEffect(() => {
    let active = true
    Promise.all([getModSettings(mod.id, mod.version), getPreferredModSetting(mod.id), getAutoMergeModSettings(mod.id)]).then(([items, preferred, autoMerge]) => {
      if (!active) return
      const initial = items.find((item) => item.path === preferred) ?? items[0]
      setFiles(items); setPreferred(preferred); setAutoMerge(autoMerge); setSelected(initial?.path ?? ""); setDraft(initial?.content ?? "")
    }).catch((error: unknown) => { if (active) setError(errorMessage(error)) }).finally(() => { if (active) setLoading(false) })
    return () => { active = false }
  }, [mod.id, mod.version])

  async function choose(path: string) {
    if (changed && !await ask("Discard unsaved configuration changes?", { title: "Discard changes", kind: "warning" })) return
    const next = files.find((item) => item.path === path)
    setSelected(path); setDraft(next?.content ?? ""); clearReviews(); setNotice(null); setError(null)
  }

  async function close() {
    if (busy || (dirty.current && !await ask("Discard unsaved configuration changes?", { title: "Discard changes", kind: "warning" }))) return
    onClose()
  }

  function update(next: ModSettingFile) {
    setFiles((items) => items.map((item) => item.path === next.path ? next : item))
    setDraft(next.content ?? ""); clearReviews(); setError(null)
  }

  function clearReviews() { setConfirmReset(false); setConfirmMerge(false); setUseNewDefaults(false); setMergePreview(null); setBackupOpen(false); setBackups([]); setBackupSelected(null); setBackupPreview(null); setConfirmBackup(false) }

  async function setPrimary() {
    if (!file) return
    setBusy(true); setError(null)
    try { const next = preferred === file.path ? null : file.path; await setPreferredModSetting(mod.id, next); setPreferred(next); setNotice(next ? "Primary configuration saved." : "Primary configuration cleared.") }
    catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  async function toggleAutoMerge(enabled: boolean) {
    setBusy(true); setError(null)
    try { await setAutoMergeModSettings(mod.id, enabled); setAutoMerge(enabled); onChange(); setNotice(enabled ? "New defaults will be merged on deployment; a backup is kept." : "Automatic merging turned off.") }
    catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  async function save() {
    if (!file) return
    setBusy(true); setError(null)
    try { update(await saveModSetting(mod.id, mod.version, file.path, draft, file.hash)); setNotice("Configuration saved.") }
    catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  async function reset() {
    if (!file || !confirmReset) return
    setBusy(true); setError(null)
    try { update(await resetModSetting(mod.id, mod.version, file.path, file.hash, true)); setNotice("Default configuration restored.") }
    catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  async function merge() {
    if (!file || !confirmMerge) return
    setBusy(true); setError(null)
    try {
      const next = useNewDefaults ? await resetModSetting(mod.id, mod.version, file.path, file.hash, true) : await mergeModSetting(mod.id, mod.version, file.path, file.hash, true)
      update(next); setNotice(useNewDefaults ? "New default configuration applied; previous values are available in backups." : next.content === file.content ? "No configuration changes were needed." : "Existing values were carried into the new configuration template.")
      onChange()
    } catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  async function previewMerge() {
    if (!file) return
    setBusy(true); setError(null)
    try {
      if (file.mergeIssue) { setMergePreview(null); setUseNewDefaults(true); setConfirmMerge(true); return }
      setMergePreview(await previewModSettingMerge(mod.id, mod.version, file.path, file.hash)); setUseNewDefaults(false); setConfirmMerge(true)
    }
    catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  async function openBackups() {
    if (!file) return
    if (backupOpen) { setBackupOpen(false); return }
    setBackupLoading(true); setError(null); setBackupOpen(true); setBackupSelected(null); setBackupPreview(null); setConfirmBackup(false)
    try { setBackups(await getModSettingBackups(mod.id, mod.version, file.path)) }
    catch (error) { setError(errorMessage(error)) } finally { setBackupLoading(false) }
  }

  async function selectBackup(backup: ModSettingBackup) {
    if (!file) return
    setBackupSelected(backup); setBackupPreview(null); setConfirmBackup(false); setBusy(true); setError(null)
    try { setBackupPreview(await previewModSettingBackup(mod.id, mod.version, file.path, backup.id, file.hash)) }
    catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  async function restoreBackup() {
    if (!file || !backupSelected || !confirmBackup) return
    setBusy(true); setError(null)
    try { update(await restoreModSettingBackup(mod.id, mod.version, file.path, backupSelected.id, file.hash, true)); setNotice("Configuration backup restored.") }
    catch (error) { setError(errorMessage(error)) } finally { setBusy(false) }
  }

  return <Modal open title={`Mod settings: ${mod.name}`} description="Edit configuration for the selected version. Staged versions stay unchanged." onClose={() => void close()}>
    <div className="space-y-3">
      {error && <ErrorNotice source="Mod settings" modId={mod.id} message={error} onDismiss={() => setError(null)} />}
      {notice && <p role="status" className="text-sm text-emerald-200">{notice}</p>}
      {loading ? <p role="status" className="text-sm text-muted-foreground">Looking for configuration…</p> : files.length === 0 ? <p role="status" className="text-sm text-muted-foreground">No configuration files were detected for this version. {mod.status === "enabled" ? "Moonpool checks mod-specific folders and names matching deployed files. You can also mark files as configuration in Edit." : "Deploy the mod to discover files it creates, or mark files as configuration in Edit."}</p> : null}
      {!loading && <>
        <label className="flex items-center gap-2 text-sm"><Checkbox checked={autoMerge} disabled={busy} onChange={(event) => void toggleAutoMerge(event.target.checked)} />Automatically merge new defaults on deployment</label>
        <p className="text-xs text-muted-foreground">Carries existing values into the new template, keeping its layout and comments. INI/CFG text and JSON are supported; other formats require manual review.</p>
        <label className="flex flex-wrap items-center gap-2 text-sm">Configuration <select aria-label="Configuration file" value={selected} disabled={busy || !files.length} onChange={(event) => void choose(event.target.value)} className="h-8 max-w-full rounded-lg border border-input bg-card px-2 text-xs disabled:cursor-not-allowed disabled:opacity-50">{!files.length && <option value="">No configuration files</option>}{files.map((item) => <option key={item.path} value={item.path}>{item.path}</option>)}</select></label>
        {files.length > 1 && file && <Button size="sm" variant="outline" disabled={busy} onClick={() => void setPrimary()}>{preferred === file.path ? "Clear primary configuration" : "Set as primary configuration"}</Button>}
        {file?.newSettingsAvailable && <p role="status" className="text-sm text-theme-accent-soft">New configuration settings are available for this file.</p>}
        {file && <>
          <p className="break-all text-xs text-muted-foreground">Game path: {file.destination} · {file.exists ? "Existing game file" : "Not yet in game folder"} · {file.defaultAvailable ? "Verified default available" : "No verified default available"}</p>
          {file.issue && <p role="status" className="text-sm text-amber-200">{file.issue}</p>}
          {file.mergeIssue && <p role="status" className="text-sm text-amber-200">{file.mergeIssue}</p>}
          {!file.editable && !file.issue && <p className="text-sm text-muted-foreground">{mod.status === "enabled" ? "Choose an available game folder in Settings to edit this configuration." : "Deploy this mod to edit its game configuration. The staged default is shown when available."}</p>}
        </>}
        <label className="block space-y-1 text-xs"><span>Configuration text</span><ConfigEditor path={file?.path ?? ""} value={draft} disabled={!file?.editable || busy || file.content === null} onChange={(value) => { setDraft(value); setNotice(null) }} /></label>
        {file && <>
          {confirmReset && <div className="space-y-2 rounded-lg border border-amber-300/25 p-3 text-sm"><p>Replace this game configuration with its verified default? A backup is kept in staging.</p><div className="flex gap-2"><Button variant="destructive" disabled={busy} onClick={() => void reset()}>Confirm restore</Button><Button variant="outline" disabled={busy} onClick={() => setConfirmReset(false)}>Cancel</Button></div></div>}
          {confirmMerge && <div className="space-y-2 rounded-lg border border-theme-accent/25 p-3 text-sm"><p>Choose how to apply the new verified configuration. A backup is kept in staging.</p><div className="flex flex-wrap gap-2"><Button size="sm" variant={useNewDefaults ? "outline" : "default"} aria-pressed={!useNewDefaults} disabled={busy || Boolean(file.mergeIssue)} onClick={() => setUseNewDefaults(false)}>Keep my values</Button><Button size="sm" variant={useNewDefaults ? "default" : "outline"} aria-pressed={useNewDefaults} disabled={busy} onClick={() => setUseNewDefaults(true)}>Use new defaults instead</Button></div><p className="text-xs text-muted-foreground">{useNewDefaults ? "This replaces your current values with the new defaults. You can restore them from Previous backups." : "Existing values are carried into the new template. Its layout and comments are kept; settings absent from the template are preserved separately."}</p>{mergePreview && (mergePreview.newSettings ? <ConfigNewSettings settings={mergePreview.newSettings} /> : <ConfigDiff preview={mergePreview} />)}<div className="flex gap-2"><Button disabled={busy} onClick={() => void merge()}>{useNewDefaults ? "Confirm replace" : "Confirm merge"}</Button><Button variant="outline" disabled={busy} onClick={() => setConfirmMerge(false)}>Cancel</Button></div></div>}
          {backupOpen && <div className="space-y-2 rounded-lg border border-white/10 p-3 text-sm"><p className="font-medium">Previous configuration backups</p>{backupLoading ? <p role="status" className="text-xs text-muted-foreground">Loading backups…</p> : backups.length ? <div className="max-h-40 space-y-1 overflow-auto">{backups.map((backup) => <Button key={backup.id} size="sm" variant={backupSelected?.id === backup.id ? "outline" : "ghost"} className="w-full justify-start" disabled={busy || changed} onClick={() => void selectBackup(backup)}>{new Date(backup.createdAt * 1000).toLocaleString()} · {backup.version} · {backup.size.toLocaleString()} bytes</Button>)}</div> : <p className="text-xs text-muted-foreground">No earlier backups were found for this configuration.</p>}{backupPreview && <ConfigDiff preview={backupPreview} />}{backupSelected && backupPreview && <div className="flex gap-2"><Button disabled={busy || changed} onClick={() => setConfirmBackup(true)}>Restore this backup</Button>{confirmBackup && <Button variant="destructive" disabled={busy || changed} onClick={() => void restoreBackup()}>Confirm restore</Button>}</div>}</div>}
        </>}
        <div className="flex flex-wrap gap-2"><Button disabled={!file?.editable || !changed || busy || file.content === null} onClick={() => void save()}>Save configuration</Button><Button variant="outline" disabled={!file?.editable || !file.defaultAvailable || busy} onClick={() => setConfirmReset(true)}>Restore defaults</Button><Button variant="outline" disabled={!file?.editable || (!file.mergeAvailable && !file.mergeIssue) || changed || busy} title={file?.mergeIssue ?? (!file?.mergeSupported ? "Automatic merging supports INI/CFG text and JSON configurations." : changed ? "Save or discard your edits before merging." : !file.defaultAvailable ? "No verified default is available." : !file.mergeAvailable ? "No configuration changes were detected." : "Preview the new template with your existing values carried over.")} onClick={() => void previewMerge()}>Merge new defaults</Button><Button variant="outline" disabled={!file?.editable || changed || busy} title={changed ? "Save or discard your edits before restoring a backup." : "Browse earlier copies of this configuration."} onClick={() => void openBackups()}>Previous backups</Button></div>
      </>}
    </div>
  </Modal>
}
