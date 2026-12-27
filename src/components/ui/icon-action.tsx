import type { ReactNode } from "react"
import { Tooltip } from "radix-ui"

import { Button } from "@/components/ui/button"

export function IconAction({ label, children, onClick, disabled, variant = "ghost" }: { label: string; children: ReactNode; onClick: () => void; disabled?: boolean; variant?: "ghost" | "outline" | "destructive" }) {
  return <Tooltip.Root>
    <Tooltip.Trigger asChild><span className="inline-flex"><Button type="button" size="icon-sm" variant={variant} aria-label={label} disabled={disabled} onClick={onClick}>{children}</Button></span></Tooltip.Trigger>
    <Tooltip.Portal><Tooltip.Content sideOffset={6} className="dark z-[70] rounded-md border border-white/10 bg-popover px-2 py-1 text-xs text-popover-foreground shadow-md">{label}<Tooltip.Arrow className="fill-popover" /></Tooltip.Content></Tooltip.Portal>
  </Tooltip.Root>
}
