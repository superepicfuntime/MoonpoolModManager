import { ShieldCheck } from "lucide-react"
import { Tooltip } from "radix-ui"

import { runnerCompatibility } from "@/lib/platform"

export function RunnerCompatibility({ runners, target }: { runners?: string[]; target: string | null }) {
  const compatibility = runnerCompatibility(runners, target)
  if (!compatibility) return null
  return <Tooltip.Provider delayDuration={250}><Tooltip.Root>
    <Tooltip.Trigger asChild><span tabIndex={0} role="img" aria-label={compatibility} className="inline-flex shrink-0 rounded-sm text-emerald-300 outline-none focus-visible:ring-2 focus-visible:ring-theme-accent/60"><ShieldCheck aria-hidden="true" className="size-4" /></span></Tooltip.Trigger>
    <Tooltip.Portal><Tooltip.Content sideOffset={6} className="dark z-[70] max-w-64 rounded-md border border-white/10 bg-popover px-2 py-1 text-xs text-popover-foreground shadow-md">{compatibility}: a source lists this mod as compatible with your configured runner.<Tooltip.Arrow className="fill-popover" /></Tooltip.Content></Tooltip.Portal>
  </Tooltip.Root></Tooltip.Provider>
}
