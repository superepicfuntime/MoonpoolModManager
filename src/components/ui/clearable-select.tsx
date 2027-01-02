import type { ComponentProps } from "react"

import { ClearButton } from "@/components/ui/clear-button"
import { cn } from "@/lib/utils"

export function ClearableSelect({ value, defaultValue = "", onClear, clearLabel, className, children, ...props }: ComponentProps<"select"> & { value: string; defaultValue?: string; onClear: () => void; clearLabel: string }) {
  return <div className="relative inline-flex min-w-0 shrink-0">
    <select {...props} value={value} className={cn("h-8 rounded-lg border border-input bg-card px-2 text-xs", value !== defaultValue && "pr-10", className)}>{children}</select>
    {value !== defaultValue && <ClearButton label={clearLabel} className="right-4 size-5" onClear={(event) => { onClear(); event.currentTarget.parentElement?.querySelector("select")?.focus() }} />}
  </div>
}
