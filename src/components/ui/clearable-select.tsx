import { X } from "lucide-react"
import type { ComponentProps } from "react"

import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"

export function ClearableSelect({ value, defaultValue = "", onClear, clearLabel, className, children, ...props }: ComponentProps<"select"> & { value: string; defaultValue?: string; onClear: () => void; clearLabel: string }) {
  return <div className="relative inline-flex min-w-0 shrink-0">
    <select {...props} value={value} className={cn("h-8 rounded-lg border border-input bg-card px-2 text-xs", value !== defaultValue && "pr-10", className)}>{children}</select>
    {value !== defaultValue && <Button type="button" size="icon-xs" variant="ghost" aria-label={clearLabel} title={clearLabel} className="absolute right-4 top-1/2 size-5 -translate-y-1/2" onClick={onClear}><X className="size-3" /></Button>}
  </div>
}
