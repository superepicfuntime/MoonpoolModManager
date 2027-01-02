import {
  ArrowRight,
  Boxes,
  CircleAlert,
  Clock3,
  FolderArchive,
  Gamepad2,
  HardDrive,
  RefreshCw,
  ShieldCheck,
  Sparkles,
} from "lucide-react"
import { useEffect, useState, type ReactNode } from "react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Progress } from "@/components/ui/progress"
import { getDashboard, actionLabel, historyTime, modActionLabel, type DashboardSummary } from "@/lib/history"
import { listMods, statusLabel, type CatalogMod } from "@/lib/imports"
import { shortUpdateCheckLabel, sourceLabel, unsupportedUpdate, updateCheckLabel, type UpdateCheck } from "@/lib/github"
import type { Settings } from "@/lib/settings"
import { getStrategy, type DeploymentStrategy } from "@/lib/settings"
import type { ViewId } from "@/types"
import { checkVise, viseAsset } from "@/lib/vise"
import { stageVise } from "@/lib/vise-update"
import { errorMessage } from "@/lib/errors"
import { ErrorNotice, ErrorRecorder } from "@/components/error-notice"
import { Notice } from "@/components/notice"
import { cleanupSignificant, formatBytes, getCleanupUsage, type CleanupUsage } from "@/lib/history"
import { deployUpdatedMod, updateDeploymentMessage } from "@/lib/update-deployment"
import { VersionCleanup } from "@/components/version-cleanup"

type DashboardViewProps = {
  onNavigate: (view: ViewId) => void
  settings: Settings
  updateCount: number
  checkingUpdates: boolean
  updateError: string | null
  updateChecks: Record<string, UpdateCheck>
  onCheckUpdates: () => void
  onUpdateChecks: () => void
  onCatalogChange: () => void
  onSettingsSection: (id: string) => void
  setupAttention: boolean
  viseUpdate: boolean
  viseVersion: string | null
  loading: boolean
  revision?: number
}

export function DashboardView({ onNavigate, onSettingsSection, settings, updateCount, checkingUpdates, updateError, updateChecks, onCheckUpdates, onUpdateChecks, onCatalogChange, setupAttention, viseUpdate, viseVersion, loading, revision = 0 }: DashboardViewProps) {
  const configured = Number(Boolean(settings.stagingPath)) + Number(Boolean(settings.gamePath))
  const [summary, setSummary] = useState<DashboardSummary | null>(null)
  const [mods, setMods] = useState<CatalogMod[]>([])
  const [modsLoaded, setModsLoaded] = useState(false)
  const [cleanup, setCleanup] = useState<CleanupUsage | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [strategy, setStrategy] = useState<DeploymentStrategy>("auto")
  const [viseBusy, setViseBusy] = useState(false)
  const [viseMessage, setViseMessage] = useState<string | null>(null)
  const showSetup = !loading && (configured < 2 || setupAttention)
  const vise = mods.find((mod) => mod.loader || mod.id === "vise")
  const normalizedVersion = (version: string) => version.trim().replace(/^[vV]/, "")
  const pendingVise = viseUpdate && (!vise || !viseVersion || normalizedVersion(vise.version) !== normalizedVersion(viseVersion))
  const showVise = modsLoaded && (!vise || pendingVise)
  const lastCheck = Object.values(updateChecks).sort((a, b) => b.checkedAt.localeCompare(a.checkedAt))[0]
  const failedChecks = Object.entries(updateChecks).filter(([, check]) => check.error && !unsupportedUpdate(check.error))
  const snapshot = (summary?.snapshot ?? []).flatMap((id) => mods.filter((mod) => mod.id === id))
  useEffect(() => {
    let active = true
    getDashboard().then((summary) => { if (active) setSummary(summary) }).catch((error: unknown) => { if (active) setError(errorMessage(error)) })
    listMods().then((mods) => { if (active) setMods(mods) }).catch((error: unknown) => { if (active) setError(errorMessage(error)) }).finally(() => { if (active) setModsLoaded(true) })
    getStrategy().then((value) => { if (active) setStrategy(value) }).catch((error: unknown) => { if (active) setError(errorMessage(error)) })
    getCleanupUsage().then((usage) => { if (active) setCleanup(usage) }).catch((failure: unknown) => { if (active) setError(errorMessage(failure)) })
    return () => { active = false }
  }, [revision])
  useEffect(() => {
    const refresh = () => { getCleanupUsage().then(setCleanup).catch((failure: unknown) => setError(errorMessage(failure))) }
    window.addEventListener("focus", refresh)
    return () => window.removeEventListener("focus", refresh)
  }, [])

  async function updateVise() {
    setViseBusy(true)
    setError(null)
    setViseMessage(null)
    try {
      if (!settings.stagingPath) throw new Error("Choose a staging folder in Settings first.")
      const release = await checkVise()
      if (!release) throw new Error("No stable VISE release found.")
      if (!viseAsset(release)) throw new Error("Choose a Windows VISE asset in Settings to continue.")
      const result = await stageVise(release, vise)
      const deployment = await deployUpdatedMod(result.id, result.version, vise?.status === "enabled")
      setViseMessage(updateDeploymentMessage("VISE", result.version, deployment))
      onCatalogChange()
    } catch (error) { setError(errorMessage(error)) } finally { setViseBusy(false); onUpdateChecks() }
  }

  return (
    <div className="space-y-6">
      {error && <ErrorNotice source="Dashboard" message={error} onDismiss={() => setError(null)} />}
      {cleanup && cleanupSignificant(cleanup) && <div role="status" className="space-y-2 rounded-xl border border-amber-300/20 bg-amber-300/8 p-4 text-sm text-amber-100"><p>Old staged versions use {formatBytes(cleanup.oldBytes)} ({Math.round(cleanup.oldBytes / Math.max(cleanup.totalBytes, 1) * 100)}% of staged space).</p><VersionCleanup revision={revision} onChanged={onCatalogChange} compact /></div>}
      {viseMessage && <Notice message={viseMessage} onDismiss={() => setViseMessage(null)} />}
      {updateError && !unsupportedUpdate(updateError) && !failedChecks.some(([, check]) => check.error === updateError) && <ErrorRecorder source="Updates" message={updateError} />}
      {failedChecks.filter(([, check]) => !unsupportedUpdate(check.error!)).map(([id, check]) => <ErrorRecorder key={id} source="Updates" modId={id} message={check.error!} />)}

      <section className={showSetup ? "grid items-start gap-4 xl:grid-cols-[1.55fr_1fr]" : "grid gap-4"}>
        {showSetup && <Card className="overflow-hidden border-white/7 bg-card/70">
          <CardHeader className="border-b border-white/6">
            <div>
              <CardTitle className="flex items-center gap-2">
                <Sparkles className="size-4 text-theme-accent" />
                {configured === 2 ? "Setup complete" : "Finish your setup"}
              </CardTitle>
              <CardDescription>
                {configured === 2 ? "Review the selected folders." : "Choose both folders to begin."}
              </CardDescription>
            </div>
            <CardAction>
              <span className="text-xs font-medium text-muted-foreground">
                {configured} of 2
              </span>
            </CardAction>
          </CardHeader>
          <CardContent className="space-y-4">
            <Progress value={configured * 50} className="h-1.5 bg-white/6" />
            <div className="grid gap-3 sm:grid-cols-2">
              <SetupStep
                icon={FolderArchive}
                title="Staging folder"
                detail={settings.stagingPath ?? "Stores immutable mod versions"}
                configured={Boolean(settings.stagingPath)}
                onClick={() => onSettingsSection("settings-folders")}
              />
              <SetupStep
                icon={Gamepad2}
                title="Game folder"
                detail={settings.gamePath ?? "Receives verified deployed files"}
                configured={Boolean(settings.gamePath)}
                onClick={() => onSettingsSection("settings-folders")}
              />
            </div>
          </CardContent>
        </Card>}

        <Card size="sm" className="self-start border-theme-accent/10 bg-[linear-gradient(145deg,color-mix(in_oklch,var(--theme-accent)_4%,transparent),rgba(255,255,255,0.02))]">
          <CardContent className="flex items-center gap-3 py-0.5">
            <ShieldCheck className="size-5 shrink-0 text-theme-accent" />
            <div><p className="text-sm font-medium">Safe By Default</p><p className="text-xs text-muted-foreground">Conflicts pause deployment. Originals are preserved.</p></div>
          </CardContent>
        </Card>
      </section>

      <section className="grid gap-4 sm:grid-cols-3">
        <MetricCard
          icon={Boxes}
          label="Mods"
          value={String(summary?.mods ?? 0)}
          detail={`${summary?.enabled ?? 0} enabled`}
        />
        <MetricCard
          icon={HardDrive}
          label="Deployment"
          value={strategy === "copy" ? "Copy" : strategy === "hard_link" ? "Hard link" : strategy === "symlink" ? "Symlink" : "Auto"}
          detail={strategy === "copy" ? "Copy only" : strategy === "hard_link" ? "Hard links only" : strategy === "symlink" ? "Symbolic links only" : "Hard link, then copy"}
        />
        <MetricCard
          icon={CircleAlert}
          label="Updates"
          value={checkingUpdates ? "..." : String(updateCount)}
          detail={updateError || failedChecks.length ? "Some checks failed" : lastCheck ? shortUpdateCheckLabel(lastCheck) : updateCount ? "Open Library to review" : "No updates available"}
          title={lastCheck ? updateCheckLabel(lastCheck) : undefined}
          extra={lastCheck && (updateError || failedChecks.length) ? shortUpdateCheckLabel(lastCheck) : undefined}
          highlight
          action={<Button variant="ghost" size="sm" aria-label="Check updates" disabled={checkingUpdates} onClick={onCheckUpdates}><RefreshCw className={checkingUpdates ? "animate-spin" : ""} data-icon="inline-start" />{checkingUpdates ? "Checking" : "Check"}</Button>}
        />
      </section>
      {showVise && <Card className="border-white/7 bg-card/70"><CardHeader><CardTitle>Native Mod Loader · VISE</CardTitle><CardDescription>{pendingVise ? `Update Available: ${viseVersion ?? "new release"}` : "Install or enable the Windows runner bundle."}</CardDescription></CardHeader><CardContent className="flex gap-2"><Button variant="outline" onClick={() => onSettingsSection("settings-mods")}>Manage</Button><Button disabled={viseBusy} onClick={() => void updateVise()} className="bg-theme-accent text-theme-accent-foreground">{viseBusy ? "Downloading..." : pendingVise ? `Update to ${viseVersion ?? "latest"}` : "Install VISE"}</Button></CardContent></Card>}

      <section className="grid gap-4 xl:grid-cols-[1.4fr_1fr]">
        <Card className="border-white/7 bg-card/70">
          <CardHeader>
            <div>
              <CardTitle>Library Snapshot</CardTitle>
              <CardDescription>Recently changed mods and their deployment status.</CardDescription>
            </div>
            <CardAction>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => onNavigate("library")}
              >
                View Library
                <ArrowRight data-icon="inline-end" />
              </Button>
            </CardAction>
          </CardHeader>
          <CardContent className="space-y-1">
            {(snapshot.length ? snapshot : mods.slice(0, 3)).map((mod) => (
              <button
                key={mod.id}
                className="flex w-full items-center gap-3 rounded-xl border border-white/7 bg-white/[0.025] px-3 py-2 text-left transition-colors hover:border-theme-accent/20 hover:bg-white/[0.045]"
                onClick={() => onNavigate("library")}
              >
                <div className="grid size-8 shrink-0 place-items-center rounded-lg border border-white/8 bg-white/[0.045] text-sm font-semibold text-muted-foreground">
                  {mod.name.charAt(0)}
                </div>
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium">{mod.name}</p>
                  <p className="text-xs text-muted-foreground">
                    {mod.version.startsWith("v") || mod.version.startsWith("V") ? mod.version : `v${mod.version}`} · {sourceLabel(mod.repository, mod.source)}
                  </p>
                </div>
                <Badge variant="outline" className="border-theme-accent/20 bg-theme-accent/8 text-theme-accent-soft">{statusLabel(mod.status)}</Badge>
                <ArrowRight className="size-3.5 text-muted-foreground/60" />
              </button>
            ))}
            {mods.length === 0 && <p className="px-3 py-4 text-sm text-muted-foreground">No mods staged yet.</p>}
          </CardContent>
        </Card>

        <Card className="border-white/7 bg-card/70">
          <CardHeader>
            <CardTitle className="flex items-center gap-2">
              <Clock3 className="size-4 text-muted-foreground" />
              Recent Activity
            </CardTitle>
            <CardDescription>Latest changes to this profile.</CardDescription>
          </CardHeader>
          <CardContent className="space-y-5">
            {(summary?.recent ?? []).slice(0, 3).map((item) => (
              <div key={item.id} className="flex gap-3">
                <span className="mt-1.5 size-2 shrink-0 rounded-full bg-theme-accent/60" />
                <div className="min-w-0">
                  <p className="text-sm font-medium">{modActionLabel(item) ?? actionLabel(item.action)}</p>
                  <p className="mt-0.5 truncate text-xs text-muted-foreground">
                    {item.detail}
                  </p>
                  <p className="mt-1 text-[10px] text-muted-foreground/60">
                    {historyTime(item.createdAt)}
                  </p>
                </div>
              </div>
            ))}
            {!summary?.recent.length && <p className="text-sm text-muted-foreground">No activity yet.</p>}
          </CardContent>
        </Card>
      </section>
    </div>
  )
}

type SetupStepProps = {
  icon: typeof FolderArchive
  title: string
  detail: string
  onClick: () => void
  configured: boolean
}

function SetupStep({ icon: Icon, title, detail, onClick, configured }: SetupStepProps) {
  return (
    <button
      className="group flex items-center gap-3 rounded-xl border border-dashed border-white/12 bg-white/[0.02] p-3 text-left transition-colors hover:border-theme-accent/20 hover:bg-theme-accent/[0.035]"
      onClick={onClick}
    >
      <div className="grid size-9 place-items-center rounded-lg bg-white/[0.045] text-muted-foreground group-hover:text-theme-accent">
        <Icon className="size-4" />
      </div>
      <div className="min-w-0 flex-1">
        <p className="text-sm font-medium">{title}</p>
        <p className="truncate text-xs text-muted-foreground" title={detail}>{detail}</p>
      </div>
      {configured ? <ShieldCheck className="size-4 text-theme-accent" /> : <ArrowRight className="size-4 text-muted-foreground/50" />}
    </button>
  )
}

type MetricCardProps = {
  icon: typeof Boxes
  label: string
  value: string
  detail: string
  title?: string
  extra?: string
  highlight?: boolean
  action?: ReactNode
}

function MetricCard({
  icon: Icon,
  label,
  value,
  detail,
  title,
  extra,
  highlight = false,
  action,
}: MetricCardProps) {
  return (
    <Card className="border-white/7 bg-card/70">
      <CardContent className="flex items-center gap-4">
        <div
          className={
            highlight
              ? "grid size-10 place-items-center rounded-xl bg-orange-300/8 text-orange-200"
              : "grid size-10 place-items-center rounded-xl bg-white/[0.045] text-muted-foreground"
          }
        >
          <Icon className="size-4" />
        </div>
        <div className="min-w-0 flex-1">
          <p className="text-xs text-muted-foreground">{label}</p>
          <p className="text-xl font-semibold tracking-tight">{value}</p>
          <p className="break-words text-[10px] text-muted-foreground/65" title={title}>{detail}</p>
          {extra && <p className="text-[10px] text-muted-foreground/65" title={title}>{extra}</p>}
        </div>
        {action}
      </CardContent>
    </Card>
  )
}

