import { X } from "lucide-react"
import type { MouseEvent } from "react"

import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"

export function ClearButton({ label, title = label, onClear, className, size = "icon-xs", iconClassName = "size-3" }: { label: string; title?: string; onClear: (event: MouseEvent<HTMLButtonElement>) => void; className?: string; size?: "icon-xs" | "icon-sm"; iconClassName?: string }) {
  return <Button type="button" size={size} variant="ghost" aria-label={label} title={title} className={cn("absolute inset-y-0 my-auto active:not-aria-[haspopup]:translate-y-0", className)} onPointerDown={(event) => { if (event.button === 0) event.preventDefault() }} onClick={onClear}><X className={iconClassName} /></Button>
}
