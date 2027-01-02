import {
  AlertTriangle,
  FolderArchive,
  Gamepad2,
  HardDrive,
  ShieldCheck,
} from "lucide-react"
import { open, save as saveDialog } from "@tauri-apps/plugin-dialog"
import { confirmAction as ask } from "@/lib/confirmation"
import { openUrl } from "@tauri-apps/plugin-opener"
import { useEffect, useState } from "react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { compatFolder, exportCatalog, exportConfiguration, exportModList, getStrategy, importCatalog, importCompat, importConfiguration, importModList, openLogs, removeProfile, saveProfile, setStrategy, type DeploymentProfile, type DeploymentStrategy, type GameLaunch, type GameLaunchSettings, type ModListItem, type Settings } from "@/lib/settings"
import { getExclusions, parseExclusions, setExclusions } from "@/lib/exclusions"
import { githubAuthStatus, githubLogin, githubLogout, manualSourceUrl, sourceUrl, type GithubAuthStatus, type Release, type ReleaseAsset } from "@/lib/github"
import { checkVise, viseAsset } from "@/lib/vise"
import { stageVise } from "@/lib/vise-update"
import { GithubRelease } from "@/components/github-release"
import { listMods, statusLabel, type CatalogMod } from "@/lib/imports"
import { errorMessage } from "@/lib/errors"
import { AppUpdateCard, type AppUpdateState } from "@/components/app-update"
import { ErrorNotice } from "@/components/error-notice"
import { Notice } from "@/components/notice"
import { VersionCleanup } from "@/components/version-cleanup"
import { deployUpdatedMod, updateDeploymentMessage } from "@/lib/update-deployment"
import { getRollbackCandidates, rollbackMods } from "@/lib/history"

type SettingsViewProps = {
  settings: Settings
  onSave: (settings: Settings) => Promise<boolean>
  folderError: string | null
  onDismissFolderError: () => void
  saving: boolean
  loading: boolean
  onOpenWizard: () => void
  gameLaunch: GameLaunch | null
  onSaveGameLaunch: (settings: GameLaunchSettings) => Promise<void>
  onCatalogChange: () => void
  onLibrary: (message?: string) => void
  onUpdateChecks: () => void
  revision?: number
  appUpdate: AppUpdateState
  profiles: DeploymentProfile[]
  onProfilesChange: () => void
  onSwitchProfile: (id: number) => void
  switching: boolean
  section: { id: string; request: number } | null
}

export function SettingsView({ settings, onSave, folderError, onDismissFolderError, saving, loading, onOpenWizard, gameLaunch, onSaveGameLaunch, onCatalogChange, onLibrary, onUpdateChecks, revision = 0, appUpdate, profiles, onProfilesChange, onSwitchProfile, switching, section }: SettingsViewProps) {
  const [stagingPath, setStagingPath] = useState(settings.stagingPath ?? "")
  const [gamePath, setGamePath] = useState(settings.gamePath ?? "")
  const [pickerError, setPickerError] = useState<string | null>(null)
  const [saved, setSaved] = useState(false)
  const [exclusions, setExclusionText] = useState("")
  const [savedExclusions, setSavedExclusions] = useState("")
  const [exclusionMessage, setExclusionMessage] = useState<string | null>(null)
  const [loader, setLoader] = useState<CatalogMod | null>(null)
  const [loaderRelease, setLoaderRelease] = useState<Release | null>(null)
  const [loaderBusy, setLoaderBusy] = useState(false)
  const [chooseLoaderAsset, setChooseLoaderAsset] = useState(false)
  const [strategy, setStrategyValue] = useState<DeploymentStrategy>("auto")
  const [savedStrategy, setSavedStrategy] = useState<DeploymentStrategy>("auto")
  const [strategyMessage, setStrategyMessage] = useState<string | null>(null)
  const [launchTarget, setLaunchTarget] = useState("")
  const [launchArguments, setLaunchArguments] = useState("")
  const [savedLaunch, setSavedLaunch] = useState<GameLaunchSettings>({ target: null, arguments: "" })
  const [revertKind, setRevertKind] = useState<"launch" | "strategy" | "exclusions" | null>(null)
  const [launchMessage, setLaunchMessage] = useState<string | null>(null)
  const [configurationMessage, setConfigurationMessage] = useState<string | null>(null)
  const [configurationResult, setConfigurationResult] = useState<{ missing: string[]; deploymentPending?: string[] } | null>(null)
  const [modList, setModList] = useState<ModListItem[] | null>(null)
  const [githubAuth, setGithubAuth] = useState<GithubAuthStatus | null>(null)
  const [authBusy, setAuthBusy] = useState(false)
  const [profileId, setProfileId] = useState<number | null>(null)
  const [profileName, setProfileName] = useState("")
  const [profileGame, setProfileGame] = useState("")
  const [profileRunner, setProfileRunner] = useState("")
  const [profileBusy, setProfileBusy] = useState(false)
  const [rollbackBusy, setRollbackBusy] = useState(false)

  function clearPickerError() { setPickerError(null); setRevertKind(null) }

  useEffect(() => {
    if (!section) return
    const frame = requestAnimationFrame(() => {
      const target = document.getElementById(section.id)
      if (target) { target.scrollIntoView({ block: "start" }); target.focus({ preventScroll: true }) }
    })
    return () => cancelAnimationFrame(frame)
  }, [section])

  useEffect(() => {
    getExclusions().then((result) => { const value = result.global.join("\n"); setExclusionText(value); setSavedExclusions(value) }).catch((error: unknown) => setPickerError(errorMessage(error)))
    getStrategy().then((value) => { setStrategyValue(value); setSavedStrategy(value) }).catch((error: unknown) => setPickerError(errorMessage(error)))
    githubAuthStatus().then(setGithubAuth).catch((error: unknown) => setPickerError(errorMessage(error)))
  }, [])

  useEffect(() => {
    listMods().then((mods) => setLoader(mods.find((mod) => mod.loader || mod.id === "vise") ?? null)).catch((error: unknown) => setPickerError(errorMessage(error)))
  }, [revision])

  useEffect(() => {
    setStagingPath(settings.stagingPath ?? "")
    setGamePath(settings.gamePath ?? "")
  }, [settings.stagingPath, settings.gamePath])

  useEffect(() => {
    setLaunchTarget(gameLaunch?.configuredTarget ?? "")
    setLaunchArguments(gameLaunch?.arguments ?? "")
    if (gameLaunch?.configuredTarget !== undefined) setSavedLaunch({ target: gameLaunch.configuredTarget, arguments: gameLaunch.arguments })
  }, [gameLaunch?.configuredTarget, gameLaunch?.arguments])

  async function browse(kind: "staging" | "game") {
    clearPickerError()
    try {
      const selection = await open({ title: kind === "staging" ? "Choose staging folder" : "Choose game folder", directory: true, multiple: false })
      if (typeof selection === "string") {
        if (kind === "staging") setStagingPath(selection)
        else setGamePath(selection)
        setSaved(false)
      }
    } catch (error) {
      setPickerError(errorMessage(error))
    }
  }

  async function save() {
    setSaved(false)
    const succeeded = await onSave({
      stagingPath: stagingPath.trim() || null,
      gamePath: gamePath.trim() || null,
    })
    if (succeeded) { setPickerError(null); setSaved(true) }
  }

  async function saveGlobalExclusions() {
    setExclusionMessage(null)
    try {
      const patterns = parseExclusions(exclusions)
      await setExclusions(null, patterns)
      setSavedExclusions(exclusions)
      setPickerError(null)
      setRevertKind(null)
      setExclusionMessage("Global exclusions saved. Existing files are reviewed before removal.")
      onCatalogChange()
    } catch (error) { setRevertKind("exclusions"); setPickerError(errorMessage(error)) }
  }

  async function saveStrategy() {
    setStrategyMessage(null)
    try { const saved = await setStrategy(strategy); setSavedStrategy(saved); setStrategyMessage("Deployment strategy saved."); setPickerError(null); setRevertKind(null) } catch (error) { setRevertKind("strategy"); setPickerError(errorMessage(error)) }
  }

  async function showLogs() {
    clearPickerError()
    try { await openLogs() } catch (error) { setPickerError(errorMessage(error)) }
  }

  async function browseLauncher() {
    clearPickerError()
    try {
      const selection = await open({ title: "Choose game executable", multiple: false, filters: [{ name: "Game executable", extensions: ["exe"] }] })
      if (typeof selection === "string") setLaunchTarget(selection)
    } catch (error) { setPickerError(errorMessage(error)) }
  }

  async function saveLaunch() {
    setLaunchMessage(null)
    try {
      const next = { target: launchTarget.trim() || null, arguments: launchArguments }
      await onSaveGameLaunch(next)
      setSavedLaunch(next)
      setLaunchMessage("Game launch settings saved.")
      setPickerError(null)
      setRevertKind(null)
    } catch (error) { setRevertKind("launch"); setPickerError(errorMessage(error)) }
  }

  function revert() {
    if (revertKind === "launch") { setLaunchTarget(savedLaunch.target ?? ""); setLaunchArguments(savedLaunch.arguments) }
    if (revertKind === "strategy") setStrategyValue(savedStrategy)
    if (revertKind === "exclusions") setExclusionText(savedExclusions)
    setRevertKind(null)
    setPickerError(null)
  }

  function revertFolders() {
    setStagingPath(settings.stagingPath ?? "")
    setGamePath(settings.gamePath ?? "")
    setSaved(false)
    onDismissFolderError()
  }

  async function exportConfig() {
    clearPickerError()
    try {
      const path = await saveDialog({ title: "Export mod configuration", defaultPath: "moonpool-config.json", filters: [{ name: "Mod configuration", extensions: ["json"] }] })
      if (path) { await exportConfiguration(path); setConfigurationMessage("Configuration exported.") }
    } catch (error) { setPickerError(errorMessage(error)) }
  }

  async function backupCatalog() {
    clearPickerError()
    try {
      const path = await saveDialog({ title: "Export database catalog", defaultPath: "moonpool-catalog.sqlite3", filters: [{ name: "SQLite catalog", extensions: ["sqlite3"] }] })
      if (path) { await exportCatalog(path); setConfigurationMessage("Database catalog exported. Staged files and archives are not included.") }
    } catch (error) { setPickerError(errorMessage(error)) }
  }

  async function restoreCatalog() {
    clearPickerError()
    try {
      const path = await open({ title: "Import database catalog", multiple: false, filters: [{ name: "SQLite catalog", extensions: ["sqlite3"] }] })
      if (typeof path !== "string") return
      const confirmed = await ask("Replace the current catalog database? This does not import or move staged payloads or archives. A snapshot of the current catalog is retained. Restart Moonpool Mod Manager after importing.", { title: "Import catalog?", kind: "warning", okLabel: "Import catalog", cancelLabel: "Cancel" })
      if (!confirmed) return
      await importCatalog(path, true)
      onCatalogChange()
      setConfigurationMessage("Catalog imported. Restart Moonpool Mod Manager before using it.")
    } catch (error) { setPickerError(errorMessage(error)) }
  }

  async function importConfig() {
    clearPickerError()
    try {
      const path = await open({ title: "Import mod configuration", multiple: false, filters: [{ name: "Mod configuration", extensions: ["json"] }] })
      if (typeof path !== "string") return
      const confirmed = await ask("Replace settings, sources, dependencies, and file decisions for matching staged mods? Mod files are not imported and nothing is deployed. Missing items and manual deployment actions will be listed.", { title: "Import configuration?", kind: "warning", okLabel: "Import", cancelLabel: "Cancel" })
      if (!confirmed) return
      const result = await importConfiguration(path, true)
      setConfigurationResult(result)
      onCatalogChange()
      setConfigurationMessage(`Applied configuration to ${result.applied} mod(s).${result.missing.length ? ` Not found: ${result.missing.join("; ")}.` : ""}${result.deploymentPending?.length ? ` Manual deployment actions: ${result.deploymentPending.join("; ")}.` : ""}`)
      getStrategy().then((value) => { setStrategyValue(value); setSavedStrategy(value) })
      getExclusions().then((result) => setExclusionText(result.global.join("\n")))
    } catch (error) { setPickerError(errorMessage(error)) }
  }

  async function addCompat() {
    try { const path=await open({title:"Choose compatibility file",multiple:false,filters:[{name:"Compatibility JSON",extensions:["json"]}]}); if(typeof path==="string") setConfigurationMessage(`Compatibility file imported for ${await importCompat(path)}.`) }
    catch(error) { setPickerError(errorMessage(error)) }
  }

  async function openCompat() {
    try { await openUrl(await compatFolder()) } catch(error) { setPickerError(errorMessage(error)) }
  }

  async function exportList() {
    clearPickerError()
    try {
      const path = await saveDialog({ title: "Export shareable mod list", defaultPath: "moonpool-mods.json", filters: [{ name: "Mod list", extensions: ["json"] }] })
      if (path) { await exportModList(path); setConfigurationMessage("Mod list exported. Third-party files and local paths are not included.") }
    } catch (error) { setPickerError(errorMessage(error)) }
  }

  async function importList() {
    clearPickerError()
    try {
      const path = await open({ title: "Import shareable mod list", multiple: false, filters: [{ name: "Mod list", extensions: ["json"] }] })
      if (typeof path === "string") { setModList(await importModList(path)); setConfigurationMessage("Mod list opened. Nothing was downloaded or deployed.") }
    } catch (error) { setPickerError(errorMessage(error)) }
  }

  async function authenticateGithub() {
    setAuthBusy(true)
    clearPickerError()
    try { setGithubAuth(await githubLogin()) } catch (error) { setPickerError(errorMessage(error)) } finally { setAuthBusy(false) }
  }

  async function signOutGithub() {
    setAuthBusy(true)
    clearPickerError()
    try { setGithubAuth(await githubLogout()) } catch (error) { setPickerError(errorMessage(error)) } finally { setAuthBusy(false) }
  }

  function editProfile(profile: DeploymentProfile) {
    setProfileId(profile.id); setProfileName(profile.name); setProfileGame(profile.gamePath ?? ""); setProfileRunner(profile.configuredRunner ?? "")
  }

  async function persistProfile() {
    setProfileBusy(true)
    try {
      await saveProfile(profileId, { name: profileName, gamePath: profileGame.trim() || null, runner: profileRunner.trim() || (profileId ? null : undefined) })
      onProfilesChange()
      onCatalogChange()
      setProfileId(null); setProfileName(""); setProfileGame(""); setProfileRunner("")
    } catch (error) { setPickerError(errorMessage(error)) }
    finally { setProfileBusy(false) }
  }

  async function deleteProfile(profile: DeploymentProfile) {
    try {
      if (!await ask(`Remove the ${profile.name} profile? Its saved mod selection is removed; staged files are kept. Deployed mods must be disabled first.`, { title: "Remove deployment profile?", kind: "warning", okLabel: "Remove profile", cancelLabel: "Cancel" })) return
      await removeProfile(profile.id)
      if (profileId === profile.id) { setProfileId(null); setProfileName(""); setProfileGame(""); setProfileRunner("") }
      onProfilesChange()
    } catch (error) { setPickerError(errorMessage(error)) }
  }

  async function rollbackProfile() {
    setRollbackBusy(true)
    try {
      const candidates = await getRollbackCandidates()
      if (!candidates.length) { setConfigurationMessage("No previous successfully deployed versions are available for this profile."); return }
      if (!await ask(`Roll back ${candidates.length} mod(s) to their previous successfully deployed versions? ${candidates.map((item) => `${item.name}: ${item.current} → ${item.previous}`).join("; ")}. Conflicts will be reported without overwriting files.`, { title: "Roll back profile?", kind: "warning", okLabel: "Roll back", cancelLabel: "Cancel" })) return
      const result = await rollbackMods(null, true)
      if (result.failures.length) setPickerError(result.failures.join("; "))
      else setPickerError(null)
      setConfigurationMessage(`Rolled back ${result.applied.length} mod(s).`)
      onCatalogChange(); onProfilesChange()
      if (!result.failures.length && result.applied.length) onLibrary(`Rolled back ${result.applied.length} mod(s).`)
    } catch (error) { setPickerError(errorMessage(error)) } finally { setRollbackBusy(false) }
  }

  async function checkLoader() {
    setLoaderBusy(true)
    clearPickerError()
    try {
      const release = await checkVise()
      setLoaderRelease(release)
      if (!release) setPickerError("No stable VISE release found.")
    } catch (error) { setPickerError(errorMessage(error)) } finally { setLoaderBusy(false); onUpdateChecks() }
  }

  async function downloadLoader(selected?: ReleaseAsset) {
    if (!loaderRelease) return
    setLoaderBusy(true)
    clearPickerError()
    try {
      if (!selected && !viseAsset(loaderRelease)) { setChooseLoaderAsset(true); return }
      const result = await stageVise(loaderRelease, loader, selected)
      const deployment = await deployUpdatedMod(result.id, result.version, loader?.status === "enabled")
      setLoader(result)
      setLoaderRelease(null)
      setChooseLoaderAsset(false)
      onCatalogChange()
      setConfigurationMessage(updateDeploymentMessage("VISE", result.version, deployment))
    } catch (error) { setPickerError(errorMessage(error)) } finally { setLoaderBusy(false) }
  }

  return (
    <div className="space-y-4">
      {pickerError && <ErrorNotice source="Settings" message={pickerError} onDismiss={() => { setPickerError(null); setRevertKind(null) }} onRevert={revertKind ? revert : undefined} />}
      {folderError && <ErrorNotice source="Settings" message={folderError} onDismiss={onDismissFolderError} onRevert={revertFolders} />}
      <SettingsSection id="settings-folders" title="Folders" description="Choose where mods are staged and deployed.">
      <section className="grid gap-4 xl:grid-cols-2">
        <FolderSetting
          icon={FolderArchive}
          title="Staging folder"
          description="Versions, downloads, and backups."
          placeholder="Choose a staging folder"
          value={stagingPath}
          disabled={loading || saving}
          onChange={(value) => { setStagingPath(value); setSaved(false) }}
          onBrowse={() => void browse("staging")}
        />
        <FolderSetting
          icon={Gamepad2}
          title="Game folder"
          description="GTA VI deployment destination."
          placeholder="Choose the game folder"
          value={gamePath}
          disabled={loading || saving}
          onChange={(value) => { setGamePath(value); setSaved(false) }}
          onBrowse={() => void browse("game")}
        />
      </section>
      <div className="flex items-center justify-end gap-3">{saved && <Notice compact message="Folders saved." />}<Button variant="outline" title="Review your folder setup." onClick={onOpenWizard}>Run Setup Wizard</Button><Button className="bg-theme-accent text-theme-accent-foreground hover:bg-theme-accent-hover" disabled={loading || saving} onClick={() => void save()}>{saving ? "Saving..." : "Save Folders"}</Button></div>
      </SettingsSection>
      <SettingsSection id="settings-profiles" title="Profiles" description="Keep separate mod selections for different runners or for the same runner. Switching profiles asks before disabling or deploying mods.">
      <Card size="sm" className="border-white/7 bg-card/70"><CardHeader><CardTitle>Profiles</CardTitle><CardDescription>Staged versions are shared. New profiles inherit the current folder and runner unless you choose another. Profiles with the same runner switch safely even when their game folders differ.</CardDescription></CardHeader><CardContent className="space-y-3">
        <div className="space-y-2">{profiles.map((profile) => <div key={profile.id} className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-white/8 p-2"><div className="min-w-0 flex-1 basis-48"><p className="break-words text-sm font-medium">{profile.name}{profile.active ? " · Active" : ""}</p><p className="break-all text-xs text-muted-foreground">{profile.gamePath ?? "No game folder"} · {profile.modCount} selected mod{profile.modCount === 1 ? "" : "s"}</p><p className="break-all text-xs text-muted-foreground">Runner: {profile.runner ?? "Auto-detect from game folder"}</p></div><div className="flex shrink-0 gap-2"><Button size="sm" variant="outline" onClick={() => editProfile(profile)}>Edit</Button><Button size="sm" variant="outline" disabled={profile.active || switching} onClick={() => onSwitchProfile(profile.id)}>Switch</Button><Button size="sm" variant="outline" disabled={profile.id === 1 || profile.active} onClick={() => void deleteProfile(profile)}>Remove</Button></div></div>)}</div>
        <div className="grid gap-2 sm:grid-cols-2"><label className="space-y-1 text-xs"><span>Profile name</span><Input aria-label="Profile name" value={profileName} onChange={(event) => setProfileName(event.target.value)} /></label><label className="space-y-1 text-xs"><span>Game folder (optional)</span><Input aria-label="Profile folder" value={profileGame} onChange={(event) => setProfileGame(event.target.value)} placeholder="Use the current game folder for new profiles" /></label><label className="space-y-1 text-xs sm:col-span-2"><span>Runner executable or Steam URL (optional)</span><Input aria-label="Profile runner" value={profileRunner} onChange={(event) => setProfileRunner(event.target.value)} placeholder="Use the current runner or auto-detect from the folder" /></label></div>
        <div className="flex gap-2"><Button variant="outline" disabled={profileBusy || !profileName.trim()} onClick={() => void persistProfile()}>{profileBusy ? "Saving..." : profileId ? "Save profile" : "Create profile"}</Button>{profileId && <Button variant="outline" onClick={() => { setProfileId(null); setProfileName(""); setProfileGame(""); setProfileRunner("") }}>New profile</Button>}</div>
        <div className="flex items-center gap-2"><Button variant="outline" disabled={rollbackBusy || switching} onClick={() => void rollbackProfile()}>Roll back profile</Button><p className="text-xs text-muted-foreground">Restores each mod’s previous successfully deployed version when safe.</p></div>
        {configurationMessage && <Notice message={configurationMessage} />}
      </CardContent></Card>
      </SettingsSection>
      <SettingsSection id="settings-launch" title="Launch" description="Configure how Moonpool starts the game.">
      <Card size="sm" className="border-white/7 bg-card/70"><CardHeader><CardTitle>Launch Game</CardTitle><CardDescription>Auto-detects LARP, Vodka, or Tequila launchers in the game folder or its parents. An open launcher is not counted as a running game.</CardDescription></CardHeader><CardContent className="space-y-2"><label className="block space-y-1 text-xs"><span>Executable or Steam URL (leave blank to auto-detect)</span><div className="flex gap-2"><Input aria-label="Game executable or Steam URL" value={launchTarget} onChange={(event) => setLaunchTarget(event.target.value)} placeholder="steam://rungameid/123456" /><Button variant="outline" onClick={() => void browseLauncher()}>Browse</Button></div></label><label className="block space-y-1 text-xs"><span>Arguments</span><Input aria-label="Game launch arguments" value={launchArguments} onChange={(event) => setLaunchArguments(event.target.value)} placeholder="--play (automatic for known launchers)" /></label><p className="text-xs text-muted-foreground">{gameLaunch?.launching ? "Starting the game; checking for it after 10 seconds." : gameLaunch?.running ? "The game is already running." : gameLaunch?.error ?? (gameLaunch?.target ? `${gameLaunch.detected ? "Detected" : "Configured"}: ${gameLaunch.target}` : "No launcher detected. Choose an executable or enter a Steam URL.")}</p><div className="flex items-center gap-3"><Button variant="outline" onClick={() => void saveLaunch()}>Save Launch Settings</Button>{launchMessage && <Notice compact message={launchMessage} />}</div></CardContent></Card>
      </SettingsSection>
      <SettingsSection id="settings-deployment" title="Deployment" description="Manage file placement, conflict safety, and exclusions.">
      <section className="grid gap-4 xl:grid-cols-[1.25fr_1fr]">
        <Card size="sm" className="border-white/7 bg-card/70">
          <CardHeader>
            <div>
              <CardTitle>Deployment Strategy</CardTitle>
              <CardDescription>
                Current: {savedStrategy === "copy" ? "Copy Only" : savedStrategy === "hard_link" ? "Hard Links Only" : savedStrategy === "symlink" ? "Symbolic Links" : "Auto"}{strategy !== savedStrategy ? " · Unsaved selection" : ""}
              </CardDescription>
            </div>
            <Badge
              variant="outline"
              className="border-theme-accent/20 bg-theme-accent/8 text-theme-accent-soft"
            >
              {strategy === "copy" ? "Copy" : strategy === "hard_link" ? "Hard Links" : strategy === "symlink" ? "Symlinks" : "Auto"}
            </Badge>
          </CardHeader>
          <CardContent className="space-y-2">
            <div className="flex gap-2"><select aria-label="Deployment strategy" value={strategy} onChange={(event) => setStrategyValue(event.target.value as DeploymentStrategy)} className="h-8 rounded-lg border border-input bg-card px-2 text-sm"><option value="auto">Auto: hard link, then copy</option><option value="hard_link">Hard links only</option><option value="copy">Copy only</option><option value="symlink">Symbolic links (opt-in)</option></select><Button variant="outline" onClick={() => void saveStrategy()}>Save Strategy</Button></div>
            {strategyMessage && <Notice compact message={strategyMessage} />}
            <SettingRow
              icon={HardDrive}
              title="Hard Links"
              detail={strategy === "copy" || strategy === "symlink" ? "Disabled for this strategy." : strategy === "hard_link" ? "Required; different volumes stop deployment." : "Used when both folders share a volume."}
              value={strategy === "copy" || strategy === "symlink" ? "Off" : strategy === "hard_link" ? "Required" : "Preferred"}
            />
            <SettingRow
              icon={ShieldCheck}
              title="Copy"
              detail={strategy === "copy" ? "Always used." : strategy === "hard_link" || strategy === "symlink" ? "No fallback is allowed." : "Fallback when hard links are unavailable."}
              value={strategy === "copy" ? "Always" : strategy === "hard_link" || strategy === "symlink" ? "Off" : "Fallback"}
            />
            <SettingRow icon={HardDrive} title="Symbolic Links" detail={strategy === "symlink" ? "Required; unsupported filesystems stop deployment." : "Opt-in only."} value={strategy === "symlink" ? "Required" : "Off"} />
            {strategy === "symlink" && <p className="text-xs text-muted-foreground">Requires filesystem support. On Windows, enable Developer Mode or run with permission to create symbolic links.</p>}
          </CardContent>
        </Card>

        <Card size="sm" className="border-white/7 bg-card/70">
          <CardHeader>
            <CardTitle className="flex items-center gap-2">
              <AlertTriangle className="size-4 text-amber-200" />
              Conflict Policy
            </CardTitle>
            <CardDescription>
              Existing destinations are never silently replaced.
            </CardDescription>
          </CardHeader>
          <CardContent>
            <div className="rounded-xl border border-amber-300/15 bg-amber-300/[0.045] p-4">
              <p className="text-sm font-medium text-amber-100">
                Stop and Ask
              </p>
              <p className="mt-1 text-xs leading-relaxed text-amber-100/60">
                Unowned or edited files require your decision.
              </p>
            </div>
          </CardContent>
        </Card>
      </section>
      <Card size="sm" className="border-white/7 bg-card/70"><CardHeader><CardTitle>Global Exclusions</CardTitle><CardDescription>One game-relative glob per line.</CardDescription></CardHeader><CardContent className="space-y-2"><textarea data-scroll-overlay="global-exclusions" aria-label="Global exclusion globs" value={exclusions} onChange={(event) => setExclusionText(event.target.value)} placeholder={"**/*.bak\nplugins/locales/**"} className="min-h-16 w-full rounded-lg border border-input bg-card px-3 py-2 text-sm" /><div className="flex items-center gap-3"><Button size="sm" variant="outline" onClick={() => void saveGlobalExclusions()}>Save Exclusions</Button>{exclusionMessage && <Notice compact message={exclusionMessage} />}</div></CardContent></Card>
      </SettingsSection>
      <SettingsSection id="settings-mods" title="Mods & updates" description="Check for Moonpool and native mod loader releases.">
      <AppUpdateCard state={appUpdate} settings />
      <Card size="sm" className="border-white/7 bg-card/70"><CardContent className="space-y-3"><div className="flex flex-wrap items-center justify-between gap-2"><div><p className="text-sm font-medium">Native Mod Loader · VISE</p><p className="text-xs text-muted-foreground">{loader ? `${loader.version} · ${statusLabel(loader.status)}` : "Not staged"}</p></div><div className="flex gap-2"><Button size="sm" variant="outline" disabled={loaderBusy} onClick={() => void checkLoader()}>{loaderBusy ? "Checking..." : "Check Release"}</Button>{loaderRelease && <><Button size="sm" disabled={loaderBusy || !settings.stagingPath} onClick={() => void downloadLoader()} className="bg-theme-accent text-theme-accent-foreground">{viseAsset(loaderRelease) ? loader ? `Update VISE ${loaderRelease.tag}` : `Install VISE ${loaderRelease.tag}` : "Choose asset"}</Button>{loaderRelease.assets.filter((asset) => asset.supported).length > 1 && <Button size="sm" variant="outline" onClick={() => setChooseLoaderAsset((current) => !current)}>{chooseLoaderAsset ? "Hide assets" : "Choose another asset"}</Button>}</>}</div></div>{loaderRelease && (chooseLoaderAsset || !viseAsset(loaderRelease)) && <GithubRelease release={loaderRelease} preferred={viseAsset(loaderRelease)} busy={loaderBusy} onDownload={(asset) => void downloadLoader(asset)} />}</CardContent></Card>
      </SettingsSection>
      <SettingsSection id="settings-integrations" title="Integrations" description="Connect to GitHub for private repositories and higher API limits.">
      <Card size="sm" className="border-white/7 bg-card/70"><CardHeader><CardTitle>GitHub Authentication</CardTitle><CardDescription>Use your system GitHub CLI account for private repositories and higher API limits.</CardDescription></CardHeader><CardContent className="flex flex-wrap items-center justify-between gap-2"><div><p className="text-sm font-medium">{githubAuth?.authenticated ? githubAuth.login ? `Signed in as ${githubAuth.login}` : "Signed in through the environment" : !githubAuth ? "Checking GitHub CLI..." : githubAuth.available ? "Not signed in" : "GitHub CLI not detected"}</p><p className="text-xs text-muted-foreground">{!githubAuth || githubAuth.available ? "Sign-in opens your browser; credentials are managed by GitHub CLI." : "Install GitHub CLI (gh) to use system sign-in."}</p></div><div className="flex gap-2">{githubAuth?.authenticated && githubAuth.source !== "environment" ? <Button variant="outline" disabled={authBusy} onClick={() => void signOutGithub()}>Sign Out</Button> : <Button variant="outline" disabled={authBusy || !githubAuth?.available || githubAuth.authenticated} onClick={() => void authenticateGithub()}>{authBusy ? "Waiting for browser..." : "Sign In with GitHub"}</Button>}</div></CardContent></Card>
      </SettingsSection>
      <SettingsSection id="settings-backup" title="Backup & restore" description="Back up or share settings separately from the database catalog.">
      <Card size="sm" className="border-white/7 bg-card/70"><CardHeader><CardTitle>Old staged versions</CardTitle><CardDescription>Reclaim space without removing the latest or any profile-selected or enabled version.</CardDescription></CardHeader><CardContent><VersionCleanup revision={revision} onChanged={onCatalogChange} settings /></CardContent></Card>
      <Card size="sm" className="border-white/7 bg-card/70"><CardHeader><CardTitle>Mod Configuration</CardTitle><CardDescription>Back up and restore sources, dependencies, file destinations, exclusions, and conflict choices. Payloads and machine-specific paths are not included; deploy manually after import.</CardDescription></CardHeader><CardContent className="space-y-3"><div className="flex flex-wrap items-center gap-2"><Button variant="outline" onClick={() => void exportConfig()}>Export Configuration</Button><Button variant="outline" onClick={() => void importConfig()}>Import Configuration</Button></div>{configurationMessage && <Notice message={configurationMessage} />}{configurationResult && (configurationResult.missing.length > 0 || Boolean(configurationResult.deploymentPending?.length)) && <div className="space-y-2 text-xs"><p className="text-muted-foreground">Nothing was deployed. Review the following items before using the restored configuration.</p>{configurationResult.missing.length > 0 && <div><p className="font-medium">Missing items</p><ul className="list-inside list-disc text-muted-foreground">{configurationResult.missing.map((item) => <li key={item}>{item}</li>)}</ul></div>}{Boolean(configurationResult.deploymentPending?.length) && <div><p className="font-medium">Manual deployment actions</p><ul className="list-inside list-disc text-muted-foreground">{configurationResult.deploymentPending?.map((item) => <li key={item}>{item}</li>)}</ul></div>}</div>}</CardContent></Card>
      <Card size="sm" className="border-white/7 bg-card/70"><CardHeader><CardTitle>Custom mod compatibility</CardTitle><CardDescription>Import a declarative compatibility file or open the AppData folder to add one manually. Files are not executed.</CardDescription></CardHeader><CardContent className="flex gap-2"><Button variant="outline" onClick={()=>void addCompat()}>Import compatibility file</Button><Button variant="outline" onClick={()=>void openCompat()}>Open compatibility folder</Button></CardContent></Card>
      <Card size="sm" className="border-white/7 bg-card/70"><CardHeader><CardTitle>Shareable Mod List</CardTitle><CardDescription>Export mod IDs, versions, and public sources without bundling third-party files or local paths. Importing only compares the list with your catalog.</CardDescription></CardHeader><CardContent className="space-y-3"><div className="flex flex-wrap gap-2"><Button variant="outline" onClick={() => void exportList()}>Export mod list</Button><Button variant="outline" onClick={() => void importList()}>Import mod list</Button></div>{modList && <div className="space-y-2">{modList.length === 0 && <p className="text-xs text-muted-foreground">The list is empty.</p>}{modList.map((item) => <div key={item.id} className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-white/8 p-2 text-xs"><span>{item.name} · {item.version} · {item.status === "installed" ? "Installed" : item.status === "different" ? "Different version installed" : "Not installed"}</span>{item.source && (sourceUrl(item.source) || manualSourceUrl(item.source)) ? <Button size="xs" variant="outline" onClick={() => void openUrl((sourceUrl(item.source) ?? manualSourceUrl(item.source))!).catch((error: unknown) => setPickerError(errorMessage(error)))}>Open source</Button> : <span className="text-muted-foreground">No public source</span>}</div>)}</div>}</CardContent></Card>
      <Card size="sm" className="border-white/7 bg-card/70"><CardHeader><CardTitle>Database Catalog Backup</CardTitle><CardDescription>Export or import the database only, including history and ownership. Staged files and archives are not included. A backup is also made before schema migrations.</CardDescription></CardHeader><CardContent className="flex flex-wrap items-center gap-2"><Button variant="outline" onClick={() => void backupCatalog()}>Export Catalog</Button><Button variant="outline" onClick={() => void restoreCatalog()}>Import Catalog</Button></CardContent></Card>
      </SettingsSection>
      <SettingsSection id="settings-troubleshooting" title="Troubleshooting" description="Find application logs to inspect or share a recent error.">
      <Card size="sm" className="border-white/7 bg-card/70"><CardContent className="flex items-center justify-between gap-2"><div><p className="text-sm font-medium">Application logs</p><p className="text-xs text-muted-foreground">Open the application logs folder to inspect or share a recent error.</p></div><Button size="sm" variant="outline" onClick={() => void showLogs()}>Open logs folder</Button></CardContent></Card>
      </SettingsSection>
    </div>
  )
}

function SettingsSection({ id, title, description, children }: { id: string; title: string; description: string; children: React.ReactNode }) {
  return <section id={id} tabIndex={-1} aria-labelledby={`${id}-title`} className="scroll-mt-12 space-y-3 border-t border-white/8 pt-4 outline-none focus-visible:ring-1 focus-visible:ring-theme-accent/50"><div><h2 id={`${id}-title`} className="text-sm font-semibold">{title}</h2><p className="text-xs text-muted-foreground">{description}</p></div>{children}</section>
}

type FolderSettingProps = {
  icon: typeof FolderArchive
  title: string
  description: string
  placeholder: string
  value: string
  disabled: boolean
  onChange: (value: string) => void
  onBrowse: () => void
}

function FolderSetting({
  icon: Icon,
  title,
  description,
  placeholder,
  value,
  disabled,
  onChange,
  onBrowse,
}: FolderSettingProps) {
  return (
    <Card size="sm" className="border-white/7 bg-card/70">
      <CardHeader>
        <CardTitle className="flex items-center gap-2">
          <Icon className="size-4 text-muted-foreground" />
          {title}
        </CardTitle>
        <CardDescription>{description}</CardDescription>
      </CardHeader>
      <CardContent className="flex gap-2">
        <Input value={value} onChange={(event) => onChange(event.target.value)} aria-label={title} disabled={disabled} placeholder={placeholder} />
        <Button
          variant="outline"
          disabled={disabled}
          onClick={onBrowse}
        >
          Browse
        </Button>
      </CardContent>
    </Card>
  )
}

type SettingRowProps = {
  icon: typeof HardDrive
  title: string
  detail: string
  value: string
}

function SettingRow({
  icon: Icon,
  title,
  detail,
  value,
}: SettingRowProps) {
  return (
    <div className="flex items-center gap-2 rounded-lg border border-white/6 bg-white/[0.02] p-2">
      <div className="grid size-7 shrink-0 place-items-center rounded-md bg-white/[0.04] text-muted-foreground">
        <Icon className="size-4" />
      </div>
      <div className="min-w-0 flex-1">
        <p className="text-sm font-medium">{title}</p>
        <p className="break-words text-xs text-muted-foreground">{detail}</p>
      </div>
      <span className="text-xs font-medium text-theme-accent-soft">{value}</span>
    </div>
  )
}
