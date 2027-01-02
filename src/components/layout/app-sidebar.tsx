import {
  Activity,
  Boxes,
  Gauge,
  Play,
  Search,
  Plus,
  Settings as SettingsIcon,
} from "lucide-react"
import { useRef, useState } from "react"

import { Button } from "@/components/ui/button"
import { Separator } from "@/components/ui/separator"
import { cn } from "@/lib/utils"
import { version } from "../../../package.json"
import type { DeploymentProfile, Settings } from "@/lib/settings"
import type { ViewId } from "@/types"
import { FeedbackSlot } from "@/components/feedback"
import { ChangelogDialog } from "@/components/changelog-dialog"

const navigation = [
  { id: "dashboard", label: "Dashboard", icon: Gauge },
  { id: "library", label: "Library", icon: Boxes },
  { id: "discover", label: "Discovery", icon: Search },
  { id: "add-mod", label: "Add Mod", icon: Plus },
  { id: "activity", label: "Activity", icon: Activity },
  { id: "settings", label: "Settings", icon: SettingsIcon },
] satisfies Array<{
  id: ViewId
  label: string
  icon: typeof Gauge
}>

type AppSidebarProps = {
  activeView: ViewId
  onNavigate: (view: ViewId) => void
  settings: Settings
  updateCount: number
  checkingUpdates: boolean
  pendingDeployments: number
  newErrors: number
  gameAvailable: boolean
  gameRunning: boolean
  launching: boolean
  deploying: boolean
  critical: boolean
  profiles: DeploymentProfile[]
  switching: boolean
  onSwitchProfile: (id: number) => void
  onLaunch: () => void
}

export function AppSidebar({
  activeView,
  onNavigate,
  settings,
  updateCount,
  checkingUpdates,
  pendingDeployments,
  newErrors,
  gameAvailable,
  gameRunning,
  launching,
  deploying,
  critical,
  profiles,
  switching,
  onSwitchProfile,
  onLaunch,
}: AppSidebarProps) {
  const ready = settings.stagingPath && settings.gamePath
  const [changelogOpen, setChangelogOpen] = useState(false)
  const changelogButton = useRef<HTMLButtonElement>(null)
  return (
    <aside className="sticky top-0 flex h-screen flex-col border-r border-white/6 bg-sidebar/95 px-3 py-4">
      <div className="flex items-center gap-3 px-3 py-2">
        <img src="/moonpool.svg" alt="" width={48} height={48} className="size-12 shrink-0" />
        <div className="min-w-0">
          <p className="font-semibold tracking-tight">Moonpool</p>
          <p className="text-xs text-muted-foreground">Mod Manager</p>
        </div>
      </div>

      {profiles.length > 1 && <label className="mt-3 px-3 text-xs text-muted-foreground"><span className="mb-1 block">Deployment profile</span><select aria-label="Deployment profile" value={profiles.find((profile) => profile.active)?.id ?? ""} disabled={switching || deploying} onChange={(event) => onSwitchProfile(Number(event.target.value))} className="h-8 w-full rounded-lg border border-input bg-card px-2 text-xs text-foreground">{profiles.map((profile) => <option key={profile.id} value={profile.id}>{profile.name}</option>)}</select></label>}
      <nav className="mt-7 space-y-1" aria-label="Primary navigation">
        {navigation.map(({ id, label, icon: Icon }) => {
          const isActive = activeView === id

          return (
            <Button
              key={id}
              variant="ghost"
              size="lg"
              aria-current={isActive ? "page" : undefined}
              aria-label={id === "activity" ? "Activity" : undefined}
              aria-describedby={id === "activity" && newErrors ? "activity-errors-description" : undefined}
              title={id === "activity" && newErrors ? `${newErrors} new error${newErrors === 1 ? "" : "s"}` : undefined}
              className={cn(
                "h-10 w-full justify-start gap-3 px-3 text-muted-foreground",
                isActive &&
                  "bg-theme-accent/10 text-theme-accent-soft hover:bg-theme-accent/12 hover:text-theme-accent-soft",
              )}
              onClick={() => onNavigate(id)}
            >
              <Icon className={cn("size-4", isActive && "text-theme-accent")} />
              {label}
              {id === "activity" && newErrors > 0 && <><span aria-hidden="true" className="ml-auto grid min-w-5 place-items-center rounded-full bg-destructive/20 px-1 text-xs text-destructive">{newErrors > 99 ? "99+" : newErrors}</span><span id="activity-errors-description" className="sr-only">{newErrors} new error{newErrors === 1 ? "" : "s"}</span></>}
            </Button>
          )
        })}
      </nav>

      <div className="mt-auto px-2">
        <div className="relative"><FeedbackSlot /><Button variant="outline" className="mb-4 h-16 w-full justify-start gap-3 rounded-xl border-white/7 bg-white/[0.025] px-3 text-sm hover:bg-white/[0.045]" disabled={!gameAvailable || launching || gameRunning || deploying || critical} aria-label={deploying || critical || launching ? "Launch Game" : undefined} title={deploying ? "Wait for mod deployment to finish before launching" : critical ? "Wait for mod operations to finish before launching" : launching ? "Waiting for the game to open" : gameRunning ? "The game is already running" : gameAvailable ? "Launch GTA VI" : "Configure a game executable in Settings"} onClick={onLaunch}><Play className="size-6 text-theme-accent" />{deploying ? "Deploying mods..." : critical ? "Mod operations..." : launching ? "Launching..." : gameRunning ? "Game Running" : "Launch Game"}</Button></div>
        <Separator className="mb-4 bg-white/6" />
        <button
          className="w-full rounded-xl border border-white/7 bg-white/[0.025] p-3 text-left transition-colors hover:bg-white/[0.045]"
          onClick={() => onNavigate(ready ? "library" : "settings")}
        >
          <div className="mb-2 flex items-center gap-2 text-xs font-medium">
            <span className={cn("size-2 rounded-full", ready ? "bg-theme-accent" : "bg-muted-foreground")} />
            {ready ? checkingUpdates ? "Checking Updates..." : updateCount ? `${updateCount} Update${updateCount === 1 ? "" : "s"} Available` : pendingDeployments ? `${pendingDeployments} mod${pendingDeployments === 1 ? "" : "s"} ready to deploy` : "No Pending Actions" : "Setup Required"}
          </div>
          <p className="text-xs leading-relaxed text-muted-foreground">
            {ready ? checkingUpdates ? "Checking linked repositories." : updateCount || pendingDeployments ? "Review in Library." : "Open Library to manage mods." : "Choose both folders to begin."}
          </p>
        </button>
        <p className="mt-3 flex flex-wrap items-center gap-x-1 px-1 text-[10px] text-muted-foreground/60">
          <span>Moonpool Mod Manager {version}</span><span aria-hidden="true">-</span><Button ref={changelogButton} type="button" variant="link" aria-haspopup="dialog" aria-expanded={changelogOpen} onClick={() => setChangelogOpen(true)} className="h-auto min-h-0 rounded-sm p-0 text-[10px] font-normal text-theme-accent-soft">Changelog</Button>
        </p>
      </div>
      {changelogOpen && <ChangelogDialog version={version} onClose={() => setChangelogOpen(false)} onCloseAutoFocus={() => changelogButton.current?.focus()} />}
    </aside>
  )
}
