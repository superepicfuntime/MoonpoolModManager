import { ArrowLeft, ArrowRight, Plus, Search } from "lucide-react"

import { Button } from "@/components/ui/button"
import type { ViewId } from "@/types"

const viewTitles: Record<ViewId, { title: string; subtitle: string }> = {
  dashboard: {
    title: "Dashboard",
    subtitle: "Your mod setup at a glance",
  },
  library: {
    title: "Library",
    subtitle: "Browse and manage staged mods",
  },
  discover: { title: "Discovery", subtitle: "Experimental search across mod websites" },
  "add-mod": {
    title: "Add Mod",
    subtitle: "Import safely from a trusted source",
  },
  activity: {
    title: "Activity",
    subtitle: "Manage deployments and changes",
  },
  settings: {
    title: "Settings",
    subtitle: "Configure folders and deployment safety",
  },
}

type AppTopbarProps = {
  activeView: ViewId
  onNavigate: (view: ViewId) => void
  onSearch: () => void
  canGoBack: boolean
  canGoForward: boolean
  onBack: () => void
  onForward: () => void
}

export function AppTopbar({
  activeView,
  onNavigate,
  onSearch,
  canGoBack,
  canGoForward,
  onBack,
  onForward,
}: AppTopbarProps) {
  const current = viewTitles[activeView]

  return (
    <header className="flex h-[76px] items-center justify-between border-b border-white/6 bg-background/70 px-8 backdrop-blur-xl">
      <div>
        <h1 className="text-lg font-semibold tracking-tight">{current.title}</h1>
        <p className="text-xs text-muted-foreground">{current.subtitle}</p>
      </div>
      <div className="flex items-center gap-2">
        <Button variant="ghost" size="icon-lg" aria-label="Go back" title="Go back" disabled={!canGoBack} onClick={onBack}><ArrowLeft /></Button>
        <Button variant="ghost" size="icon-lg" aria-label="Go forward" title="Go forward" disabled={!canGoForward} onClick={onForward}><ArrowRight /></Button>
        <Button
          variant="outline"
          size="icon-lg"
          aria-label="Search library"
          title="Search library"
          onClick={onSearch}
        >
          <Search />
        </Button>
        <Button
          size="lg"
          className="bg-theme-accent text-theme-accent-foreground hover:bg-theme-accent-hover"
          onClick={() => onNavigate("add-mod")}
        >
          <Plus data-icon="inline-start" />
          Add Mod
        </Button>
      </div>
    </header>
  )
}
